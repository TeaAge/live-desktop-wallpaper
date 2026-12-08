//! HEIC pictures through libheif, loaded when one is shown (Ubuntu: `libheif1`; the HEVC decoder
//! that phone pictures need is the package `libheif-plugin-libde265`).

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use crate::animation::MAX_BYTES;
use crate::i18n::tr;

extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

type Ptr = *mut c_void;

/// `struct heif_error`, returned by value. `code` 0 is success.
#[repr(C)]
struct HeifError {
    code: c_int,
    subcode: c_int,
    message: *const c_char,
}

const COLORSPACE_RGB: c_int = 1;
const CHROMA_INTERLEAVED_RGBA: c_int = 11;
const CHANNEL_INTERLEAVED: c_int = 10;
const COMPRESSION_HEVC: c_int = 1;

macro_rules! functions {
    ($($field:ident = $symbol:literal: fn($($a:ty),*) $(-> $r:ty)?;)*) => {
        struct Lib {
            $($field: unsafe extern "C" fn($($a),*) $(-> $r)?,)*
        }

        fn open() -> Option<Lib> {
            // SAFETY: RTLD_NOW; the library stays loaded for the life of the program.
            let lib = unsafe { dlopen(c"libheif.so.1".as_ptr(), 2) };
            if lib.is_null() {
                return None;
            }
            Some(Lib {
                $($field: {
                    // SAFETY: the name is NUL-terminated.
                    let p = unsafe { dlsym(lib, concat!($symbol, "\0").as_ptr().cast()) };
                    if p.is_null() {
                        return None;
                    }
                    // SAFETY: the signature is the one of heif.h.
                    unsafe { std::mem::transmute::<Ptr, unsafe extern "C" fn($($a),*) $(-> $r)?>(p) }
                },)*
            })
        }
    };
}

functions!(
    context_alloc = "heif_context_alloc": fn() -> Ptr;
    context_free = "heif_context_free": fn(Ptr);
    read_file = "heif_context_read_from_file": fn(Ptr, *const c_char, *const c_void) -> HeifError;
    primary = "heif_context_get_primary_image_handle": fn(Ptr, *mut Ptr) -> HeifError;
    handle_release = "heif_image_handle_release": fn(Ptr);
    has_alpha = "heif_image_handle_has_alpha_channel": fn(Ptr) -> c_int;
    premultiplied = "heif_image_handle_is_premultiplied_alpha": fn(Ptr) -> c_int;
    decode_image = "heif_decode_image": fn(Ptr, *mut Ptr, c_int, c_int, *const c_void) -> HeifError;
    image_release = "heif_image_release": fn(Ptr);
    width = "heif_image_get_width": fn(Ptr, c_int) -> c_int;
    height = "heif_image_get_height": fn(Ptr, c_int) -> c_int;
    plane = "heif_image_get_plane_readonly": fn(Ptr, c_int, *mut c_int) -> *const u8;
    have_decoder = "heif_have_decoder_for_format": fn(c_int) -> c_int;
);

fn lib() -> Result<&'static Lib, String> {
    static LIB: OnceLock<Option<Lib>> = OnceLock::new();
    LIB.get_or_init(open).as_ref().ok_or_else(|| {
        tr("HEIC braucht die Pakete libheif1 und libheif-plugin-libde265", "HEIC needs the packages libheif1 and libheif-plugin-libde265").to_string()
    })
}

/// Whether libheif is there at all; says what to install if not.
pub fn available() -> Result<(), String> {
    lib().map(|_| ())
}

/// Frees a libheif object when the function is left.
struct Owned(Ptr, unsafe extern "C" fn(Ptr));

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from libheif and is released once, with its function.
            unsafe { (self.1)(self.0) };
        }
    }
}

/// The primary picture of the file: size and premultiplied RGBA. Rotation and mirroring stored
/// in the file are applied.
pub fn decode(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let h = lib()?;
    let failed = |what: &str| format!("{}: {what}", tr("Bild nicht lesbar", "Cannot read the picture"));
    let check = |e: HeifError| {
        if e.code == 0 {
            return Ok(());
        }
        // SAFETY: libheif's messages are NUL-terminated and live as long as the context.
        let text = if e.message.is_null() { String::new() } else { unsafe { CStr::from_ptr(e.message) }.to_string_lossy().into_owned() };
        Err(failed(&text))
    };
    let name = CString::new(path.as_os_str().as_bytes()).map_err(|_| failed("file name"))?;
    // SAFETY (all calls below): the functions of heif.h with the arguments they ask for; every
    // object lives until its `Owned` is dropped, in reverse order of creation.
    unsafe {
        let context = Owned((h.context_alloc)(), h.context_free);
        if context.0.is_null() {
            return Err(failed("libheif"));
        }
        check((h.read_file)(context.0, name.as_ptr(), null()))?;
        let mut handle = null_mut();
        check((h.primary)(context.0, &mut handle))?;
        let handle = Owned(handle, h.handle_release);
        let mut image = null_mut();
        let decoded = (h.decode_image)(handle.0, &mut image, COLORSPACE_RGB, CHROMA_INTERLEAVED_RGBA, null());
        if decoded.code != 0 && (h.have_decoder)(COMPRESSION_HEVC) == 0 {
            return Err(tr("HEIC braucht das Paket libheif-plugin-libde265", "HEIC needs the package libheif-plugin-libde265").to_string());
        }
        check(decoded)?;
        let image = Owned(image, h.image_release);
        let (w, rows) = ((h.width)(image.0, CHANNEL_INTERLEAVED), (h.height)(image.0, CHANNEL_INTERLEAVED));
        let mut stride = 0;
        let data = (h.plane)(image.0, CHANNEL_INTERLEAVED, &mut stride);
        if data.is_null() || w <= 0 || rows <= 0 || (stride as i64) < w as i64 * 4 || w as usize * rows as usize > MAX_BYTES / 4 {
            return Err(failed("size"));
        }
        let line = w as usize * 4;
        let mut pixels = Vec::with_capacity(line * rows as usize);
        for y in 0..rows as usize {
            pixels.extend_from_slice(std::slice::from_raw_parts(data.add(y * stride as usize), line));
        }
        if (h.has_alpha)(handle.0) != 0 && (h.premultiplied)(handle.0) == 0 {
            super::picture::premultiply(&mut pixels);
        }
        Ok((w as u32, rows as u32, pixels))
    }
}
