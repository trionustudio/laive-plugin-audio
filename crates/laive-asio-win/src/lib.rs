//! Laive Audio ASIO — Driver ASIO 2.3 COM DLL (x64) para Windows (vMix Studio / OBS obs-asio).
//! Lê os blocos PCM estéreo (48 kHz, Float32LSB) da memória compartilhada `Local\LaiveAudioShmV1`
//! alimentada pelo motor `laive-server`.

#![cfg(windows)]
#![allow(non_snake_case, non_camel_case_types)]

use std::ffi::{c_void, CString};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::{
    CloseHandle, CLASS_E_CLASSNOTAVAILABLE, E_NOINTERFACE, E_POINTER, HANDLE, HMODULE,
    S_FALSE, S_OK,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameA;
use windows_sys::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingA, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    MEMORY_MAPPED_VIEW_ADDRESS,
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
const ASE_SUCCESS: i32 = 0x3f4847a0;
const ASE_INVALID_PARAMETER: i32 = -998;
const ASIO_ST_FLOAT32_LSB: i32 = 19;
const LAIVE_RING_FRAMES: usize = 4096;
const LAIVE_CHANNELS: usize = 2;

static mut DLL_HMODULE: HMODULE = null_mut();
static DLL_REF_COUNT: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
struct LaiveSharedAudioRing {
    magic: u32,
    version: u32,
    sample_rate: u32,
    channels: u32,
    write_index: AtomicU32,
    read_index: AtomicU32,
    interleaved_pcm: [f32; LAIVE_RING_FRAMES * LAIVE_CHANNELS],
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
    sample_rate: f64,
    buffer_size: usize,
    in_bufs: [Vec<f32>; 4], // 2 canais x double-buffer
    cb_switch: Option<unsafe extern "C" fn(i32, i32)>,
    running: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    sample_pos: u64,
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
            *in_lat = bs;
        }
        if !out_lat.is_null() {
            *out_lat = bs;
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
        if !min_s.is_null() { *min_s = 128; }
        if !max_s.is_null() { *max_s = 1024; }
        if !pref_s.is_null() { *pref_s = 256; }
        if !gran.is_null() { *gran = 64; }
    }
    ASE_OK
}

unsafe extern "C" fn asio_can_sample_rate(_this: *mut LaiveAsioObject, sr: f64) -> i32 {
    if (sr - 48000.0).abs() < 1.0 || (sr - 44100.0).abs() < 1.0 {
        ASE_OK
    } else {
        ASE_INVALID_PARAMETER
    }
}

unsafe extern "C" fn asio_get_sample_rate(this: *mut LaiveAsioObject, sr: *mut f64) -> i32 {
    if !sr.is_null() {
        unsafe { *sr = (*this).sample_rate; }
    }
    ASE_OK
}

unsafe extern "C" fn asio_set_sample_rate(this: *mut LaiveAsioObject, sr: f64) -> i32 {
    unsafe { (*this).sample_rate = sr; }
    ASE_OK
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

unsafe extern "C" fn asio_set_clock_source(_this: *mut LaiveAsioObject, _index: i32) -> i32 {
    ASE_OK
}

unsafe extern "C" fn asio_get_sample_position(
    this: *mut LaiveAsioObject,
    pos: *mut AsioSamples,
    ts: *mut AsioTimeStamp,
) -> i32 {
    let p = unsafe { (*this).sample_pos };
    unsafe {
        if !pos.is_null() {
            (*pos).hi = (p >> 32) as u32;
            (*pos).lo = (p & 0xFFFF_FFFF) as u32;
        }
        if !ts.is_null() {
            (*ts).hi = 0;
            (*ts).lo = 0;
        }
    }
    ASE_OK
}

unsafe extern "C" fn asio_get_channel_info(
    _this: *mut LaiveAsioObject,
    info: *mut AsioChannelInfo,
) -> i32 {
    if info.is_null() {
        return ASE_INVALID_PARAMETER;
    }
    unsafe {
        (*info).is_active = 1;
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
    if buffer_infos.is_null() || callbacks.is_null() || buffer_size <= 0 {
        return ASE_INVALID_PARAMETER;
    }
    let obj = unsafe { &mut *this };
    obj.buffer_size = buffer_size as usize;
    obj.cb_switch = unsafe { (*callbacks).buffer_switch };

    for buf in &mut obj.in_bufs {
        buf.clear();
        buf.resize(obj.buffer_size, 0.0);
    }

    for i in 0..(num_channels.min(2) as usize) {
        let info = unsafe { &mut *buffer_infos.add(i) };
        info.buffers[0] = obj.in_bufs[i * 2].as_mut_ptr() as *mut c_void;
        info.buffers[1] = obj.in_bufs[i * 2 + 1].as_mut_ptr() as *mut c_void;
    }

    ASE_OK
}

unsafe extern "C" fn asio_start(this: *mut LaiveAsioObject) -> i32 {
    let obj = unsafe { &mut *this };
    if obj.running.load(Ordering::Acquire) {
        return ASE_OK;
    }
    obj.running.store(true, Ordering::Release);

    let running = obj.running.clone();
    let cb = obj.cb_switch;
    let bs = obj.buffer_size;
    let sr = obj.sample_rate;
    let ptrs = [
        obj.in_bufs[0].as_mut_ptr() as usize,
        obj.in_bufs[1].as_mut_ptr() as usize,
        obj.in_bufs[2].as_mut_ptr() as usize,
        obj.in_bufs[3].as_mut_ptr() as usize,
    ];

    obj.worker = Some(thread::spawn(move || {
        let sleep_us = ((bs as f64 / sr) * 1_000_000.0).max(1000.0) as u64;
        let name = CString::new("Local\\LaiveAudioShmV1").unwrap();
        let mut handle: HANDLE = null_mut();
        let mut ring_ptr: *mut LaiveSharedAudioRing = null_mut();
        let mut local_read: u32 = 0;
        let mut db_idx: usize = 0;

        while running.load(Ordering::Acquire) {
            if ring_ptr.is_null() {
                unsafe {
                    handle = OpenFileMappingA(FILE_MAP_ALL_ACCESS, 0, name.as_ptr() as *const u8);
                    if !handle.is_null() {
                        let view = MapViewOfFile(
                            handle,
                            FILE_MAP_ALL_ACCESS,
                            0,
                            0,
                            std::mem::size_of::<LaiveSharedAudioRing>(),
                        );
                        if !view.Value.is_null() {
                            ring_ptr = view.Value as *mut LaiveSharedAudioRing;
                            local_read = (*ring_ptr).write_index.load(Ordering::Acquire);
                        }
                    }
                }
            }

            let l_out = unsafe { std::slice::from_raw_parts_mut(ptrs[db_idx] as *mut f32, bs) };
            let r_out = unsafe { std::slice::from_raw_parts_mut(ptrs[2 + db_idx] as *mut f32, bs) };

            if !ring_ptr.is_null() {
                unsafe {
                    let ring = &*ring_ptr;
                    let w = ring.write_index.load(Ordering::Acquire);
                    let mut avail = w.wrapping_sub(local_read) as usize;
                    // O escritor deu a volta no anel (ou o índice ficou inválido): os dados atrasados já
                    // foram sobrescritos. Pula para uma posição segura em vez de tocar áudio embaralhado.
                    if avail + bs > LAIVE_RING_FRAMES {
                        local_read = w.wrapping_sub((LAIVE_RING_FRAMES / 2) as u32);
                        avail = LAIVE_RING_FRAMES / 2;
                    }
                    if avail >= bs {
                        for i in 0..bs {
                            let slot = ((local_read as usize) % LAIVE_RING_FRAMES) * LAIVE_CHANNELS;
                            l_out[i] = ring.interleaved_pcm[slot];
                            r_out[i] = ring.interleaved_pcm[slot + 1];
                            local_read = local_read.wrapping_add(1);
                        }
                        // Publica a posição de leitura: o Laive Bridge (destino) usa para medir o
                        // tamanho do buffer e manter a memória compartilhada no nível certo.
                        ring.read_index.store(local_read, Ordering::Release);
                    } else {
                        l_out.fill(0.0);
                        r_out.fill(0.0);
                    }
                }
            } else {
                l_out.fill(0.0);
                r_out.fill(0.0);
            }

            if let Some(switch_fn) = cb {
                unsafe { switch_fn(db_idx as i32, 1) };
            }
            db_idx ^= 1;
            thread::sleep(Duration::from_micros(sleep_us));
        }

        if !ring_ptr.is_null() {
            unsafe {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: ring_ptr as *mut c_void,
                });
                CloseHandle(handle);
            }
        }
    }));

    ASE_OK
}

unsafe extern "C" fn asio_stop(this: *mut LaiveAsioObject) -> i32 {
    let obj = unsafe { &mut *this };
    obj.running.store(false, Ordering::Release);
    if let Some(h) = obj.worker.take() {
        let _ = h.join();
    }
    ASE_OK
}

unsafe extern "C" fn asio_dispose_buffers(this: *mut LaiveAsioObject) -> i32 {
    unsafe { asio_stop(this) }
}

unsafe extern "C" fn asio_control_panel(_this: *mut LaiveAsioObject) -> i32 {
    ASE_OK
}

unsafe extern "C" fn asio_future(_this: *mut LaiveAsioObject, _sel: i32, _opt: *mut c_void) -> i32 {
    ASE_SUCCESS
}

unsafe extern "C" fn asio_output_ready(_this: *mut LaiveAsioObject) -> i32 {
    ASE_OK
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
        sample_rate: 48000.0,
        buffer_size: 256,
        in_bufs: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
        cb_switch: None,
        running: Arc::new(AtomicBool::new(false)),
        worker: None,
        sample_pos: 0,
    }));
    DLL_REF_COUNT.fetch_add(1, Ordering::AcqRel);
    let hr = unsafe { asio_query_interface(obj, riid, ppv) };
    unsafe { asio_release(obj); }
    hr
}

unsafe extern "system" fn cf_lock_server(_this: *mut ClassFactory, _lock: i32) -> HRESULT {
    S_OK
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(hinst: HMODULE, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == 1 {
        unsafe { DLL_HMODULE = hinst; }
    }
    1
}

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
