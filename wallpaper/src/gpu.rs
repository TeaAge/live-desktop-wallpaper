//! One Direct3D 11 device for everything: the windmill and the other simulations, pictures,
//! shaders and videos all draw with it, on every monitor. Only one graphics driver stack is
//! loaded (no OpenGL next to D3D11), which saves memory and start-up time.
//!
//! Besides the device this module has the small 2D pipeline the scenes use: colored,
//! textured triangles in logical pixels with an affine transform (the meshes from
//! [`crate::mesh`]), full-screen pixel shaders, textures, swap chains and read-back.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use crate::com::{check, dll_fn, guid, Com};
use crate::mesh::{Composite, Vertex};
use crate::vcall;
use crate::win32::*;

pub const FMT_RGBA8: u32 = 28;
pub const FMT_BGRA8: u32 = 87;
pub const FMT_R8: u32 = 61;
pub const FMT_RGBA16F: u32 = 10;
pub const FMT_RGBA32F: u32 = 2;

const IID_IDXGI_DEVICE: GUID = guid(0x54ec77fa, 0x1377, 0x44e6, [0x8c, 0x32, 0x88, 0xfd, 0x5f, 0x44, 0xc8, 0x4c]);
const IID_IDXGI_FACTORY2: GUID = guid(0x50c83a1c, 0xe072, 0x4c48, [0x87, 0xb0, 0x36, 0x30, 0xfa, 0x36, 0xa6, 0xd0]);
pub const IID_ID3D11_TEXTURE2D: GUID = guid(0x6f15aaf2, 0xd208, 0x4e89, [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c]);
const IID_IDXGI_SWAP_CHAIN2: GUID = guid(0xa8be2ac4, 0x199f, 0x4946, [0xb3, 0x31, 0x79, 0x59, 0x9f, 0xb9, 0x8d, 0xe7]);
const IID_ID3D10_MULTITHREAD: GUID = guid(0x9b7e4e00, 0x342c, 0x4106, [0xa1, 0x9f, 0x4f, 0x27, 0x04, 0xf6, 0x89, 0xf0]);

pub const DXGI_ERROR_DEVICE_REMOVED: i32 = 0x887A_0005u32 as i32;
pub const DXGI_ERROR_DEVICE_RESET: i32 = 0x887A_0007u32 as i32;

type D3d11CreateDevice =
    unsafe extern "system" fn(*mut c_void, u32, isize, u32, *const u32, u32, u32, *mut *mut c_void, *mut u32, *mut *mut c_void) -> i32;
type D3dCompile = unsafe extern "system" fn(
    *const c_void,
    usize,
    *const u8,
    *const c_void,
    *const c_void,
    *const u8,
    *const u8,
    u32,
    u32,
    *mut *mut c_void,
    *mut *mut c_void,
) -> i32;
type MfCreateDxgiDeviceManager = unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> i32;

#[repr(C)]
pub struct Texture2dDesc {
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    pub array_size: u32,
    pub format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub usage: u32,
    pub bind_flags: u32,
    pub cpu_access_flags: u32,
    pub misc_flags: u32,
}

#[repr(C)]
struct SubresourceData {
    mem: *const c_void,
    pitch: u32,
    slice_pitch: u32,
}

#[repr(C)]
struct Mapped {
    data: *mut c_void,
    row_pitch: u32,
    depth_pitch: u32,
}

#[repr(C)]
struct BufferDesc {
    byte_width: u32,
    usage: u32,
    bind_flags: u32,
    cpu_access_flags: u32,
    misc_flags: u32,
    stride: u32,
}

#[repr(C)]
struct InputElement {
    name: *const u8,
    index: u32,
    format: u32,
    slot: u32,
    offset: u32,
    class: u32,
    step: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RtBlend {
    enable: BOOL,
    src: u32,
    dst: u32,
    op: u32,
    src_a: u32,
    dst_a: u32,
    op_a: u32,
    mask: u8,
    _pad: [u8; 3],
}

#[repr(C)]
struct BlendDesc {
    alpha_to_coverage: BOOL,
    independent: BOOL,
    rt: [RtBlend; 8],
}

#[repr(C)]
struct SamplerDesc {
    filter: u32,
    address: [u32; 3],
    lod_bias: f32,
    anisotropy: u32,
    comparison: u32,
    border: [f32; 4],
    min_lod: f32,
    max_lod: f32,
}

#[repr(C)]
struct RasterizerDesc {
    fill: u32,
    cull: u32,
    front_ccw: BOOL,
    depth_bias: i32,
    depth_bias_clamp: f32,
    slope_bias: f32,
    depth_clip: BOOL,
    scissor: BOOL,
    multisample: BOOL,
    aa_lines: BOOL,
}

#[repr(C)]
pub struct SwapChainDesc1 {
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub stereo: BOOL,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub buffer_usage: u32,
    pub buffer_count: u32,
    pub scaling: u32,
    pub swap_effect: u32,
    pub alpha_mode: u32,
    pub flags: u32,
}

/// A 2D texture with optional shader and render target views.
pub struct Texture {
    pub tex: Com,
    pub srv: Com,
    pub rtv: Com,
    pub w: u32,
    pub h: u32,
}

/// Where a scene draws: a texture with a render target view (non-owning).
#[derive(Clone, Copy)]
pub struct Target {
    pub tex: *mut c_void,
    pub rtv: *mut c_void,
    pub w: u32,
    pub h: u32,
}

impl Texture {
    pub fn target(&self) -> Target {
        Target { tex: self.tex.0, rtv: self.rtv.0, w: self.w, h: self.h }
    }
}

const MESH_HLSL: &str = r#"
cbuffer C : register(b0) { float4 r0; float4 r1; float4 tint; };
Texture2D t0 : register(t0);
SamplerState s0 : register(s0);
struct V { float2 p : POSITION; float2 uv : TEXCOORD; float4 c : COLOR; };
struct P { float4 pos : SV_Position; float2 uv : TEXCOORD; float4 c : COLOR; };
P vs(V v) {
    P o;
    float3 h = float3(v.p, 1.0);
    o.pos = float4(dot(r0.xyz, h), dot(r1.xyz, h), 0.0, 1.0);
    o.uv = v.uv;
    o.c = v.c * tint;
    return o;
}
float4 ps(P i) : SV_Target { return t0.Sample(s0, i.uv) * i.c; }
"#;

/// Full-screen triangle; pixel shaders get the pixel position (top-left origin) and uv.
pub const FULLSCREEN_VS: &str = r#"
struct P { float4 pos : SV_Position; float2 uv : TEXCOORD; };
P vs(uint id : SV_VertexID) {
    P o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}
"#;

/// Blend state index: normal, additive, multiply, opaque (no blending).
fn blend_index(c: Composite) -> usize {
    match c {
        Composite::Normal => 0,
        Composite::Additive => 1,
        Composite::Multiply => 2,
    }
}
pub const BLEND_OPAQUE: usize = 3;

pub struct Gpu {
    pub device: Com,
    pub context: Com,
    factory: Com,
    compile: D3dCompile,
    vs: Com,
    ps: Com,
    fs_vs: Com,
    layout: Com,
    blends: [Com; 4],
    pub sampler_linear: Com,
    pub sampler_point: Com,
    pub sampler_wrap: Com,
    raster: Com,
    cbuf: Com,
    vbuf: Cell<*mut c_void>,
    vcap: Cell<usize>,
    vpos: Cell<usize>,
    pub white: Texture,
    pub flash: Texture,
    scratch: RefCell<Vec<Vertex>>,
    last_cb: Cell<[f32; 12]>,
    manager: RefCell<Option<Com>>,
    pub video_support: bool,
    pub description: String,
}

impl Drop for Gpu {
    fn drop(&mut self) {
        let v = self.vbuf.get();
        if !v.is_null() {
            drop(Com(v));
        }
        unsafe { vcall!(self.context, 110, fn()) }; // ClearState
    }
}

impl Gpu {
    /// The hardware device (with video decoding if the driver has it), else the software
    /// rasterizer.
    ///
    /// # Safety
    /// COM must be initialized on this thread.
    pub unsafe fn new() -> Result<Self, String> {
        let create: D3d11CreateDevice = dll_fn("d3d11.dll", b"D3D11CreateDevice\0")?;
        let compile: D3dCompile = dll_fn("d3dcompiler_47.dll", b"D3DCompile\0")?;
        let levels: [u32; 4] = [0xb100, 0xb000, 0xa100, 0xa000];
        let mut device = Com::null();
        let mut context = Com::null();
        let mut video_support = true;
        let mut ok = false;
        for (driver, flags) in [(1u32, 0x20u32 | 0x800), (1, 0x20), (5, 0x20)] {
            device = Com::null();
            context = Com::null();
            if create(std::ptr::null_mut(), driver, 0, flags, levels.as_ptr(), 4, 7, &mut device.0, std::ptr::null_mut(), &mut context.0) >= 0 {
                video_support = flags & 0x800 != 0;
                ok = true;
                break;
            }
        }
        if !ok {
            return Err("Direct3D 11 ist nicht verfügbar".into());
        }
        // Media Foundation uses the device from its own threads.
        if let Ok(mt) = device.query(&IID_ID3D10_MULTITHREAD) {
            vcall!(mt, 5, fn(BOOL) -> BOOL, 1);
        }
        let dxgi = device.query(&IID_IDXGI_DEVICE)?;
        let mut adapter = Com::null();
        check(vcall!(dxgi, 7, fn(*mut *mut c_void) -> i32, &mut adapter.0), "GetAdapter")?;
        let mut factory = Com::null();
        check(vcall!(adapter, 6, fn(*const GUID, *mut *mut c_void) -> i32, &IID_IDXGI_FACTORY2, &mut factory.0), "IDXGIFactory2")?;
        let mut desc = [0u16; 160];
        vcall!(adapter, 8, fn(*mut u16) -> i32, desc.as_mut_ptr());
        let name = from_wide(&desc[..128]);
        let level = vcall!(device, 37, fn() -> u32);

        let mut gpu = Gpu {
            device,
            context,
            factory,
            compile,
            vs: Com::null(),
            ps: Com::null(),
            fs_vs: Com::null(),
            layout: Com::null(),
            blends: [Com::null(), Com::null(), Com::null(), Com::null()],
            sampler_linear: Com::null(),
            sampler_point: Com::null(),
            sampler_wrap: Com::null(),
            raster: Com::null(),
            cbuf: Com::null(),
            vbuf: Cell::new(std::ptr::null_mut()),
            vcap: Cell::new(0),
            vpos: Cell::new(0),
            white: Texture { tex: Com::null(), srv: Com::null(), rtv: Com::null(), w: 0, h: 0 },
            flash: Texture { tex: Com::null(), srv: Com::null(), rtv: Com::null(), w: 0, h: 0 },
            scratch: RefCell::new(Vec::new()),
            last_cb: Cell::new([f32::NAN; 12]),
            manager: RefCell::new(None),
            video_support,
            description: format!("{} | D3D11 {}.{}{}", name.trim(), level >> 12, (level >> 8) & 0xF, if video_support { "" } else { " (ohne Video)" }),
        };
        gpu.init_pipeline()?;
        Ok(gpu)
    }

    unsafe fn init_pipeline(&mut self) -> Result<(), String> {
        let vs_code = self.compile(MESH_HLSL, "vs", "vs_4_0")?;
        let ps_code = self.compile(MESH_HLSL, "ps", "ps_4_0")?;
        self.vs = self.vertex_shader(&vs_code)?;
        self.ps = self.pixel_shader(&ps_code)?;
        self.fs_vs = self.vertex_shader(&self.compile(FULLSCREEN_VS, "vs", "vs_4_0")?)?;
        let elems = [
            InputElement { name: b"POSITION\0".as_ptr(), index: 0, format: 16, slot: 0, offset: 0, class: 0, step: 0 },
            InputElement { name: b"TEXCOORD\0".as_ptr(), index: 0, format: 16, slot: 0, offset: 8, class: 0, step: 0 },
            InputElement { name: b"COLOR\0".as_ptr(), index: 0, format: FMT_RGBA8, slot: 0, offset: 16, class: 0, step: 0 },
        ];
        check(
            vcall!(self.device, 11, fn(*const InputElement, u32, *const u8, usize, *mut *mut c_void) -> i32, elems.as_ptr(), 3, vs_code.as_ptr(), vs_code.len(), &mut self.layout.0),
            "CreateInputLayout",
        )?;
        // ONE/INV_SRC_ALPHA, ONE/ONE, DEST_COLOR/INV_SRC_ALPHA, opaque.
        for (i, (enable, src, dst)) in [(1, 2u32, 6u32), (1, 2, 2), (1, 9, 6), (0, 2, 1)].into_iter().enumerate() {
            let rt = RtBlend { enable, src, dst, op: 1, src_a: 2, dst_a: if dst == 2 { 2 } else { 6 }, op_a: 1, mask: 0xF, _pad: [0; 3] };
            let desc = BlendDesc { alpha_to_coverage: 0, independent: 0, rt: [rt; 8] };
            check(vcall!(self.device, 20, fn(*const BlendDesc, *mut *mut c_void) -> i32, &desc, &mut self.blends[i].0), "CreateBlendState")?;
        }
        let sampler = |filter: u32, address: u32| -> Result<Com, String> {
            let d = SamplerDesc {
                filter,
                address: [address; 3],
                lod_bias: 0.0,
                anisotropy: 1,
                comparison: 1,
                border: [0.0; 4],
                min_lod: 0.0,
                max_lod: f32::MAX,
            };
            let mut s = Com::null();
            check(vcall!(self.device, 23, fn(*const SamplerDesc, *mut *mut c_void) -> i32, &d, &mut s.0), "CreateSamplerState")?;
            Ok(s)
        };
        self.sampler_linear = sampler(0x15, 3)?;
        self.sampler_point = sampler(0, 3)?;
        self.sampler_wrap = sampler(0x15, 1)?;
        let rd = RasterizerDesc {
            fill: 3,
            cull: 1,
            front_ccw: 0,
            depth_bias: 0,
            depth_bias_clamp: 0.0,
            slope_bias: 0.0,
            depth_clip: 1,
            scissor: 0,
            multisample: 0,
            aa_lines: 0,
        };
        check(vcall!(self.device, 22, fn(*const RasterizerDesc, *mut *mut c_void) -> i32, &rd, &mut self.raster.0), "CreateRasterizerState")?;
        self.cbuf = self.constant_buffer(256)?;
        self.white = self.texture(1, 1, FMT_RGBA8, Some(&[255, 255, 255, 255]), false)?;
        const FLASH: usize = 128;
        self.flash = self.texture(FLASH as u32, FLASH as u32, FMT_RGBA8, Some(&crate::mesh::flash_sprite(FLASH)), false)?;
        Ok(())
    }

    /// The reason the device stopped working (driver update, reset, GPU removed), if it did.
    pub fn removed(&self) -> Option<i32> {
        let hr = unsafe { vcall!(self.device, 39, fn() -> i32) };
        (hr != 0).then_some(hr)
    }

    // ---- shaders ------------------------------------------------------------------------------

    /// Compile HLSL source; the error text names line and column.
    pub fn compile(&self, src: &str, entry: &str, target: &str) -> Result<Vec<u8>, String> {
        let entry = format!("{entry}\0");
        let target = format!("{target}\0");
        let mut code = Com::null();
        let mut errors = Com::null();
        unsafe {
            let hr = (self.compile)(
                src.as_ptr() as *const c_void,
                src.len(),
                b"shader\0".as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                entry.as_ptr(),
                target.as_ptr(),
                1 << 15, // OPTIMIZATION_LEVEL3
                0,
                &mut code.0,
                &mut errors.0,
            );
            if hr < 0 {
                let text = if errors.is_null() { String::new() } else { blob_string(&errors) };
                return Err(format!("Shader: {}", text.trim()));
            }
            let ptr = vcall!(code, 3, fn() -> *const u8);
            let len = vcall!(code, 4, fn() -> usize);
            Ok(std::slice::from_raw_parts(ptr, len).to_vec())
        }
    }

    pub fn vertex_shader(&self, code: &[u8]) -> Result<Com, String> {
        let mut s = Com::null();
        unsafe { check(vcall!(self.device, 12, fn(*const u8, usize, *mut c_void, *mut *mut c_void) -> i32, code.as_ptr(), code.len(), std::ptr::null_mut(), &mut s.0), "CreateVertexShader")? };
        Ok(s)
    }

    pub fn pixel_shader(&self, code: &[u8]) -> Result<Com, String> {
        let mut s = Com::null();
        unsafe { check(vcall!(self.device, 15, fn(*const u8, usize, *mut c_void, *mut *mut c_void) -> i32, code.as_ptr(), code.len(), std::ptr::null_mut(), &mut s.0), "CreatePixelShader")? };
        Ok(s)
    }

    /// Compile a full-screen pixel shader (entry point `ps`, input `float4 pos : SV_Position,
    /// float2 uv : TEXCOORD`).
    pub fn fullscreen_shader(&self, src: &str) -> Result<Com, String> {
        self.pixel_shader(&self.compile(src, "ps", "ps_4_0")?)
    }

    pub fn constant_buffer(&self, bytes: u32) -> Result<Com, String> {
        let d = BufferDesc { byte_width: bytes.div_ceil(16) * 16, usage: 2, bind_flags: 4, cpu_access_flags: 0x10000, misc_flags: 0, stride: 0 };
        let mut b = Com::null();
        unsafe { check(vcall!(self.device, 3, fn(*const BufferDesc, *const c_void, *mut *mut c_void) -> i32, &d, std::ptr::null(), &mut b.0), "CreateBuffer")? };
        Ok(b)
    }

    /// Write `data` into a dynamic buffer.
    pub fn upload<T: Copy>(&self, buffer: &Com, data: &[T]) {
        unsafe {
            let mut m = Mapped { data: std::ptr::null_mut(), row_pitch: 0, depth_pitch: 0 };
            if vcall!(self.context, 14, fn(*mut c_void, u32, u32, u32, *mut Mapped) -> i32, buffer.0, 0, 4, 0, &mut m) >= 0 {
                std::ptr::copy_nonoverlapping(data.as_ptr() as *const u8, m.data as *mut u8, std::mem::size_of_val(data));
                vcall!(self.context, 15, fn(*mut c_void, u32), buffer.0, 0);
            }
        }
    }

    // ---- textures -----------------------------------------------------------------------------

    /// A texture, optionally filled with tightly packed rows and usable as render target.
    pub fn texture(&self, w: u32, h: u32, format: u32, data: Option<&[u8]>, render_target: bool) -> Result<Texture, String> {
        let desc = Texture2dDesc {
            width: w.max(1),
            height: h.max(1),
            mip_levels: 1,
            array_size: 1,
            format,
            sample_count: 1,
            sample_quality: 0,
            usage: 0,
            bind_flags: 0x8 | if render_target { 0x20 } else { 0 },
            cpu_access_flags: 0,
            misc_flags: 0,
        };
        let bpp = match format {
            FMT_R8 => 1,
            FMT_RGBA16F => 8,
            FMT_RGBA32F => 16,
            _ => 4,
        };
        let init = data.map(|d| SubresourceData { mem: d.as_ptr() as *const c_void, pitch: w * bpp, slice_pitch: 0 });
        let mut t = Texture { tex: Com::null(), srv: Com::null(), rtv: Com::null(), w: w.max(1), h: h.max(1) };
        unsafe {
            check(
                vcall!(self.device, 5, fn(*const Texture2dDesc, *const SubresourceData, *mut *mut c_void) -> i32, &desc, init.as_ref().map_or(std::ptr::null(), |i| i as *const _), &mut t.tex.0),
                "CreateTexture2D",
            )?;
            check(vcall!(self.device, 7, fn(*mut c_void, *const c_void, *mut *mut c_void) -> i32, t.tex.0, std::ptr::null(), &mut t.srv.0), "CreateShaderResourceView")?;
            if render_target {
                check(vcall!(self.device, 9, fn(*mut c_void, *const c_void, *mut *mut c_void) -> i32, t.tex.0, std::ptr::null(), &mut t.rtv.0), "CreateRenderTargetView")?;
            }
        }
        Ok(t)
    }

    /// Replace a texture's pixels (tightly packed rows of `pitch` bytes).
    pub fn update(&self, tex: &Texture, data: &[u8], pitch: u32) {
        unsafe { vcall!(self.context, 48, fn(*mut c_void, u32, *const c_void, *const c_void, u32, u32), tex.tex.0, 0, std::ptr::null(), data.as_ptr() as *const c_void, pitch, 0) };
    }

    /// Copy one texture into another of the same size and format.
    pub fn copy(&self, dst: *mut c_void, src: *mut c_void) {
        unsafe { vcall!(self.context, 47, fn(*mut c_void, *mut c_void), dst, src) };
    }

    /// Read a target back as bottom-up BGRA rows (BMP order).
    pub fn read_bgra(&self, target: &Target) -> Result<Vec<u8>, String> {
        let desc = Texture2dDesc {
            width: target.w,
            height: target.h,
            mip_levels: 1,
            array_size: 1,
            format: FMT_BGRA8,
            sample_count: 1,
            sample_quality: 0,
            usage: 3,
            bind_flags: 0,
            cpu_access_flags: 0x20000,
            misc_flags: 0,
        };
        unsafe {
            let mut staging = Com::null();
            check(vcall!(self.device, 5, fn(*const Texture2dDesc, *const c_void, *mut *mut c_void) -> i32, &desc, std::ptr::null(), &mut staging.0), "Staging-Textur")?;
            self.copy(staging.0, target.tex);
            let mut m = Mapped { data: std::ptr::null_mut(), row_pitch: 0, depth_pitch: 0 };
            check(vcall!(self.context, 14, fn(*mut c_void, u32, u32, u32, *mut Mapped) -> i32, staging.0, 0, 1, 0, &mut m), "Map")?;
            let row = (target.w * 4) as usize;
            let mut out = vec![0u8; row * target.h as usize];
            for y in 0..target.h as usize {
                let src = (m.data as *const u8).add(y * m.row_pitch as usize);
                let dst = (target.h as usize - 1 - y) * row;
                std::ptr::copy_nonoverlapping(src, out.as_mut_ptr().add(dst), row);
            }
            vcall!(self.context, 15, fn(*mut c_void, u32), staging.0, 0);
            Ok(out)
        }
    }

    // ---- drawing ------------------------------------------------------------------------------

    /// Start drawing into `target`: render target, viewport and the mesh pipeline.
    pub fn begin(&self, target: &Target) {
        unsafe {
            let rtv = target.rtv;
            vcall!(self.context, 33, fn(u32, *const *mut c_void, *mut c_void), 1, &rtv, std::ptr::null_mut());
            let vp: [f32; 6] = [0.0, 0.0, target.w as f32, target.h as f32, 0.0, 1.0];
            vcall!(self.context, 44, fn(u32, *const [f32; 6]), 1, &vp);
            vcall!(self.context, 43, fn(*mut c_void), self.raster.0);
        }
    }

    pub fn clear(&self, target: &Target, rgba: [f32; 4]) {
        unsafe { vcall!(self.context, 50, fn(*mut c_void, *const [f32; 4]), target.rtv, &rgba) };
    }

    pub fn set_blend(&self, index: usize) {
        unsafe { vcall!(self.context, 35, fn(*mut c_void, *const [f32; 4], u32), self.blends[index].0, &[0.0; 4], 0xFFFF_FFFF) };
    }

    /// Append vertices to the shared dynamic vertex buffer; returns the first vertex index.
    fn push_vertices(&self, verts: &[Vertex]) -> Option<u32> {
        let stride = std::mem::size_of::<Vertex>();
        unsafe {
            let mut discard = false;
            if self.vpos.get() + verts.len() > self.vcap.get() {
                if verts.len() > self.vcap.get() {
                    // Grow (to the next power of two, at least 64k vertices).
                    let cap = verts.len().next_power_of_two().max(65536);
                    let d = BufferDesc { byte_width: (cap * stride) as u32, usage: 2, bind_flags: 1, cpu_access_flags: 0x10000, misc_flags: 0, stride: 0 };
                    let mut b: *mut c_void = std::ptr::null_mut();
                    if vcall!(self.device, 3, fn(*const BufferDesc, *const c_void, *mut *mut c_void) -> i32, &d, std::ptr::null(), &mut b) < 0 {
                        return None;
                    }
                    let old = self.vbuf.replace(b);
                    if !old.is_null() {
                        drop(Com(old));
                    }
                    self.vcap.set(cap);
                }
                self.vpos.set(0);
                discard = true;
            }
            let start = self.vpos.get();
            let mut m = Mapped { data: std::ptr::null_mut(), row_pitch: 0, depth_pitch: 0 };
            let mode = if discard || start == 0 { 4 } else { 5 }; // WRITE_DISCARD / NO_OVERWRITE
            if vcall!(self.context, 14, fn(*mut c_void, u32, u32, u32, *mut Mapped) -> i32, self.vbuf.get(), 0, mode, 0, &mut m) < 0 {
                return None;
            }
            std::ptr::copy_nonoverlapping(verts.as_ptr() as *const u8, (m.data as *mut u8).add(start * stride), std::mem::size_of_val(verts));
            vcall!(self.context, 15, fn(*mut c_void, u32), self.vbuf.get(), 0);
            self.vpos.set(start + verts.len());
            Some(start as u32)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_with(&self, target: &Target, lw: f32, lh: f32, verts: &[Vertex], srv: &Com, sampler: &Com, blend: usize, t: [f32; 6], tint: [f32; 4]) {
        if verts.is_empty() || lw <= 0.0 || lh <= 0.0 {
            return;
        }
        let Some(first) = self.push_vertices(verts) else { return };
        let _ = target;
        // Logical pixels -> clip space, after the transform.
        let (sx, sy) = (2.0 / lw, -2.0 / lh);
        let cb: [f32; 12] = [
            t[0] * sx,
            t[2] * sx,
            t[4] * sx - 1.0,
            0.0,
            t[1] * sy,
            t[3] * sy,
            t[5] * sy + 1.0,
            0.0,
            tint[0],
            tint[1],
            tint[2],
            tint[3],
        ];
        self.set_cb(cb);
        unsafe {
            let c = &self.context;
            let stride = std::mem::size_of::<Vertex>() as u32;
            let offset = 0u32;
            let vb = self.vbuf.get();
            vcall!(c, 17, fn(*mut c_void), self.layout.0);
            vcall!(c, 18, fn(u32, u32, *const *mut c_void, *const u32, *const u32), 0, 1, &vb, &stride, &offset);
            vcall!(c, 24, fn(u32), 4);
            vcall!(c, 11, fn(*mut c_void, *const c_void, u32), self.vs.0, std::ptr::null(), 0);
            vcall!(c, 9, fn(*mut c_void, *const c_void, u32), self.ps.0, std::ptr::null(), 0);
            vcall!(c, 7, fn(u32, u32, *const *mut c_void), 0, 1, &self.cbuf.0);
            vcall!(c, 8, fn(u32, u32, *const *mut c_void), 0, 1, &srv.0);
            vcall!(c, 10, fn(u32, u32, *const *mut c_void), 0, 1, &sampler.0);
            self.set_blend(blend);
            vcall!(c, 13, fn(u32, u32), verts.len() as u32, first);
        }
    }

    /// Upload the mesh constants only when they changed.
    fn set_cb(&self, cb: [f32; 12]) {
        if self.last_cb.get() != cb {
            self.upload(&self.cbuf, &cb);
            self.last_cb.set(cb);
        }
    }

    /// Collect a frame's meshes and draw them with one vertex upload.
    pub fn batch(&self, target: &Target, lw: f32, lh: f32) -> Batch<'_> {
        let mut verts = self.scratch.take();
        verts.clear();
        Batch { gpu: self, target: *target, lw, lh, verts, calls: Vec::new() }
    }

    /// A textured rectangle: `src` in uv (left, top, right, bottom), `dst` in target pixels.
    pub fn quad(&self, target: &Target, srv: &Com, src: [f32; 4], dst: [f32; 4], alpha: f32, blend: usize, point: bool) {
        let c = [(alpha.clamp(0.0, 1.0) * 255.0) as u8; 4];
        let q = |x: f32, y: f32, u: f32, v: f32| Vertex { x, y, u, v, rgba: c };
        let verts = [
            q(dst[0], dst[1], src[0], src[1]),
            q(dst[2], dst[1], src[2], src[1]),
            q(dst[2], dst[3], src[2], src[3]),
            q(dst[0], dst[1], src[0], src[1]),
            q(dst[2], dst[3], src[2], src[3]),
            q(dst[0], dst[3], src[0], src[3]),
        ];
        let sampler = if point { &self.sampler_point } else { &self.sampler_linear };
        self.draw_with(target, target.w as f32, target.h as f32, &verts, srv, sampler, blend, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], [1.0; 4]);
    }

    /// Run a full-screen pixel shader into `target` with constant buffer `cb` (slot b0) and
    /// textures `srvs` (slots t0..).
    pub fn fullscreen(&self, target: &Target, ps: &Com, cb: Option<&Com>, srvs: &[*mut c_void], sampler: &Com, blend: usize) {
        unsafe {
            let c = &self.context;
            vcall!(c, 17, fn(*mut c_void), std::ptr::null_mut());
            vcall!(c, 24, fn(u32), 4);
            vcall!(c, 11, fn(*mut c_void, *const c_void, u32), self.fs_vs.0, std::ptr::null(), 0);
            vcall!(c, 9, fn(*mut c_void, *const c_void, u32), ps.0, std::ptr::null(), 0);
            if let Some(cb) = cb {
                vcall!(c, 16, fn(u32, u32, *const *mut c_void), 0, 1, &cb.0);
            }
            if !srvs.is_empty() {
                vcall!(c, 8, fn(u32, u32, *const *mut c_void), 0, srvs.len() as u32, srvs.as_ptr());
            }
            vcall!(c, 10, fn(u32, u32, *const *mut c_void), 0, 1, &sampler.0);
            self.set_blend(blend);
            let _ = target;
            vcall!(c, 13, fn(u32, u32), 3, 0);
            // Unbind the textures: one of them may be the next frame's render target.
            if !srvs.is_empty() {
                let none = [std::ptr::null_mut::<c_void>(); 4];
                vcall!(c, 8, fn(u32, u32, *const *mut c_void), 0, srvs.len().min(4) as u32, none.as_ptr());
            }
        }
    }

    /// Unbind the render target (before a texture that was one is read).
    pub fn unbind_target(&self) {
        unsafe {
            let none: *mut c_void = std::ptr::null_mut();
            vcall!(self.context, 33, fn(u32, *const *mut c_void, *mut c_void), 1, &none, std::ptr::null_mut());
        }
    }

    pub fn flush(&self) {
        unsafe { vcall!(self.context, 111, fn()) };
    }

    // ---- swap chains and video ------------------------------------------------------------------

    /// A flip-model swap chain on `hwnd` (blit model as fallback).
    pub fn swap_chain(&self, hwnd: HWND, w: u32, h: u32) -> Result<SwapChain, String> {
        let mut desc = SwapChainDesc1 {
            width: w.max(1),
            height: h.max(1),
            format: FMT_BGRA8,
            stereo: 0,
            sample_count: 1,
            sample_quality: 0,
            buffer_usage: 0x20,
            buffer_count: 2,
            scaling: 0,
            swap_effect: 3,
            alpha_mode: 0,
            flags: 0x40, // FRAME_LATENCY_WAITABLE_OBJECT
        };
        type Create = unsafe extern "system" fn(*mut c_void, *mut c_void, HWND, *const SwapChainDesc1, *const c_void, *mut c_void, *mut *mut c_void) -> i32;
        let mut sc = Com::null();
        let mut flip = true;
        unsafe {
            let create = self.factory.slot::<Create>(15);
            if create(self.factory.0, self.device.0, hwnd, &desc, std::ptr::null(), std::ptr::null_mut(), &mut sc.0) < 0 {
                desc.swap_effect = 0;
                desc.buffer_count = 1;
                desc.flags = 0;
                flip = false;
                check(create(self.factory.0, self.device.0, hwnd, &desc, std::ptr::null(), std::ptr::null_mut(), &mut sc.0), "CreateSwapChainForHwnd")?;
            }
            // No Alt+Enter full screen.
            vcall!(self.factory, 8, fn(HWND, u32) -> i32, hwnd, 2);
        }
        // One frame in flight: render only when the last one was shown, waiting in the kernel
        // (some drivers spin the CPU inside Present when the GPU is behind).
        let mut waitable = 0;
        if flip {
            if let Ok(sc2) = unsafe { sc.query(&IID_IDXGI_SWAP_CHAIN2) } {
                unsafe {
                    vcall!(sc2, 31, fn(u32) -> i32, 1);
                    waitable = vcall!(sc2, 33, fn() -> HANDLE);
                }
            }
        }
        let mut s = SwapChain { sc, back: Com::null(), rtv: Com::null(), w: w.max(1), h: h.max(1), flip, waitable, token: false };
        s.make_views(self)?;
        Ok(s)
    }

    /// The Media Foundation device manager for this device (made once).
    pub fn mf_manager(&self) -> Result<Com, String> {
        if let Some(m) = self.manager.borrow().as_ref() {
            return Ok(unsafe { m.clone_ref() });
        }
        unsafe {
            let create: MfCreateDxgiDeviceManager = dll_fn("mfplat.dll", b"MFCreateDXGIDeviceManager ")?;
            let mut token = 0u32;
            let mut m = Com::null();
            check(create(&mut token, &mut m.0), "MFCreateDXGIDeviceManager")?;
            check(vcall!(m, 7, fn(*mut c_void, u32) -> i32, self.device.0, token), "ResetDevice")?;
            let out = m.clone_ref();
            *self.manager.borrow_mut() = Some(m);
            Ok(out)
        }
    }
}

/// Meshes of one frame, drawn in order by [`Batch::finish`].
pub struct Batch<'a> {
    gpu: &'a Gpu,
    target: Target,
    lw: f32,
    lh: f32,
    verts: Vec<Vertex>,
    /// (first vertex, count, texture, blend state)
    calls: Vec<(u32, u32, *mut c_void, usize)>,
}

impl Batch<'_> {
    /// Add triangles through the affine transform `t` (applied here on the CPU, so all draws
    /// share one constant buffer).
    pub fn add(&mut self, verts: &[Vertex], tex: &Texture, blend: Composite, t: [f32; 6]) {
        if verts.is_empty() {
            return;
        }
        let first = self.verts.len() as u32;
        if t == [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] {
            self.verts.extend_from_slice(verts);
        } else {
            self.verts.extend(verts.iter().map(|v| Vertex { x: t[0] * v.x + t[2] * v.y + t[4], y: t[1] * v.x + t[3] * v.y + t[5], ..*v }));
        }
        let index = blend_index(blend);
        // Merge with the previous call when nothing changes in between.
        if let Some(last) = self.calls.last_mut() {
            if last.2 == tex.srv.0 && last.3 == index && last.0 + last.1 == first {
                last.1 += verts.len() as u32;
                return;
            }
        }
        self.calls.push((first, verts.len() as u32, tex.srv.0, index));
    }

    pub fn finish(self) {
        let gpu = self.gpu;
        if !self.verts.is_empty() && self.lw > 0.0 && self.lh > 0.0 {
            if let Some(base) = gpu.push_vertices(&self.verts) {
                let (sx, sy) = (2.0 / self.lw, -2.0 / self.lh);
                gpu.set_cb([sx, 0.0, -1.0, 0.0, 0.0, sy, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
                unsafe {
                    let c = &gpu.context;
                    let stride = std::mem::size_of::<Vertex>() as u32;
                    let offset = 0u32;
                    let vb = gpu.vbuf.get();
                    vcall!(c, 17, fn(*mut c_void), gpu.layout.0);
                    vcall!(c, 18, fn(u32, u32, *const *mut c_void, *const u32, *const u32), 0, 1, &vb, &stride, &offset);
                    vcall!(c, 24, fn(u32), 4);
                    vcall!(c, 11, fn(*mut c_void, *const c_void, u32), gpu.vs.0, std::ptr::null(), 0);
                    vcall!(c, 9, fn(*mut c_void, *const c_void, u32), gpu.ps.0, std::ptr::null(), 0);
                    vcall!(c, 7, fn(u32, u32, *const *mut c_void), 0, 1, &gpu.cbuf.0);
                    vcall!(c, 10, fn(u32, u32, *const *mut c_void), 0, 1, &gpu.sampler_linear.0);
                    let (mut srv, mut blend) = (std::ptr::null_mut(), usize::MAX);
                    for &(first, count, tex, b) in &self.calls {
                        if tex != srv {
                            vcall!(c, 8, fn(u32, u32, *const *mut c_void), 0, 1, &tex);
                            srv = tex;
                        }
                        if b != blend {
                            gpu.set_blend(b);
                            blend = b;
                        }
                        vcall!(c, 13, fn(u32, u32), count, base + first);
                    }
                }
            }
        }
        let _ = self.target;
        *gpu.scratch.borrow_mut() = self.verts;
    }
}

unsafe fn blob_string(blob: &Com) -> String {
    let ptr = vcall!(blob, 3, fn() -> *const u8);
    let len = vcall!(blob, 4, fn() -> usize);
    String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned()
}

pub struct SwapChain {
    pub sc: Com,
    back: Com,
    rtv: Com,
    pub w: u32,
    pub h: u32,
    pub flip: bool,
    /// Signaled when a new frame may be queued (0 = not available).
    waitable: HANDLE,
    /// We already took the waitable's signal and have not presented since.
    token: bool,
}

impl Drop for SwapChain {
    fn drop(&mut self) {
        if self.waitable != 0 {
            unsafe { CloseHandle(self.waitable) };
        }
    }
}

impl SwapChain {
    fn make_views(&mut self, gpu: &Gpu) -> Result<(), String> {
        unsafe {
            check(vcall!(self.sc, 9, fn(u32, *const GUID, *mut *mut c_void) -> i32, 0, &IID_ID3D11_TEXTURE2D, &mut self.back.0), "GetBuffer")?;
            check(vcall!(gpu.device, 9, fn(*mut c_void, *const c_void, *mut *mut c_void) -> i32, self.back.0, std::ptr::null(), &mut self.rtv.0), "CreateRenderTargetView")?;
        }
        Ok(())
    }

    pub fn target(&self) -> Target {
        Target { tex: self.back.0, rtv: self.rtv.0, w: self.w, h: self.h }
    }

    /// The handle to wait on when [`SwapChain::ready`] said no (0 if there is none).
    pub fn waitable(&self) -> HANDLE {
        if self.token {
            0
        } else {
            self.waitable
        }
    }

    /// The waitable was signaled while someone else waited on it.
    pub fn grant(&mut self) {
        self.token = true;
    }

    /// Whether a frame can be queued now without blocking.
    pub fn ready(&mut self) -> bool {
        if self.waitable == 0 || self.token {
            return true;
        }
        if unsafe { WaitForSingleObject(self.waitable, 0) } == WAIT_OBJECT_0 {
            self.token = true;
            true
        } else {
            false
        }
    }

    /// Show the back buffer. Errors are HRESULTs (device removed/reset needs a new device).
    pub fn present(&mut self) -> Result<(), i32> {
        self.token = false;
        let hr = unsafe { vcall!(self.sc, 8, fn(u32, u32) -> i32, 0, 0) };
        if hr < 0 {
            Err(hr)
        } else {
            Ok(())
        }
    }

    pub fn resize(&mut self, gpu: &Gpu, w: u32, h: u32) -> Result<(), String> {
        if (w, h) == (self.w, self.h) || w == 0 || h == 0 {
            return Ok(());
        }
        gpu.unbind_target();
        self.rtv = Com::null();
        self.back = Com::null();
        gpu.flush();
        let flags = if self.waitable != 0 { 0x40 } else { 0 };
        unsafe { check(vcall!(self.sc, 13, fn(u32, u32, u32, u32, u32) -> i32, 0, w, h, 0, flags), "ResizeBuffers")? };
        self.w = w;
        self.h = h;
        self.make_views(gpu)
    }
}

/// Write bottom-up BGRA rows as a 32-bit BMP file.
pub fn write_bmp(path: &std::path::Path, w: i32, h: i32, bgra: &[u8]) -> std::io::Result<()> {
    let data_len = (w * h * 4) as u32;
    let mut out = Vec::with_capacity(54 + data_len as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(54 + data_len).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    // The alpha channel of the back buffer is meaningless; make every pixel opaque.
    out.extend(bgra.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2], 255]));
    std::fs::write(path, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn struct_sizes_match_d3d11() {
        assert_eq!(std::mem::size_of::<BlendDesc>(), 264);
        assert_eq!(std::mem::size_of::<SamplerDesc>(), 52);
        assert_eq!(std::mem::size_of::<RasterizerDesc>(), 40);
        assert_eq!(std::mem::size_of::<InputElement>(), 32);
        assert_eq!(std::mem::size_of::<Texture2dDesc>(), 44);
        assert_eq!(std::mem::size_of::<Vertex>(), 20);
    }
}
