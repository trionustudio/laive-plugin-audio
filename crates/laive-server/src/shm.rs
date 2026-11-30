#[cfg(any(windows, unix))]
use std::sync::atomic::{AtomicU32, Ordering};

#[cfg(any(windows, unix))]
use laive_core::model::SAMPLE_RATE_HZ;

#[cfg(any(windows, unix))]
pub const LAIVE_SHM_MAGIC: u32 = 0x4C41_5645; // "LAVE"
#[cfg(any(windows, unix))]
pub const LAIVE_SHM_VERSION: u32 = 1;
pub const LAIVE_RING_FRAMES: usize = 4096;
pub const LAIVE_CHANNELS: usize = 2;
#[cfg(target_os = "macos")]
const POSIX_SHM_NAME: &std::ffi::CStr = c"/laive_audio_pcm_v2";
#[cfg(target_os = "macos")]
const POSIX_READ_INDEX_NAME: &std::ffi::CStr = c"/laive_audio_read_v2";
#[cfg(all(unix, not(target_os = "macos")))]
const POSIX_SHM_NAME: &std::ffi::CStr = c"/laive_audio_v1";

#[cfg(any(windows, unix))]
#[repr(C)]
pub struct LaiveSharedAudioRing {
    magic: AtomicU32,
    version: AtomicU32,
    sample_rate: AtomicU32,
    channels: AtomicU32,
    write_index: AtomicU32,
    read_index: AtomicU32,
    // Bits de IEEE 754. O acesso atômico protege leituras durante voltas no anel.
    interleaved_pcm: [AtomicU32; LAIVE_RING_FRAMES * LAIVE_CHANNELS],
}

#[cfg(any(windows, unix))]
pub struct ShmAudioWriter {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(unix)]
    fd: libc::c_int,
    #[cfg(target_os = "macos")]
    read_index: *const AtomicU32,
    #[cfg(target_os = "macos")]
    next_feedback_probe: std::time::Instant,
    ptr: *mut LaiveSharedAudioRing,
}

// O produtor transfere a posse entre o motor local e a ponte. Só um produz por vez.
#[cfg(any(windows, unix))]
unsafe impl Send for ShmAudioWriter {}

#[cfg(any(windows, unix))]
impl ShmAudioWriter {
    fn initialize_ring(&self) {
        let ring = unsafe { &*self.ptr };
        ring.magic.store(0, Ordering::Release);
        ring.version.store(LAIVE_SHM_VERSION, Ordering::Relaxed);
        ring.sample_rate.store(SAMPLE_RATE_HZ, Ordering::Relaxed);
        ring.channels.store(LAIVE_CHANNELS as u32, Ordering::Relaxed);
        // Mantém uma posição já publicada depois de reinícios, sem reproduzir
        // PCM anterior. Um leitor conectado volta a encher o próprio buffer.
        for sample in &ring.interleaved_pcm {
            sample.store(0, Ordering::Relaxed);
        }
        ring.magic.store(LAIVE_SHM_MAGIC, Ordering::Release);
    }

    fn write_frames(&mut self, frames: impl IntoIterator<Item = (f32, f32)>) {
        let ring = unsafe { &*self.ptr };
        let mut w = ring.write_index.load(Ordering::Relaxed);
        for (left, right) in frames {
            let slot = (w as usize % LAIVE_RING_FRAMES) * LAIVE_CHANNELS;
            ring.interleaved_pcm[slot].store(left.to_bits(), Ordering::Relaxed);
            ring.interleaved_pcm[slot + 1].store(right.to_bits(), Ordering::Relaxed);
            w = w.wrapping_add(1);
        }
        ring.write_index.store(w, Ordering::Release);
    }

    /// PCM em pares L/R a 48 kHz.
    pub fn push_interleaved(&mut self, pcm: &[f32]) {
        self.write_frames(pcm.as_chunks::<LAIVE_CHANNELS>().0.iter().map(|&[left, right]| (left, right)));
    }

    pub fn push_stereo(&mut self, left: &[f32], right: &[f32]) {
        self.write_frames(left.iter().copied().zip(right.iter().copied()));
    }

    /// O driver publica o índice de leitura a cada bloco consumido.
    pub fn indices(&mut self) -> (u32, u32) {
        #[cfg(target_os = "macos")]
        self.refresh_read_index();

        let ring = unsafe { &*self.ptr };
        #[cfg(target_os = "macos")]
        let read = unsafe { self.read_index.as_ref() }.map_or(0, |index| index.load(Ordering::Acquire));
        #[cfg(not(target_os = "macos"))]
        let read = ring.read_index.load(Ordering::Acquire);
        (ring.write_index.load(Ordering::Acquire), read)
    }
}

#[cfg(windows)]
impl ShmAudioWriter {
    pub fn open_or_create(sample_rate: u32) -> Option<Self> {
        use std::ptr::null_mut;
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Memory::{
            CreateFileMappingA, MapViewOfFile, FILE_MAP_WRITE, PAGE_READWRITE,
        };

        if sample_rate != SAMPLE_RATE_HZ {
            return None;
        }

        let size = std::mem::size_of::<LaiveSharedAudioRing>();
        unsafe {
            let handle = CreateFileMappingA(
                INVALID_HANDLE_VALUE, null_mut(), PAGE_READWRITE, 0, size as u32,
                cr"Local\LaiveAudioShmV1".as_ptr().cast(),
            );
            if handle.is_null() {
                return None;
            }
            let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, size);
            if view.Value.is_null() {
                CloseHandle(handle);
                return None;
            }
            let writer = Self { handle, ptr: view.Value.cast() };
            writer.initialize_ring();
            Some(writer)
        }
    }
}

#[cfg(windows)]
impl Drop for ShmAudioWriter {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Memory::{UnmapViewOfFile, MEMORY_MAPPED_VIEW_ADDRESS};
        unsafe {
            (*self.ptr).magic.store(0, Ordering::Release);
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.ptr.cast() });
            CloseHandle(self.handle);
        }
    }
}

#[cfg(unix)]
impl ShmAudioWriter {
    pub fn open_or_create(sample_rate: u32) -> Option<Self> {
        use std::ptr::null_mut;

        if sample_rate != SAMPLE_RATE_HZ {
            return None;
        }

        let size = std::mem::size_of::<LaiveSharedAudioRing>();
        // No Darwin, shm_open usa o modo fornecido. Só o motor pode escrever PCM;
        // o HAL, em outra conta, mapeia este segmento em modo de leitura.
        let mode = if cfg!(target_os = "macos") { 0o644 } else { 0o600 };
        unsafe {
            let name = POSIX_SHM_NAME.as_ptr();
            let mut fd = libc::shm_open(name, libc::O_CREAT | libc::O_EXCL | libc::O_RDWR, mode);
            let created = fd >= 0;
            if !created {
                if std::io::Error::last_os_error().raw_os_error() != Some(libc::EEXIST) {
                    return None;
                }
                fd = libc::shm_open(name, libc::O_RDWR, 0);
                if fd < 0 {
                    return None;
                }
            }
            let cleanup = || {
                libc::close(fd);
                if created {
                    libc::shm_unlink(name);
                }
                None
            };

            let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
            if libc::fstat(fd, metadata.as_mut_ptr()) != 0 {
                return cleanup();
            }
            let metadata = metadata.assume_init();
            if metadata.st_uid != libc::geteuid()
                || (cfg!(target_os = "macos") && (metadata.st_mode & 0o777) != mode as libc::mode_t)
            {
                return cleanup();
            }
            // Darwin permite dimensionar um objeto POSIX uma única vez.
            // Após encerramento abrupto, reaproveita o objeto já dimensionado.
            if metadata.st_size == 0 {
                if libc::ftruncate(fd, size as libc::off_t) != 0 {
                    return cleanup();
                }
            } else if metadata.st_size < size as libc::off_t {
                return cleanup();
            }
            let view = libc::mmap(
                null_mut(), size, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0,
            );
            if view == libc::MAP_FAILED {
                return cleanup();
            }
            let writer = Self {
                fd,
                #[cfg(target_os = "macos")]
                read_index: std::ptr::null(),
                #[cfg(target_os = "macos")]
                next_feedback_probe: std::time::Instant::now(),
                ptr: view.cast(),
            };
            writer.initialize_ring();
            Some(writer)
        }
    }
}

#[cfg(target_os = "macos")]
impl ShmAudioWriter {
    fn refresh_read_index(&mut self) {
        use std::time::{Duration, Instant};

        let now = Instant::now();
        if !self.read_index.is_null() || now < self.next_feedback_probe {
            return;
        }
        self.next_feedback_probe = now + Duration::from_secs(1);
        unsafe {
            let fd = libc::shm_open(POSIX_READ_INDEX_NAME.as_ptr(), libc::O_RDONLY, 0);
            if fd < 0 {
                return;
            }
            let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
            if libc::fstat(fd, metadata.as_mut_ptr()) == 0 {
                let metadata = metadata.assume_init();
                let bytes = std::mem::size_of::<AtomicU32>();
                if metadata.st_size == bytes as libc::off_t
                    && metadata.st_mode & 0o777 == 0o644
                    && is_coreaudio_owner(metadata.st_uid)
                {
                    let view = libc::mmap(std::ptr::null_mut(), bytes, libc::PROT_READ, libc::MAP_SHARED, fd, 0);
                    if view != libc::MAP_FAILED {
                        self.read_index = view.cast();
                    }
                }
            }
            libc::close(fd);
        }
    }
}

#[cfg(target_os = "macos")]
fn is_coreaudio_owner(uid: libc::uid_t) -> bool {
    use std::sync::OnceLock;

    static COREAUDIO_UID: OnceLock<Option<libc::uid_t>> = OnceLock::new();
    uid == 0 || Some(uid) == *COREAUDIO_UID.get_or_init(|| {
        let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut result = std::ptr::null_mut();
        let mut buffer = [0; 4096];
        let status = unsafe {
            libc::getpwnam_r(c"_coreaudiod".as_ptr(), entry.as_mut_ptr(), buffer.as_mut_ptr(), buffer.len(), &mut result)
        };
        if status == 0 && !result.is_null() {
            Some(unsafe { entry.assume_init() }.pw_uid)
        } else {
            None
        }
    })
}

#[cfg(unix)]
impl Drop for ShmAudioWriter {
    fn drop(&mut self) {
        unsafe {
            (*self.ptr).magic.store(0, Ordering::Release);
            libc::shm_unlink(POSIX_SHM_NAME.as_ptr());
            #[cfg(target_os = "macos")]
            if !self.read_index.is_null() {
                libc::munmap(self.read_index.cast_mut().cast(), std::mem::size_of::<AtomicU32>());
            }
            libc::munmap(self.ptr.cast(), std::mem::size_of::<LaiveSharedAudioRing>());
            libc::close(self.fd);
        }
    }
}

#[cfg(not(any(windows, unix)))]
pub struct ShmAudioWriter;

#[cfg(not(any(windows, unix)))]
impl ShmAudioWriter {
    pub fn open_or_create(_sample_rate: u32) -> Option<Self> {
        None
    }
    pub fn push_stereo(&mut self, _left: &[f32], _right: &[f32]) {}
    pub fn push_interleaved(&mut self, _pcm: &[f32]) {}
    pub fn indices(&mut self) -> (u32, u32) {
        (0, 0)
    }
}

#[cfg(all(test, any(windows, unix)))]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_native_layout_and_rejects_mismatched_rates() {
        assert_eq!(std::mem::offset_of!(LaiveSharedAudioRing, write_index), 16);
        assert_eq!(std::mem::offset_of!(LaiveSharedAudioRing, interleaved_pcm), 24);
        assert_eq!(std::mem::size_of::<LaiveSharedAudioRing>(), 24 + 4096 * 2 * 4);
        assert!(ShmAudioWriter::open_or_create(44_100).is_none());
    }
}
