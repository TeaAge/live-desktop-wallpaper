//! Minimal COM plumbing: an owning interface pointer and vtable calls by slot index.
//! The slot numbers used in the callers follow the declaration order in the Windows SDK
//! headers (IUnknown takes slots 0–2).

use std::ffi::c_void;

use crate::win32::*;

pub const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> GUID {
    GUID { data1: d1, data2: d2, data3: d3, data4: d4 }
}

pub const IID_IUNKNOWN: GUID = guid(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

/// Call vtable slot `$slot` of the interface `$obj` (a [`Com`]):
/// `vcall!(obj, 8, fn(u32, u32) -> i32, a, b)`. The interface pointer is passed first.
#[macro_export]
macro_rules! vcall {
    ($obj:expr, $slot:expr, fn($($t:ty),*) -> $r:ty $(, $arg:expr)*) => {{
        let o: &$crate::com::Com = &$obj;
        o.slot::<unsafe extern "system" fn(*mut ::std::ffi::c_void $(, $t)*) -> $r>($slot)(o.0 $(, $arg)*)
    }};
    ($obj:expr, $slot:expr, fn($($t:ty),*) $(, $arg:expr)*) => {{
        let o: &$crate::com::Com = &$obj;
        o.slot::<unsafe extern "system" fn(*mut ::std::ffi::c_void $(, $t)*)>($slot)(o.0 $(, $arg)*)
    }};
}

/// An owned COM interface pointer; released on drop.
pub struct Com(pub *mut c_void);

impl Com {
    pub fn null() -> Self {
        Com(std::ptr::null_mut())
    }

    pub fn is_null(&self) -> bool {
        self.0.is_null()
    }

    /// The function in vtable slot `index`, typed as `F` (an `extern "system" fn` pointer).
    ///
    /// # Safety
    /// The pointer must be a live interface whose slot `index` has exactly the signature `F`.
    pub unsafe fn slot<F: Copy>(&self, index: usize) -> F {
        debug_assert_eq!(std::mem::size_of::<F>(), std::mem::size_of::<usize>());
        let vtable = *(self.0 as *const *const usize);
        std::mem::transmute_copy::<usize, F>(&*vtable.add(index))
    }

    /// Another owning pointer to the same object (AddRef).
    ///
    /// # Safety
    /// The pointer must be a live interface (or null).
    pub unsafe fn clone_ref(&self) -> Com {
        if !self.0.is_null() {
            self.slot::<unsafe extern "system" fn(*mut c_void) -> u32>(1)(self.0);
        }
        Com(self.0)
    }

    /// # Safety
    /// The pointer must be a live interface.
    pub unsafe fn query(&self, iid: &GUID) -> Result<Com, String> {
        type Query = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32;
        let mut out = std::ptr::null_mut();
        check(self.slot::<Query>(0)(self.0, iid, &mut out), "QueryInterface")?;
        Ok(Com(out))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            type Release = unsafe extern "system" fn(*mut c_void) -> u32;
            unsafe { self.slot::<Release>(2)(self.0) };
        }
    }
}

/// Turn a failed HRESULT into an error message naming the call.
pub fn check(hr: i32, what: &str) -> Result<(), String> {
    if hr < 0 {
        Err(format!("{what} fehlgeschlagen (0x{:08X})", hr as u32))
    } else {
        Ok(())
    }
}

/// Load `dll` and look up `name` (NUL-terminated), typed as `F`.
///
/// # Safety
/// `F` must be the function's real signature.
pub unsafe fn dll_fn<F: Copy>(dll: &str, name: &[u8]) -> Result<F, String> {
    let lib = LoadLibraryW(wide(dll).as_ptr());
    if lib == 0 {
        return Err(format!("{dll} fehlt"));
    }
    let f = GetProcAddress(lib, name.as_ptr());
    if f.is_null() {
        return Err(format!("{} fehlt in {dll}", String::from_utf8_lossy(&name[..name.len() - 1])));
    }
    Ok(std::mem::transmute_copy::<*const c_void, F>(&f))
}
