//! The few functions of GStreamer 1.x the player needs, loaded with `dlopen` when the first video
//! is opened: the program builds without `-dev` packages and starts without GStreamer. All
//! signatures are those of the C headers; GStreamer's objects may be used from any thread.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use crate::i18n::tr;

extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

pub type Ptr = *mut c_void;

pub const STATE_NULL: c_int = 1;
pub const STATE_PAUSED: c_int = 3;
pub const STATE_PLAYING: c_int = 4;
pub const STATE_CHANGE_FAILURE: c_int = 0;

pub const MESSAGE_EOS: u32 = 1 << 0;
pub const MESSAGE_ERROR: u32 = 1 << 1;
pub const MESSAGE_CLOCK_LOST: u32 = 1 << 10;
pub const MESSAGE_APPLICATION: u32 = 1 << 14;
pub const MESSAGE_ELEMENT: u32 = 1 << 15;
pub const MESSAGE_SEGMENT_DONE: u32 = 1 << 17;
pub const MESSAGE_LATENCY: u32 = 1 << 19;
pub const MESSAGE_ASYNC_DONE: u32 = 1 << 21;

pub const CLOCK_TIME_NONE: u64 = u64::MAX;

const FORMAT_TIME: c_int = 3;
pub const SEEK_FLUSH: c_int = 1;
pub const SEEK_SEGMENT: c_int = 8;
const SEEK_TYPE_NONE: c_int = 0;
const SEEK_TYPE_SET: c_int = 1;

#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *const c_char,
}

/// The start of a `GstMessage`: its `GstMiniObject` (64 bytes on 64-bit), then the type.
#[repr(C)]
struct Message {
    mini_object: [u64; 8],
    kind: u32,
}

/// `GstMapInfo`.
#[repr(C)]
pub struct MapInfo {
    memory: Ptr,
    flags: c_int,
    data: *const u8,
    size: usize,
    maxsize: usize,
    user_data: [Ptr; 4],
    reserved: [Ptr; 4],
}

/// The start of a `GstVideoMeta`.
#[repr(C)]
pub struct VideoMeta {
    meta_flags: c_int,
    meta_info: Ptr,
    buffer: Ptr,
    flags: c_int,
    format: c_int,
    id: c_int,
    width: u32,
    height: u32,
    pub n_planes: u32,
    pub offset: [usize; 4],
    pub stride: [c_int; 4],
}

/// `GstAppSinkCallbacks` (`propose_allocation` since GStreamer 1.24, reserved before).
#[repr(C)]
pub struct AppSinkCallbacks {
    pub eos: Option<unsafe extern "C" fn(Ptr, Ptr)>,
    pub new_preroll: Option<unsafe extern "C" fn(Ptr, Ptr) -> c_int>,
    pub new_sample: Option<unsafe extern "C" fn(Ptr, Ptr) -> c_int>,
    pub new_event: Option<unsafe extern "C" fn(Ptr, Ptr) -> c_int>,
    pub propose_allocation: Option<unsafe extern "C" fn(Ptr, Ptr, Ptr) -> c_int>,
    pub reserved: [usize; 2],
}

macro_rules! functions {
    ($($file:literal { $($f:ident($($a:ty),*) $(-> $r:ty)?;)* })*) => {
        pub struct Api {
            $($(pub $f: unsafe extern "C" fn($($a),*) $(-> $r)?,)*)*
            /// `g_object_set` is variadic: name, value, ..., NULL.
            pub g_object_set: unsafe extern "C" fn(Ptr, *const c_char, ...),
            /// Minor version of GStreamer 1.x.
            pub minor: u32,
        }

        fn load() -> Result<Api, String> {
            let symbol = |file: &str, lib: Ptr, name: &str| {
                // SAFETY: `name` is NUL-terminated.
                let p = unsafe { dlsym(lib, name.as_ptr().cast()) };
                if p.is_null() { Err(format!("{file} lacks {}", name.trim_end_matches('\0'))) } else { Ok(p) }
            };
            let open = |file: &str| {
                // SAFETY: RTLD_NOW; the library stays loaded for the life of the program.
                let lib = unsafe { dlopen(file.as_ptr().cast(), 2) };
                if lib.is_null() { Err(format!("{} is not installed", file.trim_end_matches('\0'))) } else { Ok(lib) }
            };
            $($(let $f = {
                let p = symbol($file, open(concat!($file, "\0"))?, concat!(stringify!($f), "\0"))?;
                // SAFETY: the signature is the one of the C header.
                unsafe { std::mem::transmute::<Ptr, unsafe extern "C" fn($($a),*) $(-> $r)?>(p) }
            };)*)*
            let p = symbol("libgobject-2.0.so.0", open("libgobject-2.0.so.0\0")?, "g_object_set\0")?;
            // SAFETY: as in <glib-object.h>.
            let g_object_set = unsafe { std::mem::transmute::<Ptr, unsafe extern "C" fn(Ptr, *const c_char, ...)>(p) };
            Ok(Api { $($($f,)*)* g_object_set, minor: 0 })
        }
    };
}

functions! {
    "libglib-2.0.so.0" {
        g_free(Ptr);
        g_error_free(Ptr);
    }
    "libgobject-2.0.so.0" {
        g_signal_connect_data(Ptr, *const c_char, Ptr, Ptr, Ptr, c_int) -> u64;
    }
    "libgstreamer-1.0.so.0" {
        gst_init_check(Ptr, Ptr, *mut Ptr) -> c_int;
        gst_version(*mut u32, *mut u32, *mut u32, *mut u32);
        gst_element_factory_make(*const c_char, *const c_char) -> Ptr;
        gst_element_factory_get_metadata(Ptr, *const c_char) -> *const c_char;
        gst_object_get_name(Ptr) -> *mut c_char;
        gst_element_get_factory(Ptr) -> Ptr;
        gst_bin_new(*const c_char) -> Ptr;
        gst_bin_add(Ptr, Ptr) -> c_int;
        gst_bin_recalculate_latency(Ptr) -> c_int;
        gst_element_link(Ptr, Ptr) -> c_int;
        gst_element_get_static_pad(Ptr, *const c_char) -> Ptr;
        gst_ghost_pad_new(*const c_char, Ptr) -> Ptr;
        gst_element_add_pad(Ptr, Ptr) -> c_int;
        gst_element_set_state(Ptr, c_int) -> c_int;
        gst_element_seek(Ptr, f64, c_int, c_int, c_int, i64, c_int, i64) -> c_int;
        gst_element_get_bus(Ptr) -> Ptr;
        gst_object_unref(Ptr);
        gst_bus_timed_pop_filtered(Ptr, u64, u32) -> Ptr;
        gst_bus_post(Ptr, Ptr) -> c_int;
        gst_message_new_application(Ptr, Ptr) -> Ptr;
        gst_message_parse_error(Ptr, *mut Ptr, *mut Ptr);
        gst_message_get_structure(Ptr) -> Ptr;
        gst_mini_object_unref(Ptr);
        gst_structure_new_empty(*const c_char) -> Ptr;
        gst_structure_get_name(Ptr) -> *const c_char;
        gst_structure_to_string(Ptr) -> *mut c_char;
        gst_structure_get_int(Ptr, *const c_char, *mut c_int) -> c_int;
        gst_structure_get_string(Ptr, *const c_char) -> *const c_char;
        gst_structure_get_fraction(Ptr, *const c_char, *mut c_int, *mut c_int) -> c_int;
        gst_caps_get_structure(Ptr, u32) -> Ptr;
        gst_sample_get_buffer(Ptr) -> Ptr;
        gst_sample_get_caps(Ptr) -> Ptr;
        gst_buffer_map(Ptr, *mut MapInfo, c_int) -> c_int;
        gst_buffer_unmap(Ptr, *mut MapInfo);
        gst_buffer_find_memory(Ptr, usize, usize, *mut u32, *mut u32, *mut usize) -> c_int;
        gst_buffer_peek_memory(Ptr, u32) -> Ptr;
        gst_memory_get_sizes(Ptr, *mut usize, *mut usize) -> usize;
        gst_query_add_allocation_meta(Ptr, usize, Ptr);
        gst_util_set_object_arg(Ptr, *const c_char, *const c_char);
        gst_filename_to_uri(*const c_char, *mut Ptr) -> *mut c_char;
    }
    "libgstapp-1.0.so.0" {
        gst_app_sink_set_callbacks(Ptr, *const AppSinkCallbacks, Ptr, unsafe extern "C" fn(Ptr));
        gst_app_sink_pull_sample(Ptr) -> Ptr;
        gst_app_sink_pull_preroll(Ptr) -> Ptr;
    }
    "libgstvideo-1.0.so.0" {
        gst_buffer_get_video_meta(Ptr) -> *const VideoMeta;
        gst_video_meta_api_get_type() -> usize;
    }
    "libgstallocators-1.0.so.0" {
        gst_is_dmabuf_memory(Ptr) -> c_int;
        gst_dmabuf_memory_get_fd(Ptr) -> c_int;
    }
}

/// GStreamer, loaded and started once.
pub fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        let mut api = load()?;
        let mut error = null_mut();
        // SAFETY: no command line arguments; the error is freed below.
        if unsafe { (api.gst_init_check)(null_mut(), null_mut(), &mut error) } == 0 {
            return Err(format!("GStreamer: {}", api.take_error(error)));
        }
        let (mut major, mut micro, mut nano) = (0, 0, 0);
        // SAFETY: four valid pointers.
        unsafe { (api.gst_version)(&mut major, &mut api.minor, &mut micro, &mut nano) };
        Ok(api)
    })
    .as_ref()
    .map_err(|e| {
        format!(
            "{} ({e}): sudo apt install gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav",
            tr("GStreamer fehlt", "GStreamer is missing")
        )
    })
}

/// A C string as an owned one ("" for NULL).
///
/// # Safety
/// `p` is NULL or points to a NUL-terminated string.
pub unsafe fn text(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

impl Api {
    /// The message of a `GError`, which is freed.
    pub fn take_error(&self, error: Ptr) -> String {
        if error.is_null() {
            return String::new();
        }
        // SAFETY: a GError of the call that set it, owned by us.
        unsafe {
            let message = text((*error.cast::<GError>()).message);
            (self.g_error_free)(error);
            message
        }
    }

    /// A string GStreamer allocated for us, which is freed.
    pub fn take_text(&self, p: *mut c_char) -> String {
        // SAFETY: NULL or an allocated string that is ours now.
        unsafe {
            let s = text(p);
            if !p.is_null() {
                (self.g_free)(p.cast());
            }
            s
        }
    }

    /// A new element, or None when its plugin is not installed.
    pub fn element(&self, factory: &CStr) -> Option<Ptr> {
        // SAFETY: a valid name; no instance name.
        let e = unsafe { (self.gst_element_factory_make)(factory.as_ptr(), null()) };
        (!e.is_null()).then_some(e)
    }

    /// Set a property from its textual form (numbers, booleans, flags, caps, strings).
    pub fn set(&self, object: Ptr, name: &CStr, value: &CStr) {
        // SAFETY: `object` is a live GObject; both strings are NUL-terminated.
        unsafe { (self.gst_util_set_object_arg)(object, name.as_ptr(), value.as_ptr()) };
    }

    /// Set a property that holds an element.
    pub fn set_element(&self, object: Ptr, name: &CStr, element: Ptr) {
        // SAFETY: a live GObject and element; the list ends with NULL.
        unsafe { (self.g_object_set)(object, name.as_ptr(), element, null::<c_char>()) };
    }

    /// The type of a message popped from a bus.
    pub fn message_kind(&self, message: Ptr) -> u32 {
        // SAFETY: a live GstMessage.
        unsafe { (*message.cast::<Message>()).kind }
    }

    /// Seek from `start` (nanoseconds) to the end.
    pub fn seek(&self, element: Ptr, flags: c_int, start: i64) -> bool {
        // SAFETY: a live element.
        unsafe { (self.gst_element_seek)(element, 1.0, FORMAT_TIME, flags, SEEK_TYPE_SET, start, SEEK_TYPE_NONE, -1) != 0 }
    }
}

/// A decoded picture with its description, released when dropped.
pub struct Sample {
    api: &'static Api,
    raw: Ptr,
}

// SAFETY: samples are reference counted and thread safe in GStreamer.
unsafe impl Send for Sample {}

impl Sample {
    /// Take ownership of `raw` (None for NULL).
    pub fn new(api: &'static Api, raw: Ptr) -> Option<Sample> {
        (!raw.is_null()).then_some(Sample { api, raw })
    }

    pub fn api(&self) -> &'static Api {
        self.api
    }

    pub fn buffer(&self) -> Ptr {
        // SAFETY: a live sample; the buffer lives as long as the sample.
        unsafe { (self.api.gst_sample_get_buffer)(self.raw) }
    }

    /// The first structure of the caps (NULL without caps).
    pub fn structure(&self) -> Ptr {
        // SAFETY: a live sample; the structure lives as long as the caps.
        unsafe {
            let caps = (self.api.gst_sample_get_caps)(self.raw);
            if caps.is_null() {
                null_mut()
            } else {
                (self.api.gst_caps_get_structure)(caps, 0)
            }
        }
    }

    pub fn video_meta(&self) -> Option<&VideoMeta> {
        // SAFETY: the meta belongs to the buffer, which lives as long as `self`.
        unsafe { (self.api.gst_buffer_get_video_meta)(self.buffer()).as_ref() }
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        // SAFETY: our reference.
        unsafe { (self.api.gst_mini_object_unref)(self.raw) };
    }
}

/// The bytes of a sample's buffer while mapped.
pub struct Mapped<'a> {
    sample: &'a Sample,
    info: MapInfo,
}

impl<'a> Mapped<'a> {
    pub fn read(sample: &'a Sample) -> Option<Mapped<'a>> {
        // SAFETY: all zeros is a valid `MapInfo` to fill.
        let mut info: MapInfo = unsafe { std::mem::zeroed() };
        // SAFETY: a live buffer; GST_MAP_READ.
        (unsafe { (sample.api.gst_buffer_map)(sample.buffer(), &mut info, 1) } != 0).then_some(Mapped { sample, info })
    }

    pub fn data(&self) -> &[u8] {
        if self.info.data.is_null() {
            return &[];
        }
        // SAFETY: GStreamer maps `size` readable bytes until the unmap.
        unsafe { std::slice::from_raw_parts(self.info.data, self.info.size) }
    }
}

impl Drop for Mapped<'_> {
    fn drop(&mut self) {
        // SAFETY: mapped by `read`.
        unsafe { (self.sample.api.gst_buffer_unmap)(self.sample.buffer(), &mut self.info) };
    }
}
