//! Our own HEVC (H.265) player on the GPU's hardware decoder, through the D3D11 video API
//! (DXVA), like Chromium does it. No Windows codec extension is needed.
//!
//! The host's part: read samples from the MP4 ([`crate::mp4`]), parse parameter sets and
//! slice headers and compute picture order counts with the ChromeOS parser (`cros-codecs`),
//! keep the decoded picture buffer and its reference marking (H.265 8.3.2), and hand each
//! picture's parameters plus the raw slices to the GPU ("short slice" format: the GPU parses
//! the slice data itself). Decoded frames are scaled and converted to RGB by the GPU's video
//! processor straight into the swap chain; nothing is copied through the CPU.

use std::ffi::c_void;
use std::io::Cursor;
use std::path::Path;
use std::time::{Duration, Instant};

use cros_codecs::codec::h265::parser::{Nalu, NaluType, Parser, Pps, Slice, Sps};
use cros_codecs::codec::h265::picture::PictureData;

use crate::com::{check, guid, Com};
use crate::mp4::{to_annex_b, HevcTrack};
use crate::video::Fit;
use crate::win32::*;

const IID_ID3D11_VIDEO_DEVICE: GUID = guid(0x10ec4d5b, 0x975a, 0x4689, [0xb9, 0xe4, 0xd0, 0xaa, 0xc3, 0x0f, 0xe3, 0x33]);
const IID_ID3D11_VIDEO_CONTEXT: GUID = guid(0x61f21c45, 0x3c0e, 0x4a74, [0x9c, 0xea, 0x67, 0x10, 0x0d, 0x9a, 0xd5, 0xe4]);
const IID_ID3D11_TEXTURE2D: GUID = guid(0x6f15aaf2, 0xd208, 0x4e89, [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c]);
const PROFILE_HEVC_MAIN: GUID = guid(0x5b11d51b, 0x2f4c, 0x4452, [0xbc, 0xc3, 0x09, 0xf2, 0xa1, 0x16, 0x0c, 0xc0]);
const PROFILE_HEVC_MAIN10: GUID = guid(0x107af0e0, 0xef1a, 0x4d19, [0xab, 0xa8, 0x67, 0xa1, 0x63, 0x07, 0x3d, 0x13]);

const DXGI_FORMAT_NV12: u32 = 103;
const DXGI_FORMAT_P010: u32 = 104;
const BIND_DECODER: u32 = 0x200;
const BIND_SHADER_RESOURCE: u32 = 0x8;

const BUFFER_PICTURE_PARAMETERS: u32 = 0;
const BUFFER_INVERSE_QUANTIZATION_MATRIX: u32 = 4;
const BUFFER_SLICE_CONTROL: u32 = 5;
const BUFFER_BITSTREAM: u32 = 6;

const E_PENDING: i32 = 0x8000_000Au32 as i32;
const DXGI_ERROR_WAS_STILL_DRAWING: i32 = 0x887A_000Au32 as i32;

// ---- DXVA structures (dxva.h) -----------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
struct PicParamsHevc {
    pic_width_in_min_cbs_y: u16,
    pic_height_in_min_cbs_y: u16,
    format_and_sequence_info_flags: u16,
    curr_pic: u8,
    sps_max_dec_pic_buffering_minus1: u8,
    log2_min_luma_coding_block_size_minus3: u8,
    log2_diff_max_min_luma_coding_block_size: u8,
    log2_min_transform_block_size_minus2: u8,
    log2_diff_max_min_transform_block_size: u8,
    max_transform_hierarchy_depth_inter: u8,
    max_transform_hierarchy_depth_intra: u8,
    num_short_term_ref_pic_sets: u8,
    num_long_term_ref_pics_sps: u8,
    num_ref_idx_l0_default_active_minus1: u8,
    num_ref_idx_l1_default_active_minus1: u8,
    init_qp_minus26: i8,
    uc_num_delta_pocs_of_ref_rps_idx: u8,
    w_num_bits_for_short_term_rps_in_slice: u16,
    reserved_bits2: u16,
    coding_param_tool_flags: u32,
    coding_setting_picture_property_flags: u32,
    pps_cb_qp_offset: i8,
    pps_cr_qp_offset: i8,
    num_tile_columns_minus1: u8,
    num_tile_rows_minus1: u8,
    column_width_minus1: [u16; 19],
    row_height_minus1: [u16; 21],
    diff_cu_qp_delta_depth: u8,
    pps_beta_offset_div2: i8,
    pps_tc_offset_div2: i8,
    log2_parallel_merge_level_minus2: u8,
    curr_pic_order_cnt_val: i32,
    ref_pic_list: [u8; 15],
    reserved_bits5: u8,
    pic_order_cnt_val_list: [i32; 15],
    ref_pic_set_st_curr_before: [u8; 8],
    ref_pic_set_st_curr_after: [u8; 8],
    ref_pic_set_lt_curr: [u8; 8],
    reserved_bits6: u16,
    reserved_bits7: u16,
    status_report_feedback_number: u32,
}
const _: () = assert!(std::mem::size_of::<PicParamsHevc>() == 232);

#[repr(C)]
struct QmatrixHevc {
    lists0: [[u8; 16]; 6],
    lists1: [[u8; 64]; 6],
    lists2: [[u8; 64]; 6],
    lists3: [[u8; 64]; 2],
    dc_size_id2: [u8; 6],
    dc_size_id3: [u8; 2],
}
const _: () = assert!(std::mem::size_of::<QmatrixHevc>() == 1000);

/// DXVA_Slice_HEVC_Short; dxva.h packs it to 10 bytes.
const SLICE_SHORT_SIZE: usize = 10;

#[repr(C)]
struct DecoderBufferDesc {
    buffer_type: u32,
    buffer_index: u32,
    data_offset: u32,
    data_size: u32,
    first_mb_address: u32,
    num_mbs_in_buffer: u32,
    width: u32,
    height: u32,
    stride: u32,
    reserved_bits: u32,
    iv: *mut c_void,
    iv_size: u32,
    partial_encryption: BOOL,
    encrypted_block_info: [u32; 3],
}

#[repr(C)]
struct DecoderDesc {
    guid: GUID,
    sample_width: u32,
    sample_height: u32,
    output_format: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DecoderConfig {
    encryption_guids: [GUID; 3],
    bitstream_raw: u32,
    rest: [u32; 11],
    min_render_target_buff_count: u16,
    decoder_specific: u16,
}
const _: () = assert!(std::mem::size_of::<DecoderConfig>() == 100);

#[repr(C)]
struct Texture2dDesc {
    width: u32,
    height: u32,
    mip_levels: u32,
    array_size: u32,
    format: u32,
    sample_count: u32,
    sample_quality: u32,
    usage: u32,
    bind_flags: u32,
    cpu_access_flags: u32,
    misc_flags: u32,
}

#[repr(C)]
struct VpContentDesc {
    input_frame_format: u32,
    input_rate: [u32; 2],
    input_width: u32,
    input_height: u32,
    output_rate: [u32; 2],
    output_width: u32,
    output_height: u32,
    usage: u32,
}

#[repr(C)]
struct VpStream {
    enable: BOOL,
    output_index: u32,
    input_frame_or_field: u32,
    past_frames: u32,
    future_frames: u32,
    past_surfaces: *mut *mut c_void,
    input_surface: *mut c_void,
    future_surfaces: *mut *mut c_void,
    past_surfaces_right: *mut *mut c_void,
    input_surface_right: *mut c_void,
    future_surfaces_right: *mut *mut c_void,
}

// ---- decoded picture buffer --------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RefKind {
    None,
    Short,
    Long,
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    poc: i32,
    reference: RefKind,
    /// Presentation time (track units, counting loops) while waiting to be shown.
    pending: Option<i64>,
}

impl Slot {
    fn free(&self) -> bool {
        self.reference == RefKind::None && self.pending.is_none()
    }
}

pub struct HevcPlayer {
    track: HevcTrack,
    parser: Parser,
    video_device: Com,
    video_context: Com,
    decoder: Com,
    _textures: Com,
    out_views: Vec<Com>,
    in_views: Vec<Com>,
    vp_enum: Com,
    vp: Com,
    vp_out: Com,
    slots: Vec<Slot>,
    width: u32,
    height: u32,
    /// Visible part of the decoded picture (conformance window): left, top, right, bottom.
    crop: [u32; 4],
    out_size: (u32, u32),
    fit: Fit,
    // Decoding state.
    next_sample: usize,
    first_picture: bool,
    prev_tid0: Option<PictureData>,
    irap_no_rasl_output: bool,
    report: u32,
    sample_buf: Vec<u8>,
    annex_b: Vec<u8>,
    bitstream: Vec<u8>,
    // Playback clock.
    started: Instant,
    paused_at: Option<Instant>,
    loop_base: i64,
    pub frames: u64,
    pub description: String,
}

/// `HevcPlayer::new` can fail before anything is set up; this says whether the GPU can do it.
pub fn describe_error(e: &str) -> String {
    format!("HEVC auf der GPU: {e}")
}

impl HevcPlayer {
    /// # Safety
    /// `device`/`context` must be the D3D11 device and immediate context the swap chain was
    /// made with.
    pub unsafe fn new(device: &Com, context: &Com, swap_chain: &Com, path: &Path, out_w: u32, out_h: u32, fit: Fit) -> Result<Self, String> {
        let mut track = HevcTrack::open(path)?.ok_or("keine HEVC-Spur")?;
        if track.samples.is_empty() {
            return Err("das Video hat keine Bilder".into());
        }
        let mut parser = Parser::default();
        // Parameter sets from hvcC; samples may repeat them (hev1).
        let mut ps = Vec::new();
        for set in &track.parameter_sets {
            ps.extend_from_slice(&[0, 0, 0, 1]);
            ps.extend_from_slice(set);
        }
        parse_parameter_sets(&mut parser, &ps);
        let mut first = Vec::new();
        track.read_sample(0, &mut first)?;
        let mut annex = Vec::new();
        to_annex_b(&first, track.length_size, &mut annex);
        parse_parameter_sets(&mut parser, &annex);
        let sps = find_sps(&parser).ok_or("keine SPS gefunden")?;
        if sps.chroma_format_idc != 1 {
            return Err("nur 4:2:0 wird unterstützt".into());
        }
        let ten_bit = sps.bit_depth_luma_minus8 > 0;
        let (profile, format) = if ten_bit { (PROFILE_HEVC_MAIN10, DXGI_FORMAT_P010) } else { (PROFILE_HEVC_MAIN, DXGI_FORMAT_NV12) };
        let (width, height) = (u32::from(sps.width()), u32::from(sps.height()));
        let v = sps.visible_rectangle();
        let crop = [v.min.x, v.min.y, v.max.x, v.max.y];
        let dpb = usize::from(sps.max_dec_pic_buffering_minus1[usize::from(sps.max_sub_layers_minus1)]) + 1;
        let reorder = usize::from(sps.max_num_reorder_pics[usize::from(sps.max_sub_layers_minus1)]);
        let slot_count = (dpb + reorder + 4).clamp(8, 32);

        let video_device = device.query(&IID_ID3D11_VIDEO_DEVICE)?;
        let video_context = context.query(&IID_ID3D11_VIDEO_CONTEXT)?;

        // Does the GPU decode this profile into this format?
        let vd = &video_device;
        let mut count = 0u32;
        let n = vd.slot::<unsafe extern "system" fn(*mut c_void) -> u32>(11)(vd.0);
        let mut found = false;
        for i in 0..n {
            let mut g = GUID::default();
            if vd.slot::<unsafe extern "system" fn(*mut c_void, u32, *mut GUID) -> i32>(12)(vd.0, i, &mut g) >= 0 && g == profile {
                found = true;
            }
        }
        if !found {
            return Err(format!("die Grafikkarte kann HEVC {} nicht dekodieren", if ten_bit { "Main10" } else { "Main" }));
        }
        let mut supported: BOOL = 0;
        vd.slot::<unsafe extern "system" fn(*mut c_void, *const GUID, u32, *mut BOOL) -> i32>(13)(vd.0, &profile, format, &mut supported);
        if supported == 0 {
            return Err("Ausgabeformat wird nicht unterstützt".into());
        }
        let desc = DecoderDesc { guid: profile, sample_width: width, sample_height: height, output_format: format };
        check(vd.slot::<unsafe extern "system" fn(*mut c_void, *const DecoderDesc, *mut u32) -> i32>(14)(vd.0, &desc, &mut count), "GetVideoDecoderConfigCount")?;
        let mut config = None;
        for i in 0..count {
            let mut c: DecoderConfig = std::mem::zeroed();
            // For HEVC, ConfigBitstreamRaw 1 is the (only) short slice format; 2 exists for H.264.
            if vd.slot::<unsafe extern "system" fn(*mut c_void, *const DecoderDesc, u32, *mut DecoderConfig) -> i32>(15)(vd.0, &desc, i, &mut c) >= 0
                && (c.bitstream_raw == 1 || c.bitstream_raw == 2)
            {
                config = Some(c);
                break;
            }
        }
        let config = config.ok_or("der Treiber bietet kein DXVA-Kurzformat für HEVC")?;
        let mut decoder = Com::null();
        check(
            vd.slot::<unsafe extern "system" fn(*mut c_void, *const DecoderDesc, *const DecoderConfig, *mut *mut c_void) -> i32>(3)(
                vd.0,
                &desc,
                &config,
                &mut decoder.0,
            ),
            "CreateVideoDecoder",
        )?;

        // One texture array holds every picture of the DPB.
        let align = |v: u32| v.div_ceil(64) * 64;
        let make_textures = |bind: u32| -> Result<Com, String> {
            let td = Texture2dDesc {
                width: align(width),
                height: align(height),
                mip_levels: 1,
                array_size: slot_count as u32,
                format,
                sample_count: 1,
                sample_quality: 0,
                usage: 0,
                bind_flags: bind,
                cpu_access_flags: 0,
                misc_flags: 0,
            };
            let mut t = Com::null();
            check(
                device.slot::<unsafe extern "system" fn(*mut c_void, *const Texture2dDesc, *const c_void, *mut *mut c_void) -> i32>(5)(
                    device.0,
                    &td,
                    std::ptr::null(),
                    &mut t.0,
                ),
                "CreateTexture2D",
            )?;
            Ok(t)
        };
        let textures = make_textures(BIND_DECODER).or_else(|_| make_textures(BIND_DECODER | BIND_SHADER_RESOURCE))?;
        let mut out_views = Vec::with_capacity(slot_count);
        for i in 0..slot_count {
            #[repr(C)]
            struct VdovDesc {
                profile: GUID,
                dimension: u32,
                array_slice: u32,
            }
            let d = VdovDesc { profile, dimension: 1, array_slice: i as u32 };
            let mut view = Com::null();
            check(
                vd.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, *const VdovDesc, *mut *mut c_void) -> i32>(7)(
                    vd.0,
                    textures.0,
                    &d,
                    &mut view.0,
                ),
                "CreateVideoDecoderOutputView",
            )?;
            out_views.push(view);
        }

        let mut player = HevcPlayer {
            track,
            parser,
            video_device,
            video_context,
            decoder,
            _textures: textures,
            out_views,
            in_views: Vec::new(),
            vp_enum: Com::null(),
            vp: Com::null(),
            vp_out: Com::null(),
            slots: vec![Slot { poc: 0, reference: RefKind::None, pending: None }; slot_count],
            width,
            height,
            crop,
            out_size: (out_w, out_h),
            fit,
            next_sample: 0,
            first_picture: true,
            prev_tid0: None,
            irap_no_rasl_output: false,
            report: 0,
            sample_buf: first,
            annex_b: Vec::new(),
            bitstream: Vec::new(),
            started: Instant::now(),
            paused_at: None,
            loop_base: 0,
            frames: 0,
            description: String::new(),
        };
        let secs = player.track.duration as f64 / player.track.timescale as f64;
        player.description = format!(
            "eigener HEVC-Decoder auf der GPU ({}x{}, {}, {:.1} fps, {:.1} s, {} Puffer)",
            crop[2] - crop[0],
            crop[3] - crop[1],
            if ten_bit { "Main10" } else { "Main" },
            player.track.samples.len() as f64 / secs.max(0.001),
            secs,
            slot_count
        );
        player.make_processor(swap_chain)?;
        Ok(player)
    }

    /// The video processor scales and converts into the swap chain's back buffer.
    unsafe fn make_processor(&mut self, swap_chain: &Com) -> Result<(), String> {
        let vd = &self.video_device;
        let content = VpContentDesc {
            input_frame_format: 0,
            input_rate: [30, 1],
            input_width: self.width,
            input_height: self.height,
            output_rate: [60, 1],
            output_width: self.out_size.0,
            output_height: self.out_size.1,
            usage: 0,
        };
        let mut en = Com::null();
        check(vd.slot::<unsafe extern "system" fn(*mut c_void, *const VpContentDesc, *mut *mut c_void) -> i32>(10)(vd.0, &content, &mut en.0), "VideoProcessorEnumerator")?;
        let mut vp = Com::null();
        check(vd.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut *mut c_void) -> i32>(4)(vd.0, en.0, 0, &mut vp.0), "CreateVideoProcessor")?;
        let _ = swap_chain;
        let mut in_views = Vec::with_capacity(self.slots.len());
        for i in 0..self.slots.len() {
            let in_desc: [u32; 4] = [0, 1, 0, i as u32]; // FourCC 0, TEXTURE2D, mip 0, slice i
            let mut v = Com::null();
            check(
                vd.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, *const [u32; 4], *mut *mut c_void) -> i32>(8)(
                    vd.0,
                    self._textures.0,
                    en.0,
                    &in_desc,
                    &mut v.0,
                ),
                "VideoProcessorInputView",
            )?;
            in_views.push(v);
        }
        let vc = &self.video_context;
        // Black bars, BT.709 limited-range input, full-range RGB output, no driver "enhancements".
        let black: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
        vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, BOOL, *const [f32; 4])>(14)(vc.0, vp.0, 0, &black);
        let out_cs: u32 = 0;
        vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, *const u32)>(15)(vc.0, vp.0, &out_cs);
        let in_cs: u32 = 0x4 | 0x10;
        vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *const u32)>(28)(vc.0, vp.0, 0, &in_cs);
        vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, u32, BOOL)>(37)(vc.0, vp.0, 0, 0);
        self.vp_enum = en;
        self.vp = vp;
        self.in_views = in_views;
        self.apply_rects();
        Ok(())
    }

    /// An output view on the swap chain's current back buffer.
    unsafe fn output_view(&self, swap_chain: &Com) -> Result<Com, String> {
        let mut back = Com::null();
        check(
            swap_chain.slot::<unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> i32>(9)(swap_chain.0, 0, &IID_ID3D11_TEXTURE2D, &mut back.0),
            "GetBuffer",
        )?;
        let out_desc: [u32; 4] = [1, 0, 0, 0]; // TEXTURE2D, mip 0
        let mut out = Com::null();
        let vd = &self.video_device;
        check(
            vd.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, *const [u32; 4], *mut *mut c_void) -> i32>(9)(
                vd.0,
                back.0,
                self.vp_enum.0,
                &out_desc,
                &mut out.0,
            ),
            "VideoProcessorOutputView",
        )?;
        Ok(out)
    }

    unsafe fn apply_rects(&self) {
        let [l, t, r, b] = self.crop;
        let (vw, vh) = ((r - l) as f32, (b - t) as f32);
        let (src, dst) = self.fit.layout(vw, vh, self.out_size.0 as f32, self.out_size.1 as f32);
        let src = RECT {
            left: l as i32 + (src[0] * vw).round() as i32,
            top: t as i32 + (src[1] * vh).round() as i32,
            right: l as i32 + (src[2] * vw).round() as i32,
            bottom: t as i32 + (src[3] * vh).round() as i32,
        };
        let dst = RECT { left: dst[0].round() as i32, top: dst[1].round() as i32, right: dst[2].round() as i32, bottom: dst[3].round() as i32 };
        let vc = &self.video_context;
        type SetRect = unsafe extern "system" fn(*mut c_void, *mut c_void, u32, BOOL, *const RECT);
        vc.slot::<SetRect>(30)(vc.0, self.vp.0, 0, 1, &src);
        vc.slot::<SetRect>(31)(vc.0, self.vp.0, 0, 1, &dst);
    }

    pub fn set_fit(&mut self, fit: Fit) {
        self.fit = fit;
        unsafe { self.apply_rects() };
    }

    /// The swap chain was resized: new output view and rectangles.
    ///
    /// # Safety
    /// `swap_chain` must be the player's swap chain, already resized.
    pub unsafe fn resize(&mut self, swap_chain: &Com, w: u32, h: u32) -> Result<(), String> {
        self.out_size = (w, h);
        self.make_processor(swap_chain)
    }

    /// Let go of the back buffer (before the swap chain is resized).
    pub fn release_output(&mut self) {
        self.vp_out = Com::null();
    }

    pub fn video_size(&self) -> (u32, u32) {
        (self.crop[2] - self.crop[0], self.crop[3] - self.crop[1])
    }

    pub fn set_playing(&mut self, on: bool) {
        match (on, self.paused_at) {
            (true, Some(p)) => {
                self.started += p.elapsed();
                self.paused_at = None;
            }
            (false, None) => self.paused_at = Some(Instant::now()),
            _ => {}
        }
    }

    /// Where playback is, in track time units (counting loops).
    fn now(&self) -> i64 {
        let elapsed = self.paused_at.unwrap_or_else(Instant::now).saturating_duration_since(self.started);
        (elapsed.as_secs_f64() * self.track.timescale as f64) as i64
    }

    /// Decode what is needed and show the frame for the current time. Returns whether a new
    /// frame was presented.
    ///
    /// # Safety
    /// `swap_chain` must be the player's swap chain.
    pub unsafe fn tick(&mut self, swap_chain: &Com) -> Result<bool, String> {
        let now = self.now();
        // Decode ahead until a frame for the future exists (B-frames come out of order).
        let mut decoded = 0;
        while decoded < 12 && !self.slots.iter().any(|s| s.pending.is_some_and(|p| p > now)) {
            if !self.slots.iter().any(Slot::free) {
                break;
            }
            self.decode_next()?;
            decoded += 1;
        }
        // Show the newest frame that is due; drop older ones that were late.
        let Some((best, pts)) =
            self.slots.iter().enumerate().filter_map(|(i, s)| s.pending.filter(|&p| p <= now).map(|p| (i, p))).max_by_key(|&(_, p)| p)
        else {
            return Ok(false);
        };
        for s in &mut self.slots {
            if s.pending.is_some_and(|p| p <= pts) {
                s.pending = None;
            }
        }
        self.vp_out = self.output_view(swap_chain)?;
        let vc = &self.video_context;
        let stream = VpStream {
            enable: 1,
            output_index: 0,
            input_frame_or_field: 0,
            past_frames: 0,
            future_frames: 0,
            past_surfaces: std::ptr::null_mut(),
            input_surface: self.in_views[best].0,
            future_surfaces: std::ptr::null_mut(),
            past_surfaces_right: std::ptr::null_mut(),
            input_surface_right: std::ptr::null_mut(),
            future_surfaces_right: std::ptr::null_mut(),
        };
        check(
            vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, u32, u32, *const VpStream) -> i32>(53)(
                vc.0,
                self.vp.0,
                self.vp_out.0,
                0,
                1,
                &stream,
            ),
            "VideoProcessorBlt",
        )?;
        self.vp_out = Com::null();
        let ok = swap_chain.slot::<unsafe extern "system" fn(*mut c_void, u32, u32) -> i32>(8)(swap_chain.0, 0, 0) >= 0;
        self.frames += ok as u64;
        Ok(ok)
    }

    /// Decode the next sample (one picture). At the end, start over for the next loop.
    unsafe fn decode_next(&mut self) -> Result<(), String> {
        if self.next_sample >= self.track.samples.len() {
            self.next_sample = 0;
            self.loop_base += self.track.duration;
            self.first_picture = true;
            self.prev_tid0 = None;
            for s in &mut self.slots {
                s.reference = RefKind::None;
            }
        }
        let i = self.next_sample;
        self.next_sample += 1;
        let pts = self.track.samples[i].pts + self.loop_base;
        let mut sample = std::mem::take(&mut self.sample_buf);
        self.track.read_sample(i, &mut sample)?;
        self.annex_b.clear();
        to_annex_b(&sample, self.track.length_size, &mut self.annex_b);
        self.sample_buf = sample;
        let annex = std::mem::take(&mut self.annex_b);
        let r = self.decode_access_unit(&annex, pts);
        self.annex_b = annex;
        r
    }

    unsafe fn decode_access_unit(&mut self, data: &[u8], pts: i64) -> Result<(), String> {
        // Split into NAL units; keep parameter sets up to date.
        let mut cursor = Cursor::new(data);
        let mut first: Option<Slice> = None;
        let mut slices: Vec<(usize, usize)> = Vec::new();
        while let Ok(nalu) = Nalu::next(&mut cursor) {
            match nalu.header.type_ {
                NaluType::VpsNut => {
                    let _ = self.parser.parse_vps(&nalu);
                }
                NaluType::SpsNut => {
                    let _ = self.parser.parse_sps(&nalu);
                }
                NaluType::PpsNut => {
                    let _ = self.parser.parse_pps(&nalu);
                }
                t if (t as u32) < 32 && nalu.header.nuh_layer_id == 0 => {
                    // `offset` is relative to the NAL's own start code: make it absolute.
                    let at = nalu.as_ref().as_ptr() as usize - data.as_ptr() as usize;
                    slices.push((at, nalu.size));
                    if first.is_none() {
                        let slice = self.parser.parse_slice_header(nalu).map_err(|e| format!("Slice-Header: {e}"))?;
                        if slice.header.first_slice_segment_in_pic_flag {
                            first = Some(slice);
                        } else {
                            slices.clear();
                        }
                    }
                }
                _ => {}
            }
        }
        let Some(slice) = first else { return Ok(()) };
        let pps = self.parser.get_pps(slice.header.pic_parameter_set_id).ok_or("PPS fehlt")?.clone();
        let sps = pps.sps.clone();
        let max_lsb = 1i32 << (sps.log2_max_pic_order_cnt_lsb_minus4 + 4);
        let pic = PictureData::new_from_slice(&slice, self.first_picture, false, self.prev_tid0.as_ref(), max_lsb);
        self.first_picture = false;
        let kind = slice.nalu.header.type_;
        if kind.is_irap() {
            self.irap_no_rasl_output = pic.no_rasl_output_flag;
        } else if kind.is_rasl() && self.irap_no_rasl_output {
            return Ok(()); // leading picture whose references are not in the stream
        }
        if pic.valid_for_prev_tid0_pic {
            self.prev_tid0 = Some(pic.clone());
        }

        // Reference picture set (8.3.2): which DPB pictures this picture may use or keep.
        let poc = pic.pic_order_cnt_val;
        if kind.is_irap() && pic.no_rasl_output_flag {
            for s in &mut self.slots {
                s.reference = RefKind::None;
            }
        }
        let (mut st_before, mut st_after, mut st_foll, mut lt_curr, mut lt_foll) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let hdr = &slice.header;
        if !kind.is_idr() {
            let rps = if hdr.curr_rps_idx == sps.num_short_term_ref_pic_sets {
                &hdr.short_term_ref_pic_set
            } else {
                &sps.short_term_ref_pic_set[usize::from(hdr.curr_rps_idx)]
            };
            for i in 0..usize::from(rps.num_negative_pics) {
                let p = poc + rps.delta_poc_s0[i];
                if rps.used_by_curr_pic_s0[i] { st_before.push(p) } else { st_foll.push(p) }
            }
            for i in 0..usize::from(rps.num_positive_pics) {
                let p = poc + rps.delta_poc_s1[i];
                if rps.used_by_curr_pic_s1[i] { st_after.push(p) } else { st_foll.push(p) }
            }
            for i in 0..usize::from(hdr.num_long_term_sps + hdr.num_long_term_pics) {
                let mut p = hdr.poc_lsb_lt[i] as i32;
                let msb = hdr.delta_poc_msb_present_flag[i];
                if msb {
                    p += poc - hdr.delta_poc_msb_cycle_lt[i] as i32 * max_lsb - (poc & (max_lsb - 1));
                }
                if hdr.used_by_curr_pic_lt[i] { lt_curr.push((p, msb)) } else { lt_foll.push((p, msb)) }
            }
        }
        let find_lt = |slots: &[Slot], (p, msb): (i32, bool)| {
            slots.iter().position(|s| s.reference != RefKind::None && if msb { s.poc == p } else { s.poc & (max_lsb - 1) == p })
        };
        let lt_curr_idx: Vec<Option<usize>> = lt_curr.iter().map(|&x| find_lt(&self.slots, x)).collect();
        let lt_foll_idx: Vec<Option<usize>> = lt_foll.iter().map(|&x| find_lt(&self.slots, x)).collect();
        for i in lt_curr_idx.iter().chain(&lt_foll_idx).flatten() {
            self.slots[*i].reference = RefKind::Long;
        }
        let find_st = |slots: &[Slot], p: i32| slots.iter().position(|s| s.reference == RefKind::Short && s.poc == p);
        let before_idx: Vec<Option<usize>> = st_before.iter().map(|&p| find_st(&self.slots, p)).collect();
        let after_idx: Vec<Option<usize>> = st_after.iter().map(|&p| find_st(&self.slots, p)).collect();
        let foll_idx: Vec<Option<usize>> = st_foll.iter().map(|&p| find_st(&self.slots, p)).collect();
        let keep: Vec<usize> = before_idx.iter().chain(&after_idx).chain(&foll_idx).chain(&lt_curr_idx).chain(&lt_foll_idx).flatten().copied().collect();
        for (i, s) in self.slots.iter_mut().enumerate() {
            if !keep.contains(&i) {
                s.reference = RefKind::None;
            }
        }

        let Some(cur) = self.slots.iter().position(Slot::free) else {
            return Err("kein freier Bildpuffer".into());
        };

        // Picture parameters.
        let refs: Vec<usize> = (0..self.slots.len()).filter(|&i| self.slots[i].reference != RefKind::None).take(15).collect();
        let mut pp = pic_params(&sps, &pps, &slice, &pic);
        pp.curr_pic = cur as u8;
        pp.ref_pic_list = [0xFF; 15];
        for (k, &i) in refs.iter().enumerate() {
            pp.ref_pic_list[k] = i as u8 | if self.slots[i].reference == RefKind::Long { 0x80 } else { 0 };
            pp.pic_order_cnt_val_list[k] = self.slots[i].poc;
        }
        let index_of = |slot: Option<usize>| slot.and_then(|i| refs.iter().position(|&r| r == i)).map_or(0xFF, |k| k as u8);
        pp.ref_pic_set_st_curr_before = [0xFF; 8];
        pp.ref_pic_set_st_curr_after = [0xFF; 8];
        pp.ref_pic_set_lt_curr = [0xFF; 8];
        for (k, s) in before_idx.iter().take(8).enumerate() {
            pp.ref_pic_set_st_curr_before[k] = index_of(*s);
        }
        for (k, s) in after_idx.iter().take(8).enumerate() {
            pp.ref_pic_set_st_curr_after[k] = index_of(*s);
        }
        for (k, s) in lt_curr_idx.iter().take(8).enumerate() {
            pp.ref_pic_set_lt_curr[k] = index_of(*s);
        }
        self.report = self.report.wrapping_add(1).max(1);
        pp.status_report_feedback_number = self.report;

        // Bitstream: every slice NAL with a 3-byte start code; slice control entries.
        self.bitstream.clear();
        let mut control = Vec::with_capacity(slices.len() * SLICE_SHORT_SIZE);
        let mut last_size_at = 0;
        for &(offset, size) in &slices {
            let location = self.bitstream.len() as u32;
            self.bitstream.extend_from_slice(&[0, 0, 1]);
            self.bitstream.extend_from_slice(&data[offset..offset + size]);
            last_size_at = control.len() + 4;
            control.extend_from_slice(&location.to_le_bytes());
            control.extend_from_slice(&(size as u32 + 3).to_le_bytes());
            control.extend_from_slice(&0u16.to_le_bytes());
        }
        let padding = (128 - self.bitstream.len() % 128) % 128;
        self.bitstream.extend(std::iter::repeat_n(0u8, padding));
        let last = u32::from_le_bytes(control[last_size_at..last_size_at + 4].try_into().unwrap()) + padding as u32;
        control[last_size_at..last_size_at + 4].copy_from_slice(&last.to_le_bytes());

        let qm = scaling_matrix(&sps, &pps);
        self.submit(cur, &pp, qm.as_ref(), &control, slices.len() as u32)?;

        let out = pic.pic_output_flag;
        let s = &mut self.slots[cur];
        s.poc = poc;
        s.reference = RefKind::Short;
        s.pending = out.then_some(pts);
        Ok(())
    }

    unsafe fn submit(&mut self, cur: usize, pp: &PicParamsHevc, qm: Option<&QmatrixHevc>, control: &[u8], slices: u32) -> Result<(), String> {
        let vc = &self.video_context;
        let dec = self.decoder.0;
        // The GPU may still be busy with the surface.
        let mut tries = 0;
        loop {
            let hr = vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, u32, *const c_void) -> i32>(9)(
                vc.0,
                dec,
                self.out_views[cur].0,
                0,
                std::ptr::null(),
            );
            if hr == E_PENDING || hr == DXGI_ERROR_WAS_STILL_DRAWING {
                tries += 1;
                if tries > 200 {
                    return Err("Decoder antwortet nicht".into());
                }
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            check(hr, "DecoderBeginFrame")?;
            break;
        }
        let mut descs: Vec<DecoderBufferDesc> = Vec::with_capacity(4);
        let mut put = |kind: u32, bytes: &[u8], mbs: u32| -> Result<(), String> {
            let mut size = 0u32;
            let mut ptr: *mut c_void = std::ptr::null_mut();
            check(
                vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut u32, *mut *mut c_void) -> i32>(7)(vc.0, dec, kind, &mut size, &mut ptr),
                "GetDecoderBuffer",
            )?;
            if (size as usize) < bytes.len() {
                vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, u32) -> i32>(8)(vc.0, dec, kind);
                return Err("Decoder-Puffer zu klein".into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
            vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, u32) -> i32>(8)(vc.0, dec, kind);
            descs.push(DecoderBufferDesc {
                buffer_type: kind,
                buffer_index: 0,
                data_offset: 0,
                data_size: bytes.len() as u32,
                first_mb_address: 0,
                num_mbs_in_buffer: mbs,
                width: 0,
                height: 0,
                stride: 0,
                reserved_bits: 0,
                iv: std::ptr::null_mut(),
                iv_size: 0,
                partial_encryption: 0,
                encrypted_block_info: [0; 3],
            });
            Ok(())
        };
        let as_bytes = |p: *const u8, n: usize| std::slice::from_raw_parts(p, n);
        let result = (|| {
            put(BUFFER_PICTURE_PARAMETERS, as_bytes(pp as *const _ as *const u8, std::mem::size_of::<PicParamsHevc>()), 0)?;
            if let Some(q) = qm {
                put(BUFFER_INVERSE_QUANTIZATION_MATRIX, as_bytes(q as *const _ as *const u8, std::mem::size_of::<QmatrixHevc>()), 0)?;
            }
            put(BUFFER_SLICE_CONTROL, control, slices)?;
            put(BUFFER_BITSTREAM, &self.bitstream, slices)
        })();
        if result.is_ok() {
            let hr = vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *const DecoderBufferDesc) -> i32>(11)(
                vc.0,
                dec,
                descs.len() as u32,
                descs.as_ptr(),
            );
            vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32>(10)(vc.0, dec);
            check(hr, "SubmitDecoderBuffers")
        } else {
            vc.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32>(10)(vc.0, dec);
            result
        }
    }
}

fn parse_parameter_sets(parser: &mut Parser, data: &[u8]) {
    let mut cursor = Cursor::new(data);
    while let Ok(nalu) = Nalu::next(&mut cursor) {
        match nalu.header.type_ {
            NaluType::VpsNut => drop(parser.parse_vps(&nalu)),
            NaluType::SpsNut => drop(parser.parse_sps(&nalu)),
            NaluType::PpsNut => drop(parser.parse_pps(&nalu)),
            _ => {}
        }
    }
}

fn find_sps(parser: &Parser) -> Option<std::rc::Rc<Sps>> {
    (0..16u8).find_map(|i| parser.get_sps(i).cloned())
}

/// DXVA_PicParams_HEVC from the parameter sets and the first slice (all but the references).
fn pic_params(sps: &Sps, pps: &Pps, slice: &Slice, pic: &PictureData) -> PicParamsHevc {
    let hdr = &slice.header;
    let kind = slice.nalu.header.type_;
    let min_cb = 1u32 << (sps.log2_min_luma_coding_block_size_minus3 + 3);
    let sub = usize::from(sps.max_sub_layers_minus1);
    let b = |v: bool, shift: u32| (v as u32) << shift;
    let format = (sps.chroma_format_idc as u16 & 3)
        | (sps.separate_colour_plane_flag as u16) << 2
        | (sps.bit_depth_luma_minus8 as u16 & 7) << 3
        | (sps.bit_depth_chroma_minus8 as u16 & 7) << 6
        | (sps.log2_max_pic_order_cnt_lsb_minus4 as u16 & 15) << 9;
    let tools = b(sps.scaling_list_enabled_flag, 0)
        | b(sps.amp_enabled_flag, 1)
        | b(sps.sample_adaptive_offset_enabled_flag, 2)
        | b(sps.pcm_enabled_flag, 3)
        | (u32::from(sps.pcm_sample_bit_depth_luma_minus1) & 15) << 4
        | (u32::from(sps.pcm_sample_bit_depth_chroma_minus1) & 15) << 8
        | (u32::from(sps.log2_min_pcm_luma_coding_block_size_minus3) & 3) << 12
        | (u32::from(sps.log2_diff_max_min_pcm_luma_coding_block_size) & 3) << 14
        | b(sps.pcm_loop_filter_disabled_flag, 16)
        | b(sps.long_term_ref_pics_present_flag, 17)
        | b(sps.temporal_mvp_enabled_flag, 18)
        | b(sps.strong_intra_smoothing_enabled_flag, 19)
        | b(pps.dependent_slice_segments_enabled_flag, 20)
        | b(pps.output_flag_present_flag, 21)
        | (u32::from(pps.num_extra_slice_header_bits) & 7) << 22
        | b(pps.sign_data_hiding_enabled_flag, 25)
        | b(pps.cabac_init_present_flag, 26);
    let irap = kind.is_irap();
    let props = b(pps.constrained_intra_pred_flag, 0)
        | b(pps.transform_skip_enabled_flag, 1)
        | b(pps.cu_qp_delta_enabled_flag, 2)
        | b(pps.slice_chroma_qp_offsets_present_flag, 3)
        | b(pps.weighted_pred_flag, 4)
        | b(pps.weighted_bipred_flag, 5)
        | b(pps.transquant_bypass_enabled_flag, 6)
        | b(pps.tiles_enabled_flag, 7)
        | b(pps.entropy_coding_sync_enabled_flag, 8)
        | b(pps.uniform_spacing_flag, 9)
        | b(!pps.tiles_enabled_flag || pps.loop_filter_across_tiles_enabled_flag, 10)
        | b(pps.loop_filter_across_slices_enabled_flag, 11)
        | b(pps.deblocking_filter_override_enabled_flag, 12)
        | b(pps.deblocking_filter_disabled_flag, 13)
        | b(pps.lists_modification_present_flag, 14)
        | b(pps.slice_segment_header_extension_present_flag, 15)
        | b(irap, 16)
        | b(kind.is_idr(), 17)
        | b(irap, 18);
    let mut columns = [0u16; 19];
    let mut rows = [0u16; 21];
    if pps.tiles_enabled_flag && !pps.uniform_spacing_flag {
        for (d, s) in columns.iter_mut().zip(pps.column_width_minus1.iter()) {
            *d = *s as u16;
        }
        for (d, s) in rows.iter_mut().zip(pps.row_height_minus1.iter()) {
            *d = *s as u16;
        }
    }
    // A slice-coded RPS predicted from an SPS set: NumDeltaPocs of that set.
    let st = &hdr.short_term_ref_pic_set;
    let ref_deltas = if !hdr.short_term_ref_pic_set_sps_flag && st.inter_ref_pic_set_prediction_flag {
        let idx = usize::from(sps.num_short_term_ref_pic_sets).saturating_sub(usize::from(st.delta_idx_minus1) + 1);
        sps.short_term_ref_pic_set.get(idx).map_or(0, |r| r.num_delta_pocs)
    } else {
        0
    };
    PicParamsHevc {
        pic_width_in_min_cbs_y: (u32::from(sps.pic_width_in_luma_samples) / min_cb) as u16,
        pic_height_in_min_cbs_y: (u32::from(sps.pic_height_in_luma_samples) / min_cb) as u16,
        format_and_sequence_info_flags: format,
        curr_pic: 0,
        sps_max_dec_pic_buffering_minus1: sps.max_dec_pic_buffering_minus1[sub],
        log2_min_luma_coding_block_size_minus3: sps.log2_min_luma_coding_block_size_minus3,
        log2_diff_max_min_luma_coding_block_size: sps.log2_diff_max_min_luma_coding_block_size,
        log2_min_transform_block_size_minus2: sps.log2_min_luma_transform_block_size_minus2,
        log2_diff_max_min_transform_block_size: sps.log2_diff_max_min_luma_transform_block_size,
        max_transform_hierarchy_depth_inter: sps.max_transform_hierarchy_depth_inter,
        max_transform_hierarchy_depth_intra: sps.max_transform_hierarchy_depth_intra,
        num_short_term_ref_pic_sets: sps.num_short_term_ref_pic_sets,
        num_long_term_ref_pics_sps: sps.num_long_term_ref_pics_sps,
        num_ref_idx_l0_default_active_minus1: pps.num_ref_idx_l0_default_active_minus1,
        num_ref_idx_l1_default_active_minus1: pps.num_ref_idx_l1_default_active_minus1,
        init_qp_minus26: pps.init_qp_minus26,
        uc_num_delta_pocs_of_ref_rps_idx: ref_deltas as u8,
        w_num_bits_for_short_term_rps_in_slice: if hdr.short_term_ref_pic_set_sps_flag { 0 } else { hdr.st_rps_bits as u16 },
        reserved_bits2: 0,
        coding_param_tool_flags: tools,
        coding_setting_picture_property_flags: props,
        pps_cb_qp_offset: pps.cb_qp_offset,
        pps_cr_qp_offset: pps.cr_qp_offset,
        num_tile_columns_minus1: if pps.tiles_enabled_flag { pps.num_tile_columns_minus1 } else { 0 },
        num_tile_rows_minus1: if pps.tiles_enabled_flag { pps.num_tile_rows_minus1 } else { 0 },
        column_width_minus1: columns,
        row_height_minus1: rows,
        diff_cu_qp_delta_depth: pps.diff_cu_qp_delta_depth,
        pps_beta_offset_div2: pps.beta_offset_div2,
        pps_tc_offset_div2: pps.tc_offset_div2,
        log2_parallel_merge_level_minus2: pps.log2_parallel_merge_level_minus2,
        curr_pic_order_cnt_val: pic.pic_order_cnt_val,
        ref_pic_list: [0xFF; 15],
        reserved_bits5: 0,
        pic_order_cnt_val_list: [0; 15],
        ref_pic_set_st_curr_before: [0xFF; 8],
        ref_pic_set_st_curr_after: [0xFF; 8],
        ref_pic_set_lt_curr: [0xFF; 8],
        reserved_bits6: 0,
        reserved_bits7: 0,
        status_report_feedback_number: 0,
    }
}

/// DXVA_Qmatrix_HEVC, if scaling lists are on. cros-codecs keeps the lists in coded
/// (up-right diagonal) order, which is what DXVA wants.
fn scaling_matrix(sps: &Sps, pps: &Pps) -> Option<QmatrixHevc> {
    if !sps.scaling_list_enabled_flag {
        return None;
    }
    let lists = if pps.scaling_list_data_present_flag || !sps.scaling_list_data_present_flag { &pps.scaling_list } else { &sps.scaling_list };
    Some(QmatrixHevc {
        lists0: lists.scaling_list_4x4,
        lists1: lists.scaling_list_8x8,
        lists2: lists.scaling_list_16x16,
        lists3: [lists.scaling_list_32x32[0], lists.scaling_list_32x32[3]],
        dc_size_id2: lists.scaling_list_dc_coef_minus8_16x16.map(|v| (v + 8) as u8),
        dc_size_id3: [(lists.scaling_list_dc_coef_minus8_32x32[0] + 8) as u8, (lists.scaling_list_dc_coef_minus8_32x32[3] + 8) as u8],
    })
}
