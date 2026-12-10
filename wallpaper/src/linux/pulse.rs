//! Sound output through `libpulse-simple` (PipeWire serves it too), loaded with `dlopen`, so
//! the program starts without it. The windmill's notes and the cat's voice both play here.

use std::ffi::{c_char, c_int, c_void};

use crate::mixing::RATE;

/// How much the server buffers: 40 ms of stereo floats, as the Windows output.
const BUFFER_BYTES: u32 = RATE / 25 * 8;

type Ptr = *mut c_void;

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct BufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

type New = unsafe extern "C" fn(*const c_char, *const c_char, c_int, *const c_char, *const c_char, *const SampleSpec, *const c_void, *const BufferAttr, *mut c_int) -> Ptr;
type Write = unsafe extern "C" fn(Ptr, *const c_void, usize, *mut c_int) -> c_int;
type Drain = unsafe extern "C" fn(Ptr, *mut c_int) -> c_int;
type Free = unsafe extern "C" fn(Ptr);

extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> Ptr;
    fn dlsym(handle: Ptr, name: *const c_char) -> Ptr;
}

#[derive(Clone, Copy)]
pub struct Api {
    new: New,
    write: Write,
    drain: Drain,
    free: Free,
}

impl Api {
    pub fn load() -> Option<Api> {
        // SAFETY: RTLD_NOW; the names are NUL-terminated, the signatures are those of
        // `pulse/simple.h`, and the library stays loaded for the life of the program.
        unsafe {
            let lib = dlopen(c"libpulse-simple.so.0".as_ptr(), 2);
            if lib.is_null() {
                return None;
            }
            let get = |name: &std::ffi::CStr| Some(dlsym(lib, name.as_ptr())).filter(|p| !p.is_null());
            Some(Api {
                new: std::mem::transmute::<Ptr, New>(get(c"pa_simple_new")?),
                write: std::mem::transmute::<Ptr, Write>(get(c"pa_simple_write")?),
                drain: std::mem::transmute::<Ptr, Drain>(get(c"pa_simple_drain")?),
                free: std::mem::transmute::<Ptr, Free>(get(c"pa_simple_free")?),
            })
        }
    }
}

/// An open playback stream.
pub struct Stream {
    api: Api,
    handle: Ptr,
}

impl Stream {
    /// A stereo float stream at [`RATE`] that the server lists as `name`.
    pub fn open(api: Api, name: &str) -> Option<Stream> {
        let name = std::ffi::CString::new(name).ok()?;
        // PA_SAMPLE_FLOAT32LE, PA_STREAM_PLAYBACK.
        let spec = SampleSpec { format: 5, rate: RATE, channels: 2 };
        let attr = BufferAttr { maxlength: u32::MAX, tlength: BUFFER_BYTES, prebuf: u32::MAX, minreq: u32::MAX, fragsize: u32::MAX };
        let mut error = 0;
        // SAFETY: the strings and structs live through the call.
        let handle = unsafe { (api.new)(std::ptr::null(), name.as_ptr(), 1, std::ptr::null(), name.as_ptr(), &spec, std::ptr::null(), &attr, &mut error) };
        (!handle.is_null()).then_some(Stream { api, handle })
    }

    /// Blocks until the server takes the samples. False when the connection is gone.
    pub fn write(&self, samples: &[f32]) -> bool {
        let mut error = 0;
        // SAFETY: the buffer has the length given.
        unsafe { (self.api.write)(self.handle, samples.as_ptr().cast(), std::mem::size_of_val(samples), &mut error) >= 0 }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let mut error = 0;
        // SAFETY: the handle is open and used by this thread only.
        unsafe {
            (self.api.drain)(self.handle, &mut error);
            (self.api.free)(self.handle);
        }
    }
}
