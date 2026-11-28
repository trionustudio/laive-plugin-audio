use std::sync::atomic::{AtomicU32, Ordering};

pub const LAIVE_SHM_MAGIC: u32 = 0x4C41_5645; // "LAVE"
pub const LAIVE_SHM_VERSION: u32 = 1;
pub const LAIVE_RING_FRAMES: usize = 4096;
pub const LAIVE_CHANNELS: usize = 2;

#[repr(C)]
pub struct LaiveSharedAudioRing {
    pub magic: u32,
    pub version: u32,
    pub sample_rate: u32,
    pub channels: u32,
    pub write_index: AtomicU32,
    pub read_index: AtomicU32,
    pub interleaved_pcm: [f32; LAIVE_RING_FRAMES * LAIVE_CHANNELS],
}

#[cfg(windows)]
pub struct ShmAudioWriter {
    _handle: windows_sys::Win32::Foundation::HANDLE,
    ptr: *mut LaiveSharedAudioRing,
}

#[cfg(windows)]
unsafe impl Send for ShmAudioWriter {}

#[cfg(windows)]
impl ShmAudioWriter {
    pub fn open_or_create(sample_rate: u32) -> Option<Self> {
        use std::ffi::CString;
        use std::ptr::null_mut;
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Memory::{
            CreateFileMappingA, MapViewOfFile, FILE_MAP_ALL_ACCESS, PAGE_READWRITE,
        };

        let size = std::mem::size_of::<LaiveSharedAudioRing>() as u32;
        let name = CString::new("Local\\LaiveAudioShmV1").ok()?;

        unsafe {
            let handle = CreateFileMappingA(
                INVALID_HANDLE_VALUE,
                null_mut(),
                PAGE_READWRITE,
                0,
                size,
                name.as_ptr() as *const u8,
            );
            if handle.is_null() {
                return None;
            }
            let view = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, size as usize);
            if view.Value.is_null() {
                CloseHandle(handle);
                return None;
            }
            let ptr = view.Value as *mut LaiveSharedAudioRing;
            (*ptr).magic = LAIVE_SHM_MAGIC;
            (*ptr).version = LAIVE_SHM_VERSION;
            (*ptr).sample_rate = sample_rate;
            (*ptr).channels = LAIVE_CHANNELS as u32;
            (*ptr).write_index.store(0, Ordering::Release);
            (*ptr).read_index.store(0, Ordering::Release);
            Some(Self {
                _handle: handle,
                ptr,
            })
        }
    }

    /// `pcm`: frames L R L R… já na taxa do anel.
    pub fn push_interleaved(&mut self, pcm: &[f32]) {
        unsafe {
            let ring = &mut *self.ptr;
            let mut w = ring.write_index.load(Ordering::Acquire) as usize;
            for frame in pcm.as_chunks::<LAIVE_CHANNELS>().0 {
                let slot = (w % LAIVE_RING_FRAMES) * LAIVE_CHANNELS;
                ring.interleaved_pcm[slot] = frame[0];
                ring.interleaved_pcm[slot + 1] = frame[1];
                w = w.wrapping_add(1);
            }
            ring.write_index.store(w as u32, Ordering::Release);
        }
    }

    /// `(write_index, read_index)`: o driver publica o `read_index` a cada bloco que lê.
    pub fn indices(&self) -> (u32, u32) {
        unsafe {
            let ring = &*self.ptr;
            (ring.write_index.load(Ordering::Acquire), ring.read_index.load(Ordering::Acquire))
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        unsafe { (*self.ptr).sample_rate = sample_rate };
    }

    pub fn push_stereo(&mut self, left: &[f32], right: &[f32]) {
        let frames = left.len().min(right.len());
        unsafe {
            let ring = &mut *self.ptr;
            let mut w = ring.write_index.load(Ordering::Acquire) as usize;
            for i in 0..frames {
                let slot = (w % LAIVE_RING_FRAMES) * LAIVE_CHANNELS;
                ring.interleaved_pcm[slot] = left[i];
                ring.interleaved_pcm[slot + 1] = right[i];
                w = w.wrapping_add(1);
            }
            ring.write_index.store(w as u32, Ordering::Release);
        }
    }
}

#[cfg(windows)]
impl Drop for ShmAudioWriter {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Memory::{UnmapViewOfFile, MEMORY_MAPPED_VIEW_ADDRESS};
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.ptr as *mut std::ffi::c_void,
            });
            CloseHandle(self._handle);
        }
    }
}

#[cfg(unix)]
pub struct ShmAudioWriter {
    fd: libc::c_int,
    ptr: *mut LaiveSharedAudioRing,
}

#[cfg(unix)]
unsafe impl Send for ShmAudioWriter {}

#[cfg(unix)]
impl ShmAudioWriter {
    pub fn open_or_create(sample_rate: u32) -> Option<Self> {
        use std::ffi::CString;
        use std::ptr::null_mut;

        let name = CString::new("/laive_audio_v1").ok()?;
        let size = std::mem::size_of::<LaiveSharedAudioRing>();

        unsafe {
            let fd = libc::shm_open(name.as_ptr(), libc::O_CREAT | libc::O_RDWR, 0o666);
            if fd < 0 {
                return None;
            }
            if libc::ftruncate(fd, size as libc::off_t) != 0 {
                libc::close(fd);
                return None;
            }
            let view = libc::mmap(
                null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            );
            if view == libc::MAP_FAILED {
                libc::close(fd);
                return None;
            }
            let ptr = view as *mut LaiveSharedAudioRing;
            (*ptr).magic = LAIVE_SHM_MAGIC;
            (*ptr).version = LAIVE_SHM_VERSION;
            (*ptr).sample_rate = sample_rate;
            (*ptr).channels = LAIVE_CHANNELS as u32;
            (*ptr).write_index.store(0, Ordering::Release);
            (*ptr).read_index.store(0, Ordering::Release);
            Some(Self { fd, ptr })
        }
    }

    pub fn push_interleaved(&mut self, pcm: &[f32]) {
        unsafe {
            let ring = &mut *self.ptr;
            let mut w = ring.write_index.load(Ordering::Acquire) as usize;
            for frame in pcm.as_chunks::<LAIVE_CHANNELS>().0 {
                let slot = (w % LAIVE_RING_FRAMES) * LAIVE_CHANNELS;
                ring.interleaved_pcm[slot] = frame[0];
                ring.interleaved_pcm[slot + 1] = frame[1];
                w = w.wrapping_add(1);
            }
            ring.write_index.store(w as u32, Ordering::Release);
        }
    }

    pub fn indices(&self) -> (u32, u32) {
        unsafe {
            let ring = &*self.ptr;
            (ring.write_index.load(Ordering::Acquire), ring.read_index.load(Ordering::Acquire))
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        unsafe { (*self.ptr).sample_rate = sample_rate };
    }

    pub fn push_stereo(&mut self, left: &[f32], right: &[f32]) {
        let frames = left.len().min(right.len());
        unsafe {
            let ring = &mut *self.ptr;
            let mut w = ring.write_index.load(Ordering::Acquire) as usize;
            for i in 0..frames {
                let slot = (w % LAIVE_RING_FRAMES) * LAIVE_CHANNELS;
                ring.interleaved_pcm[slot] = left[i];
                ring.interleaved_pcm[slot + 1] = right[i];
                w = w.wrapping_add(1);
            }
            ring.write_index.store(w as u32, Ordering::Release);
        }
    }
}

#[cfg(unix)]
impl Drop for ShmAudioWriter {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(
                self.ptr as *mut libc::c_void,
                std::mem::size_of::<LaiveSharedAudioRing>(),
            );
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
    pub fn indices(&self) -> (u32, u32) {
        (0, 0)
    }
    pub fn set_sample_rate(&mut self, _sample_rate: u32) {}
}
