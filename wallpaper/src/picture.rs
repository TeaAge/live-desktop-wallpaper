//! Image and GIF wallpapers, decoded with the Windows Imaging Component (WIC): PNG, JPEG, BMP,
//! TIFF, GIF and whatever else Windows has codecs for. Animated GIFs are composed frame by
//! frame (offsets, transparency, disposal) like a browser does.

use std::ffi::c_void;
use std::path::Path;

use crate::com::{check, guid, Com};
use crate::win32::*;

const CLSID_WIC_IMAGING_FACTORY: GUID = guid(0xcacaf262, 0x9370, 0x4615, [0xa1, 0x3b, 0x9f, 0x55, 0x39, 0xda, 0x4c, 0x0a]);
const IID_IWIC_IMAGING_FACTORY: GUID = guid(0xec5ec8a9, 0xc395, 0x4314, [0x9c, 0x77, 0x54, 0xd7, 0xa9, 0x35, 0xff, 0x70]);
const GUID_WIC_PIXEL_FORMAT_32BPP_PBGRA: GUID = guid(0x6fddc324, 0x4e03, 0x4bfe, [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, 0x10]);
const GUID_CONTAINER_FORMAT_GIF: GUID = guid(0x1f8a5601, 0x7d4d, 0x4cbd, [0x9c, 0x82, 0x1b, 0xc8, 0xd4, 0xee, 0xb9, 0xa5]);

/// Frames above this many bytes in total are not kept (very long, large GIFs).
const MAX_BYTES: usize = 1 << 30;

/// Decoded picture: premultiplied BGRA, rows top to bottom.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// The pixels; emptied once they are on the GPU (the delays stay).
    pub frames: Vec<Vec<u8>>,
    /// Display time of each frame in milliseconds (one entry per frame).
    pub delays: Vec<u32>,
}

impl Picture {
    pub fn animated(&self) -> bool {
        self.delays.len() > 1
    }

    pub fn frame_count(&self) -> usize {
        self.delays.len()
    }
}

/// # Safety
/// COM must be initialized on this thread.
pub unsafe fn load(path: &Path) -> Result<Picture, String> {
    let mut factory = Com::null();
    check(
        CoCreateInstance(&CLSID_WIC_IMAGING_FACTORY, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_IWIC_IMAGING_FACTORY, &mut factory.0),
        "WIC",
    )?;
    let mut decoder = Com::null();
    type FromFile = unsafe extern "system" fn(*mut c_void, *const u16, *const GUID, u32, u32, *mut *mut c_void) -> i32;
    check(
        factory.slot::<FromFile>(3)(factory.0, wide(&path.display().to_string()).as_ptr(), std::ptr::null(), 0x8000_0000, 0, &mut decoder.0),
        "Bild öffnen",
    )?;
    let mut container = GUID::default();
    decoder.slot::<unsafe extern "system" fn(*mut c_void, *mut GUID) -> i32>(5)(decoder.0, &mut container);
    let mut count = 0u32;
    check(decoder.slot::<unsafe extern "system" fn(*mut c_void, *mut u32) -> i32>(12)(decoder.0, &mut count), "GetFrameCount")?;
    if count == 0 {
        return Err("Das Bild enthält keine Bilder".into());
    }
    if container != GUID_CONTAINER_FORMAT_GIF || count == 1 {
        let frame = get_frame(&decoder, 0)?;
        let (w, h, pixels) = to_pbgra(&factory, &frame)?;
        return Ok(Picture { width: w, height: h, frames: vec![pixels], delays: vec![0] });
    }

    // Animated GIF: compose every frame onto the logical screen.
    let first = get_frame(&decoder, 0)?;
    let (mut cw, mut ch) = (0u32, 0u32);
    first.slot::<unsafe extern "system" fn(*mut c_void, *mut u32, *mut u32) -> i32>(3)(first.0, &mut cw, &mut ch);
    if let Some(meta) = metadata(&decoder, 8) {
        cw = meta_number(&meta, "/logscrdesc/Width").unwrap_or(cw);
        ch = meta_number(&meta, "/logscrdesc/Height").unwrap_or(ch);
    }
    drop(first);
    let (cw, ch) = (cw.max(1), ch.max(1));
    if (cw as usize * ch as usize * 4).saturating_mul(count as usize) > MAX_BYTES {
        return Err(format!("GIF zu groß ({cw}×{ch}, {count} Bilder)"));
    }
    let mut canvas = vec![0u8; cw as usize * ch as usize * 4];
    let mut frames = Vec::with_capacity(count as usize);
    let mut delays = Vec::with_capacity(count as usize);
    for i in 0..count {
        let frame = get_frame(&decoder, i)?;
        let meta = metadata(&frame, 8);
        let get = |name: &str| meta.as_ref().and_then(|m| meta_number(m, name));
        let (left, top) = (get("/imgdesc/Left").unwrap_or(0), get("/imgdesc/Top").unwrap_or(0));
        let delay = get("/grctlext/Delay").unwrap_or(10) * 10;
        let disposal = get("/grctlext/Disposal").unwrap_or(0);
        let (fw, fh, pixels) = to_pbgra(&factory, &frame)?;

        let before = (disposal == 3).then(|| canvas.clone());
        for y in 0..fh {
            let cy = top + y;
            if cy >= ch {
                break;
            }
            for x in 0..fw {
                let cx = left + x;
                if cx >= cw {
                    break;
                }
                let s = ((y * fw + x) * 4) as usize;
                let a = pixels[s + 3] as u32;
                if a == 0 {
                    continue;
                }
                let d = ((cy * cw + cx) * 4) as usize;
                for k in 0..4 {
                    canvas[d + k] = (pixels[s + k] as u32 + canvas[d + k] as u32 * (255 - a) / 255) as u8;
                }
            }
        }
        frames.push(canvas.clone());
        // Browsers show frames of 0 or 10 ms for 100 ms.
        delays.push(if delay <= 10 { 100 } else { delay });
        match disposal {
            2 => {
                for y in top..(top + fh).min(ch) {
                    let row = ((y * cw + left.min(cw)) * 4) as usize;
                    let end = ((y * cw + (left + fw).min(cw)) * 4) as usize;
                    canvas[row..end].fill(0);
                }
            }
            3 => {
                if let Some(b) = before {
                    canvas = b;
                }
            }
            _ => {}
        }
    }
    Ok(Picture { width: cw, height: ch, frames, delays })
}

unsafe fn get_frame(decoder: &Com, index: u32) -> Result<Com, String> {
    let mut frame = Com::null();
    check(decoder.slot::<unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32>(13)(decoder.0, index, &mut frame.0), "GetFrame")?;
    Ok(frame)
}

/// Convert a frame to premultiplied BGRA.
unsafe fn to_pbgra(factory: &Com, frame: &Com) -> Result<(u32, u32, Vec<u8>), String> {
    let mut conv = Com::null();
    check(factory.slot::<unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32>(10)(factory.0, &mut conv.0), "Konverter")?;
    type Init = unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, u32, *mut c_void, f64, u32) -> i32;
    check(conv.slot::<Init>(8)(conv.0, frame.0, &GUID_WIC_PIXEL_FORMAT_32BPP_PBGRA, 0, std::ptr::null_mut(), 0.0, 0), "Umwandeln")?;
    let (mut w, mut h) = (0u32, 0u32);
    check(conv.slot::<unsafe extern "system" fn(*mut c_void, *mut u32, *mut u32) -> i32>(3)(conv.0, &mut w, &mut h), "GetSize")?;
    let len = w as usize * h as usize * 4;
    let mut pixels = vec![0u8; len];
    type Copy = unsafe extern "system" fn(*mut c_void, *const c_void, u32, u32, *mut u8) -> i32;
    check(conv.slot::<Copy>(7)(conv.0, std::ptr::null(), w * 4, len as u32, pixels.as_mut_ptr()), "CopyPixels")?;
    Ok((w, h, pixels))
}

/// The metadata query reader of a decoder or frame (`slot` = GetMetadataQueryReader).
unsafe fn metadata(obj: &Com, slot: usize) -> Option<Com> {
    let mut reader = Com::null();
    (obj.slot::<unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32>(slot)(obj.0, &mut reader.0) >= 0 && !reader.is_null())
        .then_some(reader)
}

/// An unsigned number from the metadata (VT_UI1, VT_UI2 or VT_UI4).
unsafe fn meta_number(reader: &Com, name: &str) -> Option<u32> {
    let mut pv = [0u64; 3]; // PROPVARIANT: vt at 0, value at 8
    type Get = unsafe extern "system" fn(*mut c_void, *const u16, *mut [u64; 3]) -> i32;
    if reader.slot::<Get>(5)(reader.0, wide(name).as_ptr(), &mut pv) < 0 {
        return None;
    }
    let vt = (pv[0] & 0xFFFF) as u16;
    match vt {
        17 => Some((pv[1] & 0xFF) as u32),         // VT_UI1
        18 => Some((pv[1] & 0xFFFF) as u32),       // VT_UI2
        19 => Some((pv[1] & 0xFFFF_FFFF) as u32),  // VT_UI4
        _ => None,
    }
}
