//! Session-local cat house transport. Each process owns one fixed-size packet slot.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

use crate::house_protocol::{Report, Request, REPORT_WORDS, REQUEST_WORDS};
use crate::win32::{wide, CloseHandle, GetTickCount64, HANDLE};

const PAGE_READWRITE: u32 = 0x04;
const FILE_MAP_WRITE: u32 = 0x0002;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileMappingW(file: HANDLE, attrs: *const c_void, protect: u32, high: u32, low: u32, name: *const u16) -> HANDLE;
    fn MapViewOfFile(mapping: HANDLE, access: u32, high: u32, low: u32, bytes: usize) -> *mut c_void;
    fn UnmapViewOfFile(addr: *const c_void) -> i32;
}

#[repr(C)]
struct Slot<const N: usize> {
    seq: AtomicU32,
    words: [AtomicU32; N],
}

impl<const N: usize> Slot<N> {
    fn write(&self, words: [u32; N]) {
        // Start from an odd value even if the previous writer died during a write.
        let writing = self.seq.load(SeqCst).wrapping_add(1) | 1;
        self.seq.store(writing, SeqCst);
        for (dst, src) in self.words.iter().zip(words) {
            dst.store(src, SeqCst);
        }
        self.seq.store(writing.wrapping_add(1), SeqCst);
    }

    fn read(&self) -> Option<[u32; N]> {
        let start = self.seq.load(SeqCst);
        if start & 1 != 0 {
            return None;
        }
        let words = std::array::from_fn(|i| self.words[i].load(SeqCst));
        (self.seq.load(SeqCst) == start).then_some(words)
    }
}

#[repr(C)]
struct Shared {
    request: Slot<REQUEST_WORDS>,
    report: Slot<REPORT_WORDS>,
}

pub struct Link {
    mapping: HANDLE,
    view: *mut Shared,
}

impl Link {
    pub fn open() -> Option<Self> {
        let name = wide("Local\\WindmillCatHouse_v1");
        let bytes = std::mem::size_of::<Shared>();
        // INVALID_HANDLE_VALUE creates a zero-initialized, page-file-backed mapping.
        let mapping = unsafe { CreateFileMappingW(-1, std::ptr::null(), PAGE_READWRITE, 0, bytes as u32, name.as_ptr()) };
        if mapping == 0 {
            return None;
        }
        let view: *mut Shared = unsafe { MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, bytes) }.cast();
        if view.is_null() {
            unsafe { CloseHandle(mapping) };
            return None;
        }
        Some(Self { mapping, view })
    }

    fn shared(&self) -> &Shared {
        // The aligned view lives until Drop. Its zero-initialized words only ever change
        // through atomics, including while the other process is writing.
        unsafe { &*self.view }
    }

    pub fn request(&self) -> Option<Request> {
        self.shared().request.read().and_then(Request::decode)
    }

    pub fn report(&self) -> Option<Report> {
        self.shared().report.read().and_then(Report::decode)
    }

    pub fn write_request(&self, request: &Request) {
        self.shared().request.write(request.encode());
    }

    pub fn write_report(&self, report: &Report) {
        self.shared().report.write(report.encode());
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.view.cast());
            CloseHandle(self.mapping);
        }
    }
}

pub fn tick() -> u32 {
    unsafe { GetTickCount64() as u32 }
}
