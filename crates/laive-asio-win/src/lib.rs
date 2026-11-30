//! Laive Audio ASIO — Driver ASIO 2.3 COM DLL (x64) para Windows (vMix Studio / OBS obs-asio).
//! Lê os blocos PCM estéreo (48 kHz, Float32LSB) da memória compartilhada `Local\LaiveAudioShmV1`
//! alimentada pelo motor `laive-server`.

#![cfg(windows)]
#![allow(non_snake_case, non_camel_case_types)]

use std::ffi::{c_void, CString};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::{
    CloseHandle, CLASS_E_CLASSNOTAVAILABLE, E_NOINTERFACE, E_POINTER, HANDLE, HMODULE,
    S_FALSE, S_OK, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameA;
use windows_sys::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingA, UnmapViewOfFile, FILE_MAP_WRITE,
    MEMORY_MAPPED_VIEW_ADDRESS,
};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateWaitableTimerExW,
    SetWaitableTimer, WaitForSingleObject, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyA, RegDeleteTreeA, RegSetValueExA, HKEY, HKEY_CLASSES_ROOT,
    HKEY_LOCAL_MACHINE, REG_SZ,
};

// CLSID único do Laive Audio ASIO: {7B92D4E1-4A12-4F8E-9C31-6A55D821E401}
const CLSID_LAIVE_ASIO: GUID = GUID {
    data1: 0x7B92D4E1,
    data2: 0x4A12,
    data3: 0x4F8E,
    data4: [0x9C, 0x31, 0x6A, 0x55, 0xD8, 0x21, 0xE4, 0x01],
};
const CLSID_STR: &str = "{7B92D4E1-4A12-4F8E-9C31-6A55D821E401}";
const DRIVER_NAME: &str = "Laive Audio ASIO";

const IID_IUNKNOWN: GUID = GUID {
    data1: 0x00000000,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};
const IID_ICLASSFACTORY: GUID = GUID {
    data1: 0x00000001,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

const ASE_OK: i32 = 0;
const ASE_NOT_PRESENT: i32 = -1000;
const ASE_HW_MALFUNCTION: i32 = -999;
const ASE_INVALID_PARAMETER: i32 = -998;
const ASE_INVALID_MODE: i32 = -997;
const ASE_SAMPLE_POSITION_NOT_ADVANCING: i32 = -996;
const ASE_NO_CLOCK: i32 = -995;
const ASIO_ST_FLOAT32_LSB: i32 = 19;
const LAIVE_SAMPLE_RATE: u32 = 48_000;
const PRODUCER_BLOCK_FRAMES: usize = (LAIVE_SAMPLE_RATE / 50) as usize;
const LAIVE_SHM_MAGIC: u32 = 0x4C41_5645;
const LAIVE_SHM_VERSION: u32 = 1;
const LAIVE_RING_FRAMES: usize = 4096;
const MIN_BUFFER_FRAMES: i32 = 128;
const MAX_BUFFER_FRAMES: i32 = 1024;
const DEFAULT_BUFFER_FRAMES: i32 = 256;
const BUFFER_GRANULARITY: i32 = 64;
const LAIVE_CHANNELS: usize = 2;

static mut DLL_HMODULE: HMODULE = null_mut();
static DLL_REF_COUNT: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
struct LaiveSharedAudioRing {
    magic: AtomicU32,
    version: AtomicU32,
    sample_rate: AtomicU32,
    channels: AtomicU32,
    write_index: AtomicU32,
    read_index: AtomicU32,
    interleaved_pcm: [AtomicU32; LAIVE_RING_FRAMES * LAIVE_CHANNELS],
}

impl LaiveSharedAudioRing {
    fn compatible(&self) -> bool {
        self.magic.load(Ordering::Acquire) == LAIVE_SHM_MAGIC
            && self.version.load(Ordering::Relaxed) == LAIVE_SHM_VERSION
            && self.sample_rate.load(Ordering::Relaxed) == LAIVE_SAMPLE_RATE
            && self.channels.load(Ordering::Relaxed) == LAIVE_CHANNELS as u32
    }

}

#[repr(C)]
struct AsioChannelInfo {
    channel: i32,
    is_input: i32,
    is_active: i32,
    channel_group: i32,
    sample_type: i32,
    name: [u8; 32],
}

#[repr(C)]
struct AsioBufferInfo {
    is_input: i32,
    channel_num: i32,
    buffers: [*mut c_void; 2],
}

#[repr(C)]
struct AsioCallbacks {
    buffer_switch: Option<unsafe extern "C" fn(i32, i32)>,
    sample_rate_did_change: Option<unsafe extern "C" fn(f64)>,
    asio_message: Option<unsafe extern "C" fn(i32, i32, *mut c_void, *mut f64) -> i32>,
    buffer_switch_time_info: Option<unsafe extern "C" fn(*mut c_void, i32, i32) -> *mut c_void>,
}

#[repr(C)]
struct AsioClockSource {
    index: i32,
    associated_channel: i32,
    associated_group: i32,
    is_current_source: i32,
    name: [u8; 32],
}

#[repr(C)]
struct AsioSamples {
    hi: u32,
    lo: u32,
}

#[repr(C)]
struct AsioTimeStamp {
    hi: u32,
    lo: u32,
}

#[repr(C)]
struct IAsioVtbl {
    QueryInterface: unsafe extern "system" fn(*mut LaiveAsioObject, *const GUID, *mut *mut c_void) -> HRESULT,
    AddRef: unsafe extern "system" fn(*mut LaiveAsioObject) -> u32,
    Release: unsafe extern "system" fn(*mut LaiveAsioObject) -> u32,
    init: unsafe extern "C" fn(*mut LaiveAsioObject, *mut c_void) -> i32,
    getDriverName: unsafe extern "C" fn(*mut LaiveAsioObject, *mut u8),
    getDriverVersion: unsafe extern "C" fn(*mut LaiveAsioObject) -> i32,
    getErrorMessage: unsafe extern "C" fn(*mut LaiveAsioObject, *mut u8),
    start: unsafe extern "C" fn(*mut LaiveAsioObject) -> i32,
    stop: unsafe extern "C" fn(*mut LaiveAsioObject) -> i32,
    getChannels: unsafe extern "C" fn(*mut LaiveAsioObject, *mut i32, *mut i32) -> i32,
    getLatencies: unsafe extern "C" fn(*mut LaiveAsioObject, *mut i32, *mut i32) -> i32,
    getBufferSize: unsafe extern "C" fn(*mut LaiveAsioObject, *mut i32, *mut i32, *mut i32, *mut i32) -> i32,
    canSampleRate: unsafe extern "C" fn(*mut LaiveAsioObject, f64) -> i32,
    getSampleRate: unsafe extern "C" fn(*mut LaiveAsioObject, *mut f64) -> i32,
    setSampleRate: unsafe extern "C" fn(*mut LaiveAsioObject, f64) -> i32,
    getClockSources: unsafe extern "C" fn(*mut LaiveAsioObject, *mut AsioClockSource, *mut i32) -> i32,
    setClockSource: unsafe extern "C" fn(*mut LaiveAsioObject, i32) -> i32,
    getSamplePosition: unsafe extern "C" fn(*mut LaiveAsioObject, *mut AsioSamples, *mut AsioTimeStamp) -> i32,
    getChannelInfo: unsafe extern "C" fn(*mut LaiveAsioObject, *mut AsioChannelInfo) -> i32,
    createBuffers: unsafe extern "C" fn(*mut LaiveAsioObject, *mut AsioBufferInfo, i32, i32, *const AsioCallbacks) -> i32,
    disposeBuffers: unsafe extern "C" fn(*mut LaiveAsioObject) -> i32,
    controlPanel: unsafe extern "C" fn(*mut LaiveAsioObject) -> i32,
    future: unsafe extern "C" fn(*mut LaiveAsioObject, i32, *mut c_void) -> i32,
    outputReady: unsafe extern "C" fn(*mut LaiveAsioObject) -> i32,
}

#[repr(C)]
struct LaiveAsioObject {
    vtbl: *const IAsioVtbl,
    ref_count: AtomicU32,
    buffer_size: usize,
    active_inputs: u8,
    in_bufs: [Vec<f32>; 4], // 2 canais x double-buffer
    cb_switch: Option<unsafe extern "C" fn(i32, i32)>,
    running: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    clock_report: Arc<Mutex<(u64, u64)>>,
}

static ASIO_VTBL: IAsioVtbl = IAsioVtbl {
    QueryInterface: asio_query_interface,
    AddRef: asio_add_ref,
    Release: asio_release,
    init: asio_init,
    getDriverName: asio_get_driver_name,
    getDriverVersion: asio_get_driver_version,
    getErrorMessage: asio_get_error_message,
    start: asio_start,
    stop: asio_stop,
    getChannels: asio_get_channels,
    getLatencies: asio_get_latencies,
    getBufferSize: asio_get_buffer_size,
    canSampleRate: asio_can_sample_rate,
    getSampleRate: asio_get_sample_rate,
    setSampleRate: asio_set_sample_rate,
    getClockSources: asio_get_clock_sources,
    setClockSource: asio_set_clock_source,
    getSamplePosition: asio_get_sample_position,
    getChannelInfo: asio_get_channel_info,
    createBuffers: asio_create_buffers,
    disposeBuffers: asio_dispose_buffers,
    controlPanel: asio_control_panel,
    future: asio_future,
    outputReady: asio_output_ready,
};

fn guid_eq(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

unsafe extern "system" fn asio_query_interface(
    this: *mut LaiveAsioObject,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = unsafe { &*riid };
    if guid_eq(id, &IID_IUNKNOWN) || guid_eq(id, &CLSID_LAIVE_ASIO) {
        unsafe {
            *ppv = this as *mut c_void;
            asio_add_ref(this);
        }
        S_OK
    } else {
        unsafe {
            *ppv = null_mut();
        }
        E_NOINTERFACE
    }
}

unsafe extern "system" fn asio_add_ref(this: *mut LaiveAsioObject) -> u32 {
    unsafe { (*this).ref_count.fetch_add(1, Ordering::AcqRel) + 1 }
}

unsafe extern "system" fn asio_release(this: *mut LaiveAsioObject) -> u32 {
    let prev = unsafe { (*this).ref_count.fetch_sub(1, Ordering::AcqRel) };
    if prev == 1 {
        unsafe {
            let _ = asio_stop(this);
            drop(Box::from_raw(this));
        }
        DLL_REF_COUNT.fetch_sub(1, Ordering::AcqRel);
        0
    } else {
        prev - 1
    }
}

unsafe extern "C" fn asio_init(_this: *mut LaiveAsioObject, _sys_handle: *mut c_void) -> i32 {
    1 // ASIOTrue
}

unsafe extern "C" fn asio_get_driver_name(_this: *mut LaiveAsioObject, name: *mut u8) {
    if !name.is_null() {
        let bytes = DRIVER_NAME.as_bytes();
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), name, bytes.len().min(31));
            *name.add(bytes.len().min(31)) = 0;
        }
    }
}

unsafe extern "C" fn asio_get_driver_version(_this: *mut LaiveAsioObject) -> i32 {
    100
}

unsafe extern "C" fn asio_get_error_message(_this: *mut LaiveAsioObject, msg: *mut u8) {
    if !msg.is_null() {
        unsafe {
            *msg = 0;
        }
    }
}

unsafe extern "C" fn asio_get_channels(
    _this: *mut LaiveAsioObject,
    num_in: *mut i32,
    num_out: *mut i32,
) -> i32 {
    unsafe {
        if !num_in.is_null() {
            *num_in = 2;
        }
        if !num_out.is_null() {
            *num_out = 0;
        }
    }
    ASE_OK
}

unsafe extern "C" fn asio_get_latencies(
    this: *mut LaiveAsioObject,
    in_lat: *mut i32,
    out_lat: *mut i32,
) -> i32 {
    let bs = unsafe { (*this).buffer_size as i32 };
    unsafe {
        if !in_lat.is_null() {
            *in_lat = PRODUCER_BLOCK_FRAMES as i32 + bs;
        }
        if !out_lat.is_null() {
            *out_lat = 0;
        }
    }
    ASE_OK
}

unsafe extern "C" fn asio_get_buffer_size(
    _this: *mut LaiveAsioObject,
    min_s: *mut i32,
    max_s: *mut i32,
    pref_s: *mut i32,
    gran: *mut i32,
) -> i32 {
    unsafe {
        if !min_s.is_null() { *min_s = MIN_BUFFER_FRAMES; }
        if !max_s.is_null() { *max_s = MAX_BUFFER_FRAMES; }
        if !pref_s.is_null() { *pref_s = DEFAULT_BUFFER_FRAMES; }
        if !gran.is_null() { *gran = BUFFER_GRANULARITY; }
    }
    ASE_OK
}

unsafe extern "C" fn asio_can_sample_rate(_this: *mut LaiveAsioObject, sr: f64) -> i32 {
    if sr == f64::from(LAIVE_SAMPLE_RATE) {
        ASE_OK
    } else {
        ASE_NO_CLOCK
    }
}

unsafe extern "C" fn asio_get_sample_rate(_this: *mut LaiveAsioObject, sr: *mut f64) -> i32 {
    if sr.is_null() {
        return ASE_INVALID_PARAMETER;
    }
    unsafe { *sr = f64::from(LAIVE_SAMPLE_RATE) };
    ASE_OK
}

unsafe extern "C" fn asio_set_sample_rate(this: *mut LaiveAsioObject, sr: f64) -> i32 {
    unsafe { asio_can_sample_rate(this, sr) }
}

unsafe extern "C" fn asio_get_clock_sources(
    _this: *mut LaiveAsioObject,
    clocks: *mut AsioClockSource,
    num_sources: *mut i32,
) -> i32 {
    unsafe {
        if !clocks.is_null() {
            (*clocks).index = 0;
            (*clocks).associated_channel = -1;
            (*clocks).associated_group = -1;
            (*clocks).is_current_source = 1;
            let label = b"Laive Internal 48kHz\0";
            std::ptr::copy_nonoverlapping(label.as_ptr(), (*clocks).name.as_mut_ptr(), label.len());
        }
        if !num_sources.is_null() {
            *num_sources = 1;
        }
    }
    ASE_OK
}

unsafe extern "C" fn asio_set_clock_source(_this: *mut LaiveAsioObject, index: i32) -> i32 {
    if index == 0 { ASE_OK } else { ASE_INVALID_PARAMETER }
}

unsafe extern "C" fn asio_get_sample_position(
    this: *mut LaiveAsioObject,
    pos: *mut AsioSamples,
    ts: *mut AsioTimeStamp,
) -> i32 {
    if pos.is_null() || ts.is_null() {
        return ASE_INVALID_PARAMETER;
    }
    let object = unsafe { &*this };
    if !object.running.load(Ordering::Acquire) {
        return ASE_SAMPLE_POSITION_NOT_ADVANCING;
    }
    let Ok(report) = object.clock_report.lock() else {
        return ASE_HW_MALFUNCTION;
    };
    let (samples, nanos) = *report;
    unsafe {
        (*pos).hi = (samples >> 32) as u32;
        (*pos).lo = samples as u32;
        (*ts).hi = (nanos >> 32) as u32;
        (*ts).lo = nanos as u32;
    }
    ASE_OK
}

unsafe extern "C" fn asio_get_channel_info(
    this: *mut LaiveAsioObject,
    info: *mut AsioChannelInfo,
) -> i32 {
    if info.is_null() {
        return ASE_INVALID_PARAMETER;
    }
    unsafe {
        let channel = (*info).channel;
        if (*info).is_input == 0 || !(0..LAIVE_CHANNELS as i32).contains(&channel) {
            return ASE_INVALID_PARAMETER;
        }
        (*info).is_active = i32::from(((*this).active_inputs & (1 << channel)) != 0);
        (*info).channel_group = 0;
        (*info).sample_type = ASIO_ST_FLOAT32_LSB;
        let label = if (*info).channel == 0 {
            b"Laive Master L\0"
        } else {
            b"Laive Master R\0"
        };
        std::ptr::copy_nonoverlapping(label.as_ptr(), (*info).name.as_mut_ptr(), label.len());
    }
    ASE_OK
}

unsafe extern "C" fn asio_create_buffers(
    this: *mut LaiveAsioObject,
    buffer_infos: *mut AsioBufferInfo,
    num_channels: i32,
    buffer_size: i32,
    callbacks: *const AsioCallbacks,
) -> i32 {
    if buffer_infos.is_null() || callbacks.is_null()
        || !(1..=LAIVE_CHANNELS as i32).contains(&num_channels)
        || !(MIN_BUFFER_FRAMES..=MAX_BUFFER_FRAMES).contains(&buffer_size)
        || buffer_size % BUFFER_GRANULARITY != 0
    {
        return ASE_INVALID_PARAMETER;
    }
    let obj = unsafe { &mut *this };
    if obj.running.load(Ordering::Acquire) {
        return ASE_INVALID_MODE;
    }
    let Some(callback) = (unsafe { (*callbacks).buffer_switch }) else {
        return ASE_INVALID_PARAMETER;
    };
    let requested = unsafe { std::slice::from_raw_parts_mut(buffer_infos, num_channels as usize) };
    let mut active_inputs = 0;
    for info in &*requested {
        if info.is_input == 0 || !(0..LAIVE_CHANNELS as i32).contains(&info.channel_num) {
            return ASE_INVALID_PARAMETER;
        }
        let channel_bit = 1 << info.channel_num;
        if active_inputs & channel_bit != 0 {
            return ASE_INVALID_PARAMETER;
        }
        active_inputs |= channel_bit;
    }

    obj.buffer_size = buffer_size as usize;
    obj.cb_switch = Some(callback);
    obj.active_inputs = active_inputs;
    for buf in &mut obj.in_bufs {
        buf.clear();
        buf.resize(obj.buffer_size, 0.0);
    }
    for info in requested {
        let first = info.channel_num as usize * 2;
        info.buffers[0] = obj.in_bufs[first].as_mut_ptr().cast();
        info.buffers[1] = obj.in_bufs[first + 1].as_mut_ptr().cast();
    }
    ASE_OK
}

fn wait_until(deadline: Instant, timer: HANDLE) {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return;
    }
    if !timer.is_null() {
        let due = -(remaining.as_nanos().div_ceil(100) as i64);
        if unsafe { SetWaitableTimer(timer, &due, 0, None, null(), 0) } != 0
            && unsafe { WaitForSingleObject(timer, 100) } == WAIT_OBJECT_0
        {
            return;
        }
    }
    thread::sleep(deadline.saturating_duration_since(Instant::now()));
}

fn performance_time_ns(frequency: i64) -> u64 {
    let mut ticks = 0;
    if frequency <= 0 || unsafe { QueryPerformanceCounter(&mut ticks) } == 0 {
        return 0;
    }
    ((ticks as u128 * 1_000_000_000) / frequency as u128) as u64
}

unsafe extern "C" fn asio_start(this: *mut LaiveAsioObject) -> i32 {
    let obj = unsafe { &mut *this };
    if obj.running.load(Ordering::Acquire) {
        return ASE_OK;
    }
    let Some(callback) = obj.cb_switch else {
        return ASE_INVALID_MODE;
    };

    let running = obj.running.clone();
    let clock_report = obj.clock_report.clone();
    if let Ok(mut report) = clock_report.lock() {
        *report = (0, 0);
    }
    let bs = obj.buffer_size;
    let ptrs: [usize; 4] = std::array::from_fn(|idx| obj.in_bufs[idx].as_mut_ptr() as usize);
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(0);
    obj.running.store(true, Ordering::Release);
    let worker = thread::Builder::new().name("laive-asio".into()).spawn(move || {
        if ready_rx.recv().is_err() {
            return;
        }
        let timer = unsafe {
            CreateWaitableTimerExW(null(), null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS)
        };
        let mut task_index = 0;
        let multimedia_task = unsafe {
            AvSetMmThreadCharacteristicsW(windows_sys::w!("Pro Audio"), &mut task_index)
        };
        let mut frequency = 0;
        unsafe { QueryPerformanceFrequency(&mut frequency) };
        let block_period = Duration::from_secs_f64(bs as f64 / f64::from(LAIVE_SAMPLE_RATE));
        let prefill = PRODUCER_BLOCK_FRAMES + bs;
        let mut deadline = Instant::now();
        let mut next_open_attempt = deadline;
        let mut sample_position = 0;
        let mut handle: HANDLE = null_mut();
        let mut ring_ptr: *mut LaiveSharedAudioRing = null_mut();
        let mut local_read: u32 = 0;
        let mut primed = false;
        let mut db_idx: usize = 0;

        while running.load(Ordering::Acquire) {
            if let Some(ring) = unsafe { ring_ptr.as_ref() }
                && !ring.compatible()
            {
                unsafe {
                    UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: ring_ptr.cast() });
                    CloseHandle(handle);
                }
                ring_ptr = null_mut();
                handle = null_mut();
                primed = false;
            }
            if ring_ptr.is_null() && Instant::now() >= next_open_attempt {
                next_open_attempt = Instant::now() + Duration::from_millis(100);
                unsafe {
                    handle = OpenFileMappingA(FILE_MAP_WRITE, 0, cr"Local\LaiveAudioShmV1".as_ptr().cast());
                    if !handle.is_null() {
                        let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0,
                            std::mem::size_of::<LaiveSharedAudioRing>());
                        let ring = view.Value.cast::<LaiveSharedAudioRing>();
                        if ring.as_ref().is_some_and(LaiveSharedAudioRing::compatible) {
                            ring_ptr = ring;
                            local_read = (*ring).write_index.load(Ordering::Acquire);
                        } else {
                            if !ring.is_null() {
                                UnmapViewOfFile(view);
                            }
                            CloseHandle(handle);
                            handle = null_mut();
                        }
                    }
                }
            }

            let l_out = unsafe { std::slice::from_raw_parts_mut(ptrs[db_idx] as *mut f32, bs) };
            let r_out = unsafe { std::slice::from_raw_parts_mut(ptrs[2 + db_idx] as *mut f32, bs) };
            if let Some(ring) = unsafe { ring_ptr.as_ref() } {
                let w = ring.write_index.load(Ordering::Acquire);
                let mut available = w.wrapping_sub(local_read) as usize;
                // Uma volta no anel ou reinício do host invalida a posição anterior.
                if available > LAIVE_RING_FRAMES {
                    local_read = w;
                    available = 0;
                    primed = false;
                } else if available > LAIVE_RING_FRAMES - PRODUCER_BLOCK_FRAMES {
                    local_read = w.wrapping_sub(prefill as u32);
                    available = prefill;
                }
                if available < bs {
                    primed = false;
                }
                primed |= available >= prefill;
                if primed {
                    let first = local_read;
                    for (offset, (l, r)) in l_out.iter_mut().zip(&mut *r_out).enumerate() {
                        let slot = first.wrapping_add(offset as u32) as usize % LAIVE_RING_FRAMES * 2;
                        *l = f32::from_bits(ring.interleaved_pcm[slot].load(Ordering::Relaxed));
                        *r = f32::from_bits(ring.interleaved_pcm[slot + 1].load(Ordering::Relaxed));
                    }
                    local_read = local_read.wrapping_add(bs as u32);
                    ring.read_index.store(local_read, Ordering::Release);
                }
            }
            if !primed {
                l_out.fill(0.0);
                r_out.fill(0.0);
            }

            if let Ok(mut report) = clock_report.lock() {
                *report = (sample_position, performance_time_ns(frequency));
            }
            unsafe { callback(db_idx as i32, 1) };
            db_idx ^= 1;

            // Desconta do intervalo o tempo gasto no callback e não dispara callbacks em rajada.
            deadline += block_period;
            sample_position += bs as u64;
            let now = Instant::now();
            if deadline < now {
                let missed = (now.duration_since(deadline).as_nanos() / block_period.as_nanos() + 1) as u64;
                deadline += Duration::from_nanos(block_period.as_nanos() as u64 * missed);
                sample_position += bs as u64 * missed;
            }
            wait_until(deadline, timer);
        }

        unsafe {
            if !ring_ptr.is_null() {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: ring_ptr.cast() });
                CloseHandle(handle);
            }
            if !timer.is_null() {
                CloseHandle(timer);
            }
            if !multimedia_task.is_null() {
                AvRevertMmThreadCharacteristics(multimedia_task);
            }
        }
    });

    match worker {
        Ok(worker) => {
            obj.worker = Some(worker);
            // O primeiro callback pode consultar o objeto assim que a thread sair da espera.
            let _ = ready_tx.send(());
            ASE_OK
        }
        Err(_) => {
            obj.running.store(false, Ordering::Release);
            ASE_HW_MALFUNCTION
        }
    }
}

unsafe extern "C" fn asio_stop(this: *mut LaiveAsioObject) -> i32 {
    let worker = {
        let obj = unsafe { &mut *this };
        if obj.worker.as_ref().is_some_and(|worker| worker.thread().id() == thread::current().id()) {
            return ASE_INVALID_MODE;
        }
        obj.running.store(false, Ordering::Release);
        obj.worker.take()
    };
    if let Some(worker) = worker {
        let _ = worker.join();
    }
    ASE_OK
}

unsafe extern "C" fn asio_dispose_buffers(this: *mut LaiveAsioObject) -> i32 {
    let status = unsafe { asio_stop(this) };
    if status == ASE_OK {
        let obj = unsafe { &mut *this };
        obj.cb_switch = None;
        obj.active_inputs = 0;
        obj.in_bufs.iter_mut().for_each(Vec::clear);
    }
    status
}

unsafe extern "C" fn asio_control_panel(_this: *mut LaiveAsioObject) -> i32 {
    ASE_OK
}

unsafe extern "C" fn asio_future(_this: *mut LaiveAsioObject, _sel: i32, _opt: *mut c_void) -> i32 {
    ASE_INVALID_PARAMETER
}

unsafe extern "C" fn asio_output_ready(_this: *mut LaiveAsioObject) -> i32 {
    ASE_NOT_PRESENT
}

// ---------------- COM ClassFactory & Exports ----------------

#[repr(C)]
struct IClassFactoryVtbl {
    QueryInterface: unsafe extern "system" fn(*mut ClassFactory, *const GUID, *mut *mut c_void) -> HRESULT,
    AddRef: unsafe extern "system" fn(*mut ClassFactory) -> u32,
    Release: unsafe extern "system" fn(*mut ClassFactory) -> u32,
    CreateInstance: unsafe extern "system" fn(*mut ClassFactory, *mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    LockServer: unsafe extern "system" fn(*mut ClassFactory, i32) -> HRESULT,
}

#[repr(C)]
struct ClassFactory {
    vtbl: *const IClassFactoryVtbl,
}

static FACTORY_VTBL: IClassFactoryVtbl = IClassFactoryVtbl {
    QueryInterface: cf_query_interface,
    AddRef: cf_add_ref,
    Release: cf_release,
    CreateInstance: cf_create_instance,
    LockServer: cf_lock_server,
};

static mut FACTORY_INSTANCE: ClassFactory = ClassFactory {
    vtbl: &FACTORY_VTBL,
};

unsafe extern "system" fn cf_query_interface(
    this: *mut ClassFactory,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    let id = unsafe { &*riid };
    if guid_eq(id, &IID_IUNKNOWN) || guid_eq(id, &IID_ICLASSFACTORY) {
        unsafe { *ppv = this as *mut c_void; }
        S_OK
    } else {
        unsafe { *ppv = null_mut(); }
        E_NOINTERFACE
    }
}

unsafe extern "system" fn cf_add_ref(_this: *mut ClassFactory) -> u32 { 1 }
unsafe extern "system" fn cf_release(_this: *mut ClassFactory) -> u32 { 1 }

unsafe extern "system" fn cf_create_instance(
    _this: *mut ClassFactory,
    _outer: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    let obj = Box::into_raw(Box::new(LaiveAsioObject {
        vtbl: &ASIO_VTBL,
        ref_count: AtomicU32::new(1),
        buffer_size: DEFAULT_BUFFER_FRAMES as usize,
        active_inputs: 0,
        in_bufs: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
        cb_switch: None,
        running: Arc::new(AtomicBool::new(false)),
        worker: None,
        clock_report: Arc::new(Mutex::new((0, 0))),
    }));
    DLL_REF_COUNT.fetch_add(1, Ordering::AcqRel);
    let hr = unsafe { asio_query_interface(obj, riid, ppv) };
    unsafe { asio_release(obj); }
    hr
}

unsafe extern "system" fn cf_lock_server(_this: *mut ClassFactory, _lock: i32) -> HRESULT {
    S_OK
}

/// # Safety
/// Called by the Windows loader. On process attach, `hinst` must be this DLL's valid module handle.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(hinst: HMODULE, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == 1 {
        unsafe { DLL_HMODULE = hinst; }
    }
    1
}

/// # Safety
/// Non-null `rclsid` and `riid` must point to readable GUIDs and `ppv` to writable storage
/// for a COM interface pointer. The caller owns the returned COM reference on success.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if rclsid.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    if guid_eq(unsafe { &*rclsid }, &CLSID_LAIVE_ASIO) {
        unsafe { cf_query_interface(&raw mut FACTORY_INSTANCE, riid, ppv) }
    } else {
        CLASS_E_CLASSNOTAVAILABLE
    }
}

/// # Safety
/// The caller must keep this module loaded through the call and follow COM unload rules.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllCanUnloadNow() -> HRESULT {
    if DLL_REF_COUNT.load(Ordering::Acquire) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

fn reg_set_str(root: HKEY, subkey: &str, name: Option<&str>, value: &str) -> bool {
    let Ok(sk) = CString::new(subkey) else { return false; };
    let Ok(val) = CString::new(value) else { return false; };
    let mut hkey: HKEY = null_mut();
    let status = unsafe { RegCreateKeyA(root, sk.as_ptr() as *const u8, &mut hkey) };
    if status != 0 {
        return false;
    }
    let cname = name.and_then(|n| CString::new(n).ok());
    let name_ptr = cname.as_ref().map_or(null(), |c| c.as_ptr() as *const u8);
    let ok = unsafe {
        RegSetValueExA(
            hkey,
            name_ptr,
            0,
            REG_SZ,
            val.as_ptr() as *const u8,
            (val.as_bytes().len() + 1) as u32,
        ) == 0
    };
    unsafe { RegCloseKey(hkey); }
    ok
}

/// # Safety
/// Call after the loader has initialized this DLL's module handle, in the process performing registration.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllRegisterServer() -> HRESULT {
    let mut path_buf = [0u8; 512];
    let len = unsafe { GetModuleFileNameA(DLL_HMODULE, path_buf.as_mut_ptr(), path_buf.len() as u32) };
    let dll_path = String::from_utf8_lossy(&path_buf[..len as usize]).to_string();

    let clsid_key = format!("CLSID\\{CLSID_STR}");
    let inproc_key = format!("CLSID\\{CLSID_STR}\\InprocServer32");
    let asio_key = format!("SOFTWARE\\ASIO\\{DRIVER_NAME}");

    let ok = reg_set_str(HKEY_CLASSES_ROOT, &clsid_key, None, DRIVER_NAME)
        && reg_set_str(HKEY_CLASSES_ROOT, &inproc_key, None, &dll_path)
        && reg_set_str(HKEY_CLASSES_ROOT, &inproc_key, Some("ThreadingModel"), "Apartment")
        && reg_set_str(HKEY_LOCAL_MACHINE, &asio_key, Some("CLSID"), CLSID_STR)
        && reg_set_str(HKEY_LOCAL_MACHINE, &asio_key, Some("Description"), DRIVER_NAME);

    if ok { S_OK } else { E_NOINTERFACE }
}

/// # Safety
/// The caller must keep this module loaded through the call and intend to remove its COM and ASIO registration.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllUnregisterServer() -> HRESULT {
    if let Ok(k) = CString::new(format!("CLSID\\{CLSID_STR}")) {
        unsafe { RegDeleteTreeA(HKEY_CLASSES_ROOT, k.as_ptr() as *const u8); }
    }
    if let Ok(k) = CString::new(format!("SOFTWARE\\ASIO\\{DRIVER_NAME}")) {
        unsafe { RegDeleteTreeA(HKEY_LOCAL_MACHINE, k.as_ptr() as *const u8); }
    }
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn ignore_switch(_index: i32, _direct: i32) {}

    fn with_driver(test: impl FnOnce(*mut LaiveAsioObject)) {
        let mut driver = null_mut();
        unsafe {
            assert_eq!(
                cf_create_instance(null_mut(), null_mut(), &CLSID_LAIVE_ASIO, &mut driver),
                S_OK
            );
        }
        let driver = driver.cast();
        test(driver);
        unsafe { asio_release(driver) };
    }

    #[test]
    fn only_the_shared_pcm_rate_is_accepted() {
        with_driver(|obj| unsafe {
            let mut rate = 0.0;
            assert_eq!(asio_get_sample_rate(obj, &mut rate), ASE_OK);
            assert_eq!(rate, 48_000.0);
            assert_eq!(asio_can_sample_rate(obj, 48_000.0), ASE_OK);
            assert_ne!(asio_can_sample_rate(obj, 44_100.0), ASE_OK);
            assert_ne!(asio_set_sample_rate(obj, 44_100.0), ASE_OK);
            assert_eq!(asio_get_sample_rate(obj, &mut rate), ASE_OK);
            assert_eq!(rate, 48_000.0);
        });
    }

    #[test]
    fn right_channel_uses_right_buffers_even_when_requested_first() {
        with_driver(|obj| unsafe {
            let callbacks = AsioCallbacks {
                buffer_switch: Some(ignore_switch),
                sample_rate_did_change: None,
                asio_message: None,
                buffer_switch_time_info: None,
            };
            let mut requested = AsioBufferInfo {
                is_input: 1,
                channel_num: 1,
                buffers: [null_mut(); 2],
            };
            assert_eq!(asio_create_buffers(obj, &mut requested, 1, 128, &callbacks), ASE_OK);
            assert_eq!(requested.buffers[0], (*obj).in_bufs[2].as_mut_ptr().cast());
            assert_eq!(requested.buffers[1], (*obj).in_bufs[3].as_mut_ptr().cast());
        });
    }
}
