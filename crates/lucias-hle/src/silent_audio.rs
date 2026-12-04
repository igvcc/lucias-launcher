//! A silent audio output for a PC that has none (`LUCIAS_SILENT_AUDIO=1`,
//! off by default). The title mixes into the PC's default output (WASAPI,
//! through COM) and waits for it while it loads: with every output unplugged
//! or switched off it stood on a black picture for good (run 014542).
//!
//! The title's `CoCreateInstance` is ours ([`import`]): of the device
//! enumerator the real one is asked first, and only while it has no default
//! output is the title given one of ours, whose client takes what is mixed at
//! the speed an output would, and drops it. Everything else is the host's.
//!
//! Layouts are the interfaces' documented ones (mmdeviceapi.h,
//! audioclient.h). The objects live for the run.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

type This = *mut *const c_void;
type Hresult = i32;
type Guid = [u32; 4];

const OK: Hresult = 0;
const E_NOINTERFACE: Hresult = 0x8000_4002_u32 as i32;
const E_POINTER: Hresult = 0x8000_4003_u32 as i32;
const E_NOTIMPL: Hresult = 0x8000_4001_u32 as i32;
const E_INVALIDARG: Hresult = 0x8007_0057_u32 as i32;

const RATE: u32 = 48_000;
/// Ten milliseconds, and what the buffer holds (three of them).
const PERIOD: u32 = RATE / 100;
const FRAMES: u32 = 3 * PERIOD;
/// Two channels of 32-bit floats.
const FRAME_BYTES: u32 = 8;

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    [a, b as u32 | (c as u32) << 16, u32::from_le_bytes([d[0], d[1], d[2], d[3]]), u32::from_le_bytes([d[4], d[5], d[6], d[7]])]
}

const CLSID_ENUMERATOR: Guid = guid(0xBCDE_0395, 0xE52F, 0x467C, [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E]);
const IID_AUDIO_CLIENT: Guid = guid(0x1CB9_AD4C, 0xDBFA, 0x4C32, [0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2]);
const IID_RENDER_CLIENT: Guid = guid(0xF294_ACFC, 0x3146, 0x4483, [0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2]);
const IID_AUDIO_CLOCK: Guid = guid(0xCD63_314F, 0x3FBA, 0x4A1B, [0x81, 0x2C, 0xEF, 0x96, 0x35, 0x87, 0x28, 0xE7]);
const IID_SPATIAL: Guid = guid(0xBBF8_E066, 0xAAAA, 0x49BE, [0x9A, 0x4D, 0xFD, 0x2A, 0x85, 0x8E, 0xA2, 0x7F]);
const SUBTYPE_FLOAT: Guid = guid(3, 0, 0x10, [0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]);

#[repr(C)]
#[derive(Clone, Copy)]
struct Format {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_second: u32,
    block: u16,
    bits: u16,
    extra: u16,
    valid_bits: u16,
    mask: [u16; 2],
    subtype: [u16; 8],
}
const _: () = assert!(size_of::<Format>() == 40);

fn format() -> Format {
    format_of(2)
}

/// Floats of `channels` channels (a speaker's object is one).
fn format_of(channels: u16) -> Format {
    let words = SUBTYPE_FLOAT.map(|w| [w as u16, (w >> 16) as u16]);
    Format {
        tag: 0xFFFE,
        channels,
        rate: RATE,
        bytes_per_second: RATE * 4 * u32::from(channels),
        block: 4 * channels,
        bits: 32,
        extra: 22,
        valid_bits: 32,
        mask: [if channels == 1 { 4 } else { 3 }, 0],
        subtype: std::array::from_fn(|i| words[i / 2][i % 2]),
    }
}

/// The output's clock: how many frames were handed over, and since when it
/// runs; what it plays is what time has passed, but never more than it has.
struct Client {
    written: u64,
    played: u64,
    ticked: Option<Instant>,
}

impl Client {
    fn padding(&mut self, now: Instant) -> u32 {
        if let Some(at) = self.ticked {
            let due = (now - at).as_micros() as u64 * u64::from(RATE) / 1_000_000;
            if due > 0 {
                self.played = (self.played + due).min(self.written);
                self.ticked = Some(now);
            }
        }
        (self.written - self.played) as u32
    }
}

static CLIENT: Mutex<Client> = Mutex::new(Client { written: 0, played: 0, ticked: None });
/// The events of the spatial streams, each set once a period.
static EVENTS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static EVENT: AtomicUsize = AtomicUsize::new(0);
static BUFFER: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn client() -> std::sync::MutexGuard<'static, Client> {
    CLIENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// An interface of ours: its table, and nothing else.
#[repr(transparent)]
struct Object(*const *const c_void);
// SAFETY: a pointer to a table that is never written.
unsafe impl Sync for Object {}
// SAFETY: as above.
unsafe impl Send for Object {}

/// A table of functions, shared by every thread.
struct Table<const N: usize>([*const c_void; N]);
// SAFETY: function addresses.
unsafe impl<const N: usize> Sync for Table<N> {}

fn object(o: &'static Object) -> *mut c_void {
    std::ptr::from_ref(o).cast_mut().cast()
}

/// # Safety
/// `out` is a valid place for a pointer, or null.
unsafe fn put<T>(out: *mut T, value: T) -> Hresult {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: the caller's.
    unsafe { out.write_unaligned(value) };
    OK
}

fn read_guid(id: *const Guid) -> Guid {
    // SAFETY: a guid of the title's, or null.
    if id.is_null() { [0; 4] } else { unsafe { id.read_unaligned() } }
}

/// Every one of ours answers for itself (no caller asks for another).
unsafe extern "system" fn query(this: This, _: *const Guid, out: *mut This) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, this) }
}
extern "system" fn count(_: This) -> u32 {
    2
}
extern "system" fn ok(_: This) -> Hresult {
    OK
}
extern "system" fn not_implemented(_: This) -> Hresult {
    E_NOTIMPL
}
extern "system" fn ok_pointer(_: This, _: *const c_void) -> Hresult {
    OK
}

macro_rules! table {
    ($($f:expr),* $(,)?) => { Table([$($f as *const c_void),*]) };
}

// The enumerator.
static ENUMERATOR: Object = Object(ENUMERATOR_TABLE.0.as_ptr());
static ENUMERATOR_TABLE: Table<8> = table![query, count, count, enumerate, default_endpoint, get_device, ok_pointer, ok_pointer];

unsafe extern "system" fn enumerate(_: This, _flow: u32, _states: u32, out: *mut *mut c_void) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, object(&COLLECTION)) }
}
unsafe extern "system" fn default_endpoint(_: This, flow: u32, _role: u32, out: *mut *mut c_void) -> Hresult {
    if flow != 0 {
        // A microphone there is none (E_NOTFOUND).
        // SAFETY: the title's out pointer.
        unsafe { put(out, std::ptr::null_mut()) };
        return 0x8007_0490_u32 as i32;
    }
    // SAFETY: the title's out pointer.
    unsafe { put(out, object(&DEVICE)) }
}
unsafe extern "system" fn get_device(_: This, _id: *const u16, out: *mut *mut c_void) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, object(&DEVICE)) }
}

// The devices: one.
static COLLECTION: Object = Object(COLLECTION_TABLE.0.as_ptr());
static COLLECTION_TABLE: Table<5> = table![query, count, count, how_many, item];
unsafe extern "system" fn how_many(_: This, out: *mut u32) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, 1) }
}
unsafe extern "system" fn item(_: This, _: u32, out: *mut *mut c_void) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, object(&DEVICE)) }
}

static DEVICE: Object = Object(DEVICE_TABLE.0.as_ptr());
static DEVICE_TABLE: Table<8> = table![query, count, count, activate, open_properties, device_id, device_state, endpoint_flow];
unsafe extern "system" fn activate(_: This, id: *const Guid, _context: u32, _parameters: *const c_void, out: *mut *mut c_void) -> Hresult {
    let found = match read_guid(id) {
        IID_AUDIO_CLIENT => object(&AUDIO),
        IID_SPATIAL => object(&SPATIAL),
        _ => std::ptr::null_mut(),
    };
    // SAFETY: the title's out pointer.
    unsafe { put(out, found) };
    if found.is_null() { E_NOINTERFACE } else { OK }
}
unsafe extern "system" fn open_properties(_: This, _access: u32, out: *mut *mut c_void) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, object(&PROPERTIES)) }
}
unsafe extern "system" fn device_id(_: This, out: *mut *mut u16) -> Hresult {
    let text: Vec<u16> = "lucias-silent\0".encode_utf16().collect();
    // SAFETY: room for the text, freed by the title with CoTaskMemFree.
    unsafe {
        let at = windows_sys::Win32::System::Com::CoTaskMemAlloc(2 * text.len()).cast::<u16>();
        if at.is_null() {
            return E_POINTER;
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), at, text.len());
        put(out, at)
    }
}
unsafe extern "system" fn device_state(_: This, out: *mut u32) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, 1) }
}
unsafe extern "system" fn endpoint_flow(_: This, out: *mut u32) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, 0) }
}

static PROPERTIES: Object = Object(PROPERTIES_TABLE.0.as_ptr());
static PROPERTIES_TABLE: Table<8> = table![query, count, count, no_values, not_implemented, no_value, not_implemented, ok];
unsafe extern "system" fn no_values(_: This, out: *mut u32) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, 0) }
}
unsafe extern "system" fn no_value(_: This, _key: *const c_void, out: *mut [u64; 3]) -> Hresult {
    // VT_EMPTY: the property is not there.
    // SAFETY: the title's PROPVARIANT, 24 bytes.
    unsafe { put(out, [0; 3]) }
}

// The client.
static AUDIO: Object = Object(AUDIO_TABLE.0.as_ptr());
static AUDIO_TABLE: Table<15> = table![
    query, count, count, initialize, buffer_size, latency, padding, supported, mix_format, periods, start, stop, reset, set_event, service
];
unsafe extern "system" fn initialize(_: This, _mode: u32, _flags: u32, _duration: i64, _period: i64, _format: *const Format, _session: *const Guid) -> Hresult {
    BUFFER.lock().unwrap_or_else(|e| e.into_inner()).resize((FRAMES * FRAME_BYTES / 4) as usize * 8, 0);
    tracing::info!("no audio output on this PC: what the title mixes is dropped (LUCIAS_SILENT_AUDIO=1)");
    OK
}
unsafe extern "system" fn buffer_size(_: This, out: *mut u32) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, FRAMES) }
}
unsafe extern "system" fn latency(_: This, out: *mut i64) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, 100_000) }
}
unsafe extern "system" fn padding(_: This, out: *mut u32) -> Hresult {
    let held = client().padding(Instant::now());
    // SAFETY: the title's out pointer.
    unsafe { put(out, held) }
}
unsafe extern "system" fn supported(_: This, _mode: u32, _format: *const Format, closest: *mut *mut c_void) -> Hresult {
    if !closest.is_null() {
        // SAFETY: the title's out pointer.
        unsafe { put(closest, std::ptr::null_mut()) };
    }
    OK
}
unsafe extern "system" fn mix_format(_: This, out: *mut *mut Format) -> Hresult {
    // SAFETY: room for the format, freed by the title with CoTaskMemFree.
    unsafe {
        let at = windows_sys::Win32::System::Com::CoTaskMemAlloc(size_of::<Format>()).cast::<Format>();
        if at.is_null() {
            return E_POINTER;
        }
        at.write_unaligned(format());
        put(out, at)
    }
}
unsafe extern "system" fn periods(_: This, usual: *mut i64, least: *mut i64) -> Hresult {
    // SAFETY: the title's out pointers, or null.
    unsafe {
        let _ = put(usual, 100_000);
        let _ = put(least, 30_000);
    }
    OK
}
extern "system" fn start(_: This) -> Hresult {
    client().ticked = Some(Instant::now());
    ticks();
    OK
}

/// The thread that sets the outputs' events, once.
fn ticks() {
    static TICKS: std::sync::Once = std::sync::Once::new();
    TICKS.call_once(|| {
        // The event an output sets once a period; it ends with the process.
        let _ = std::thread::Builder::new().name("lucias-silent-audio".into()).spawn(|| {
            loop {
                std::thread::sleep(Duration::from_millis(10));
                for &event in EVENTS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                    // SAFETY: as below.
                    unsafe { windows_sys::Win32::System::Threading::SetEvent(event as _) };
                }
                let event = EVENT.load(Relaxed);
                if event != 0 && client().ticked.is_some() {
                    // SAFETY: the event the title gave; one it has closed
                    // fails here and nothing more.
                    unsafe { windows_sys::Win32::System::Threading::SetEvent(event as _) };
                }
            }
        });
    });
}
extern "system" fn stop(_: This) -> Hresult {
    client().ticked = None;
    OK
}
extern "system" fn reset(_: This) -> Hresult {
    let mut c = client();
    c.played = c.written;
    OK
}
extern "system" fn set_event(_: This, event: usize) -> Hresult {
    EVENT.store(event, Relaxed);
    OK
}
unsafe extern "system" fn service(_: This, id: *const Guid, out: *mut *mut c_void) -> Hresult {
    let found = match read_guid(id) {
        IID_RENDER_CLIENT => object(&RENDER),
        IID_AUDIO_CLOCK => object(&CLOCK),
        _ => std::ptr::null_mut(),
    };
    // SAFETY: the title's out pointer.
    unsafe { put(out, found) };
    if found.is_null() { E_NOINTERFACE } else { OK }
}

static RENDER: Object = Object(RENDER_TABLE.0.as_ptr());
static RENDER_TABLE: Table<5> = table![query, count, count, get_buffer, release_buffer];
unsafe extern "system" fn get_buffer(_: This, frames: u32, out: *mut *mut u32) -> Hresult {
    if frames > FRAMES {
        return E_INVALIDARG;
    }
    let mut buffer = BUFFER.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the title's out pointer; the buffer is never made smaller, and
    // only the title's one mixing thread writes what it gets here.
    unsafe { put(out, buffer.as_mut_ptr()) }
}
extern "system" fn release_buffer(_: This, frames: u32, _flags: u32) -> Hresult {
    client().written += u64::from(frames.min(FRAMES));
    OK
}

static CLOCK: Object = Object(CLOCK_TABLE.0.as_ptr());
static CLOCK_TABLE: Table<6> = table![query, count, count, clock_rate, clock_position, not_implemented];
unsafe extern "system" fn clock_rate(_: This, out: *mut u64) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, u64::from(RATE)) }
}
unsafe extern "system" fn clock_position(_: This, out: *mut u64, counter: *mut u64) -> Hresult {
    let mut c = client();
    let _ = c.padding(Instant::now());
    // SAFETY: the title's out pointers, the second may be null.
    unsafe {
        let _ = put(counter, 0);
        put(out, c.played)
    }
}

// Spatial sound (spatialaudioclient.h): a client, its one format, streams of
// objects (a speaker each), and an object's buffer. All streams and objects
// are one: nothing is heard, so nothing tells them apart.
static SPATIAL: Object = Object(SPATIAL_TABLE.0.as_ptr());
static SPATIAL_TABLE: Table<11> =
    table![query, count, count, position, all_speakers, none_moving, formats, frame_count, ok_pointer, available, activate_stream];
unsafe extern "system" fn position(_: This, _speaker: u32, x: *mut f32, y: *mut f32, z: *mut f32) -> Hresult {
    for at in [x, y, z] {
        // SAFETY: the title's out pointers.
        unsafe { put(at, 0.0) };
    }
    OK
}
unsafe extern "system" fn all_speakers(_: This, out: *mut u32) -> Hresult {
    // Every static object (AudioObjectType's bits 1 to 17).
    // SAFETY: the title's out pointer.
    unsafe { put(out, 0x3_FFFE) }
}
unsafe extern "system" fn none_moving(_: This, out: *mut u32) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, 0) }
}
unsafe extern "system" fn formats(_: This, out: *mut *mut c_void) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, object(&FORMATS)) }
}
unsafe extern "system" fn frame_count(_: This, _format: *const Format, out: *mut u32) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, PERIOD) }
}
extern "system" fn available(_: This, _id: *const Guid, _info: *const c_void) -> Hresult {
    OK
}

/// A stream's parameters as the title gives them, in a PROPVARIANT's blob.
#[repr(C)]
struct StreamParameters {
    format: *const Format,
    speakers: u32,
    least_moving: u32,
    most_moving: u32,
    category: u32,
    event: usize,
    notify: *const c_void,
}
const _: () = assert!(size_of::<StreamParameters>() == 40);

unsafe extern "system" fn activate_stream(_: This, variant: *const c_void, _id: *const Guid, out: *mut *mut c_void) -> Hresult {
    if variant.is_null() {
        return E_POINTER;
    }
    // SAFETY: a PROPVARIANT of the title's with a blob: the number of its
    // bytes at byte 8, their address at byte 16.
    let (bytes, at) = unsafe {
        let v = variant.cast::<u8>();
        (v.add(8).cast::<u32>().read_unaligned(), v.add(16).cast::<*const StreamParameters>().read_unaligned())
    };
    if (bytes as usize) < size_of::<StreamParameters>() || at.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: the blob, which holds the parameters.
    let event = unsafe { at.read_unaligned() }.event;
    if event != 0 {
        EVENTS.lock().unwrap_or_else(|e| e.into_inner()).push(event);
    }
    let mut buffer = BUFFER.lock().unwrap_or_else(|e| e.into_inner());
    if buffer.is_empty() {
        buffer.resize((FRAMES * FRAME_BYTES / 4) as usize * 8, 0);
    }
    tracing::info!("no audio output on this PC: the title's spatial sound is dropped (LUCIAS_SILENT_AUDIO=1)");
    // SAFETY: the title's out pointer.
    unsafe { put(out, object(&STREAM)) }
}

static FORMATS: Object = Object(FORMATS_TABLE.0.as_ptr());
static FORMATS_TABLE: Table<5> = table![query, count, count, how_many, get_format];
unsafe extern "system" fn get_format(_: This, _: u32, out: *mut *const Format) -> Hresult {
    static ONE: std::sync::OnceLock<Format> = std::sync::OnceLock::new();
    // SAFETY: the title's out pointer; the enumerator keeps the format.
    unsafe { put(out, std::ptr::from_ref(ONE.get_or_init(|| format_of(1)))) }
}

static STREAM: Object = Object(STREAM_TABLE.0.as_ptr());
static STREAM_TABLE: Table<11> = table![query, count, count, none_moving, no_service, start_stream, ok, ok, begin, ok, activate_object];
unsafe extern "system" fn no_service(_: This, _id: *const Guid, out: *mut *mut c_void) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, std::ptr::null_mut()) };
    E_NOINTERFACE
}
extern "system" fn start_stream(_: This) -> Hresult {
    ticks();
    OK
}
unsafe extern "system" fn begin(_: This, moving: *mut u32, frames: *mut u32) -> Hresult {
    // SAFETY: the title's out pointers.
    unsafe {
        let _ = put(moving, 0);
        put(frames, PERIOD)
    }
}
unsafe extern "system" fn activate_object(_: This, _speaker: u32, out: *mut *mut c_void) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, object(&SPEAKER)) }
}

static SPEAKER: Object = Object(SPEAKER_TABLE.0.as_ptr());
static SPEAKER_TABLE: Table<9> =
    table![query, count, count, object_buffer, object_done, object_active, object_kind, object_place, object_volume];
unsafe extern "system" fn object_buffer(_: This, out: *mut *mut u32, bytes: *mut u32) -> Hresult {
    let mut buffer = BUFFER.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the title's out pointers; the buffer is never made smaller,
    // and what its mixing threads leave there is never read.
    unsafe {
        let _ = put(bytes, PERIOD * 4);
        put(out, buffer.as_mut_ptr())
    }
}
extern "system" fn object_done(_: This, _: u32) -> Hresult {
    OK
}
unsafe extern "system" fn object_active(_: This, out: *mut i32) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, 1) }
}
unsafe extern "system" fn object_kind(_: This, out: *mut u32) -> Hresult {
    // SAFETY: the title's out pointer.
    unsafe { put(out, 2) }
}
extern "system" fn object_place(_: This, _: f32, _: f32, _: f32) -> Hresult {
    OK
}
extern "system" fn object_volume(_: This, _: f32) -> Hresult {
    OK
}

static REAL: AtomicUsize = AtomicUsize::new(0);

fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LUCIAS_SILENT_AUDIO").is_some_and(|v| v == "1"))
}

/// What the title's import of `name`, which the host has at `address`, is
/// bound to.
pub(crate) fn import(name: &str, address: usize) -> usize {
    if name != "CoCreateInstance" || !on() {
        return address;
    }
    tracing::info!("the title's CoCreateInstance goes through ours (LUCIAS_SILENT_AUDIO=1)");
    REAL.store(address, Relaxed);
    co_create_instance as *const () as usize
}

unsafe extern "system" fn co_create_instance(class: *const Guid, outer: *mut c_void, context: u32, id: *const Guid, out: *mut This) -> Hresult {
    type Create = unsafe extern "system" fn(*const Guid, *mut c_void, u32, *const Guid, *mut This) -> Hresult;
    // SAFETY: the function's own address, stored before this can be called.
    let real: Create = unsafe { std::mem::transmute(REAL.load(Relaxed)) };
    // SAFETY: the title's own arguments.
    let made = unsafe { real(class, outer, context, id, out) };
    if read_guid(class) != CLSID_ENUMERATOR || out.is_null() {
        return made;
    }
    if made == OK {
        type Default = unsafe extern "system" fn(This, u32, u32, *mut This) -> Hresult;
        type Release = unsafe extern "system" fn(This) -> u32;
        // SAFETY: a live enumerator: method 4 is GetDefaultAudioEndpoint,
        // method 2 Release; the device it gives is let go again.
        unsafe {
            let this = out.read_unaligned();
            let method = |this: This, i: usize| *(*this).cast::<usize>().add(i);
            let mut device: This = std::ptr::null_mut();
            let found = std::mem::transmute::<usize, Default>(method(this, 4))(this, 0, 0, &mut device);
            if found == OK && !device.is_null() {
                std::mem::transmute::<usize, Release>(method(device, 2))(device);
                return made;
            }
            std::mem::transmute::<usize, Release>(method(this, 2))(this);
        }
    }
    // SAFETY: the title's out pointer, not null.
    unsafe { put(out, object(&ENUMERATOR).cast()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_plays_what_it_was_given_and_no_more() {
        let began = Instant::now();
        let mut c = Client { written: 480, played: 0, ticked: Some(began) };
        assert_eq!(c.padding(began + Duration::from_millis(5)), 240);
        assert_eq!(c.padding(began + Duration::from_millis(105)), 0);
        c.ticked = None;
        c.written += 10;
        assert_eq!(c.padding(began + Duration::from_millis(500)), 10);
    }

    #[test]
    fn the_format_is_two_floats_at_48_khz() {
        let f = format();
        assert_eq!((f.channels, f.rate, f.block, f.extra, f.subtype[0]), (2, 48_000, 8, 22, 3));
    }
}
