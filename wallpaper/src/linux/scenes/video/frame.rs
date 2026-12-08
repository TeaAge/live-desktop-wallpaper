//! One decoded picture on the GPU: a DMABuf imported without copying, or planes uploaded from
//! system memory.

use std::rc::Rc;

use super::gst::{Mapped, Ptr, Sample};
use crate::linux::gl::video::{self, Chroma, DmaBuf, DmaFormat, DmaPlane};
use crate::linux::gl::{Blend, Format, Gpu, Texture};

/// What the caps of a sample say.
#[derive(Clone, PartialEq, Debug)]
struct Info {
    width: u32,
    height: u32,
    /// The GStreamer format name, or `DMA_DRM`.
    format: String,
    drm: String,
    /// Width of a pixel by its height.
    aspect: f32,
    fps: Option<f64>,
}

fn info(sample: &Sample) -> Option<Info> {
    let api = sample.api();
    let s = sample.structure();
    if s.is_null() {
        return None;
    }
    // SAFETY: a live structure of the sample's caps; NUL-terminated field names.
    unsafe {
        let int = |name: &std::ffi::CStr| {
            let mut v = 0;
            ((api.gst_structure_get_int)(s, name.as_ptr(), &mut v) != 0 && v > 0).then_some(v as u32)
        };
        let string = |name: &std::ffi::CStr| super::gst::text((api.gst_structure_get_string)(s, name.as_ptr()));
        let fraction = |name: &std::ffi::CStr| {
            let (mut n, mut d) = (0, 0);
            ((api.gst_structure_get_fraction)(s, name.as_ptr(), &mut n, &mut d) != 0 && n > 0 && d > 0).then(|| f64::from(n) / f64::from(d))
        };
        Some(Info {
            width: int(c"width")?,
            height: int(c"height")?,
            format: string(c"format"),
            drm: string(c"drm-format"),
            aspect: fraction(c"pixel-aspect-ratio").unwrap_or(1.0) as f32,
            fps: fraction(c"framerate"),
        })
    }
}

/// The `drm-format` names of the layouts the GPU can import.
pub fn drm_formats(formats: &[DmaFormat]) -> Vec<String> {
    /// `DRM_FORMAT_MOD_INVALID`.
    const INVALID: u64 = 0x00ff_ffff_ffff_ffff;
    formats
        .iter()
        .filter(|f| f.modifier != INVALID)
        .map(|f| {
            let name = String::from_utf8_lossy(&f.fourcc.to_le_bytes()).into_owned();
            if f.modifier == 0 {
                name
            } else {
                format!("{name}:0x{:016x}", f.modifier)
            }
        })
        .collect()
}

/// `NV12:0x0100000000000002` as code and modifier.
fn parse_drm(text: &str) -> Option<(u32, u64)> {
    let (name, modifier) = match text.split_once(':') {
        Some((n, m)) => (n, u64::from_str_radix(m.trim_start_matches("0x"), 16).ok()?),
        None => (text, 0),
    };
    Some((video::fourcc(name.as_bytes().try_into().ok()?), modifier))
}

/// Rows of the planes of a format in system memory: offset and stride of each, as GStreamer lays
/// them out when a buffer does not say.
fn default_layout(format: &str, w: usize, h: usize) -> [(usize, usize); 3] {
    let four = |n: usize| n.next_multiple_of(4);
    let (w2, h2) = (w.next_multiple_of(2), h.next_multiple_of(2));
    let sample = if format.ends_with("10LE") { 2 } else { 1 };
    match format {
        "NV12" | "P010_10LE" => {
            let y = four(w * sample);
            [(0, y), (y * h2, y), (0, 0)]
        }
        "I420" | "I420_10LE" => {
            let (y, c) = (four(w * sample), four(w2 / 2 * sample));
            [(0, y), (y * h2, c), (y * h2 + c * h2 / 2, c)]
        }
        _ => [(0, w * 4), (0, 0), (0, 0)],
    }
}

enum Kind {
    Nv12,
    I420,
    P010,
    I42010,
    Rgba,
    /// An imported luma and colour plane, with the factor of the samples.
    Planes(f32),
    /// An imported whole frame.
    External,
}

/// The picture a player shows now.
pub struct Picture {
    textures: Vec<Texture>,
    kind: Kind,
    info: Info,
    /// The decoder must not write into an imported buffer while it is shown.
    _keep: Option<Sample>,
}

impl Picture {
    /// Size as it is meant to be seen.
    pub fn size(&self) -> (f32, f32) {
        (self.info.width as f32 * self.info.aspect, self.info.height as f32)
    }

    pub fn video_size(&self) -> (u32, u32) {
        (self.info.width, self.info.height)
    }

    pub fn fps(&self) -> Option<f64> {
        self.info.fps
    }

    pub fn memory(&self) -> &str {
        if self.info.format == "DMA_DRM" {
            &self.info.drm
        } else {
            &self.info.format
        }
    }

    /// Draw the part `src` to the rectangle `dst`.
    pub fn draw(&self, gpu: &Gpu, src: [f32; 4], dst: [f32; 4]) -> bool {
        let t = &self.textures;
        let chroma = match self.kind {
            Kind::Nv12 => Chroma::Nv12(&t[1]),
            Kind::I420 => Chroma::I420(&t[1], &t[2]),
            Kind::P010 => Chroma::P010(&t[1]),
            Kind::I42010 => Chroma::I42010(&t[1], &t[2]),
            Kind::Planes(k) => Chroma::Rg(&t[1], k),
            Kind::Rgba | Kind::External => {
                gpu.quad(&t[0], src, dst, 1.0, Blend::Opaque);
                return true;
            }
        };
        gpu.quad_yuv(&t[0], chroma, src, dst, 1.0)
    }
}

/// Put `sample` on the GPU, into the textures of `old` where they fit.
pub fn show(gpu: &Rc<Gpu>, sample: Sample, old: Option<Picture>) -> Result<Picture, String> {
    let info = info(&sample).ok_or("a picture without a size")?;
    if info.format == "DMA_DRM" {
        import(gpu, sample, info)
    } else {
        upload(gpu, &sample, info, old)
    }
}

/// The planes of a DMABuf sample.
fn dma_planes(sample: &Sample) -> Result<Vec<DmaPlane>, String> {
    let api = sample.api();
    let meta = sample.video_meta().ok_or("a DMABuf without its layout")?;
    let buffer: Ptr = sample.buffer();
    (0..meta.n_planes.min(4) as usize)
        .map(|i| {
            let (mut index, mut length, mut skip) = (0, 0, 0);
            // SAFETY: a live buffer; the memory found belongs to it.
            unsafe {
                if (api.gst_buffer_find_memory)(buffer, meta.offset[i], 1, &mut index, &mut length, &mut skip) == 0 {
                    return Err("a DMABuf plane outside its memory".to_string());
                }
                let memory = (api.gst_buffer_peek_memory)(buffer, index);
                if (api.gst_is_dmabuf_memory)(memory) == 0 {
                    return Err("memory that is no DMABuf".to_string());
                }
                let (mut offset, mut max) = (0, 0);
                (api.gst_memory_get_sizes)(memory, &mut offset, &mut max);
                Ok(DmaPlane { fd: (api.gst_dmabuf_memory_get_fd)(memory), offset: (offset + skip) as u32, stride: meta.stride[i] as u32 })
            }
        })
        .collect()
}

fn import(gpu: &Rc<Gpu>, sample: Sample, info: Info) -> Result<Picture, String> {
    let (code, modifier) = parse_drm(&info.drm).ok_or_else(|| format!("unknown DMABuf format {}", info.drm))?;
    let format = gpu.dmabuf_formats().iter().find(|f| f.fourcc == code && f.modifier == modifier).copied().ok_or_else(|| format!("{} cannot be imported", info.drm))?;
    let planes = dma_planes(&sample)?;
    let buf = |width, height, fourcc, planes| DmaBuf { width, height, fourcc, modifier: Some(modifier), planes };
    let (w, h) = (info.width, info.height);
    // With extra planes (compression) only the whole frame can be described.
    let (textures, kind) = if format.planes && planes.len() == 2 {
        let (luma, chroma, k) = if code == video::P010 { (video::R16, video::GR1616, video::K_P010) } else { (video::R8, video::GR88, 1.0) };
        let y = gpu.import_dmabuf(&buf(w, h, luma, &planes[..1]), false)?;
        let uv = gpu.import_dmabuf(&buf(w.div_ceil(2), h.div_ceil(2), chroma, &planes[1..]), false)?;
        (vec![y, uv], Kind::Planes(k))
    } else {
        (vec![gpu.import_dmabuf(&buf(w, h, code, &planes[..planes.len().min(3)]), true)?], Kind::External)
    };
    Ok(Picture { textures, kind, info, _keep: Some(sample) })
}

fn upload(gpu: &Rc<Gpu>, sample: &Sample, info: Info, old: Option<Picture>) -> Result<Picture, String> {
    let (w, h) = (info.width, info.height);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    use Format::{Luma, LumaAlpha, Rgba};
    let (kind, planes): (Kind, &[(u32, u32, Format)]) = match info.format.as_str() {
        "NV12" => (Kind::Nv12, &[(w, h, Luma), (cw, ch, LumaAlpha)]),
        "I420" => (Kind::I420, &[(w, h, Luma), (cw, ch, Luma), (cw, ch, Luma)]),
        "P010_10LE" => (Kind::P010, &[(w, h, LumaAlpha), (cw, ch, Rgba)]),
        "I420_10LE" => (Kind::I42010, &[(w, h, LumaAlpha), (cw, ch, LumaAlpha), (cw, ch, LumaAlpha)]),
        "RGBA" | "RGBx" => (Kind::Rgba, &[(w, h, Rgba)]),
        other => return Err(format!("unknown picture format {other}")),
    };
    let textures = match old {
        Some(p) if p.info == info => p.textures,
        _ => planes.iter().map(|&(w, h, f)| gpu.texture(w, h, f, None)).collect::<Result<_, _>>()?,
    };
    let layout = match sample.video_meta() {
        Some(m) => std::array::from_fn(|i| (m.offset[i], m.stride[i].max(0) as usize)),
        None => default_layout(&info.format, w as usize, h as usize),
    };
    let mapped = Mapped::read(sample).ok_or("the picture cannot be read")?;
    for (texture, (offset, stride)) in textures.iter().zip(layout) {
        if !mapped.data().get(offset..).is_some_and(|d| texture.update(d, stride)) {
            return Err("a picture with too few bytes".into());
        }
    }
    drop(mapped);
    Ok(Picture { textures, kind, info, _keep: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_dmabuf_layouts_as_gstreamer_does() {
        let formats = [DmaFormat { fourcc: video::NV12, modifier: 0, planes: true }, DmaFormat { fourcc: video::P010, modifier: 0x0100_0000_0000_0002, planes: true }];
        assert_eq!(drm_formats(&formats), ["NV12", "P010:0x0100000000000002"]);
        assert_eq!(parse_drm("NV12"), Some((video::NV12, 0)));
        assert_eq!(parse_drm("P010:0x0100000000000002"), Some((video::P010, 0x0100_0000_0000_0002)));
        assert_eq!(parse_drm("x"), None);
    }

    #[test]
    fn lays_out_planes_like_gstreamer() {
        assert_eq!(default_layout("NV12", 1920, 1080)[1], (1920 * 1080, 1920));
        assert_eq!(default_layout("I420", 322, 241), [(0, 324), (324 * 242, 164), (324 * 242 + 164 * 121, 164)]);
        assert_eq!(default_layout("P010_10LE", 640, 360)[1], (1280 * 360, 1280));
    }
}
