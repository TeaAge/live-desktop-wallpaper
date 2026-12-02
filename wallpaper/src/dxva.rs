//! Our own H.264 and HEVC (H.265) player on the GPU's hardware decoder, through the D3D11
//! video API (DXVA), like Chromium does it. No Windows codec extension is needed, and the
//! Media Foundation pipeline (with its extra threads and copies) is skipped.
//!
//! The host's part: read samples from the MP4 ([`crate::mp4`]), parse parameter sets and
//! slice headers with the ChromeOS parsers (`cros-codecs`), compute picture order counts, keep
//! the decoded picture buffer and its reference marking (H.264 8.2.5, H.265 8.3.2), and hand
//! each picture's parameters plus the raw slices to the GPU ("short slice" format: the GPU
//! parses the slice data itself). Decoded frames are scaled and converted to RGB by the GPU's
//! video processor straight into the target; nothing is copied through the CPU.

use std::ffi::c_void;
use std::io::Cursor;
use std::path::Path;
use std::time::{Duration, Instant};

use cros_codecs::codec::h264::parser as avc;
use cros_codecs::codec::h265::parser::{Nalu, NaluType, Parser, Pps, Slice, Sps};
use cros_codecs::codec::h265::picture::PictureData;

use crate::com::{check, guid, Com};
use crate::gpu::{Gpu, Target, Texture2dDesc};
use crate::mp4::{to_annex_b, Codec, VideoTrack};
use crate::vcall;
use crate::video::Fit;
use crate::win32::*;

const IID_ID3D11_VIDEO_DEVICE: GUID = guid(0x10ec4d5b, 0x975a, 0x4689, [0xb9, 0xe4, 0xd0, 0xaa, 0xc3, 0x0f, 0xe3, 0x33]);
const IID_ID3D11_VIDEO_CONTEXT: GUID = guid(0x61f21c45, 0x3c0e, 0x4a74, [0x9c, 0xea, 0x67, 0x10, 0x0d, 0x9a, 0xd5, 0xe4]);
const PROFILE_HEVC_MAIN: GUID = guid(0x5b11d51b, 0x2f4c, 0x4452, [0xbc, 0xc3, 0x09, 0xf2, 0xa1, 0x16, 0x0c, 0xc0]);
const PROFILE_HEVC_MAIN10: GUID = guid(0x107af0e0, 0xef1a, 0x4d19, [0xab, 0xa8, 0x67, 0xa1, 0x63, 0x07, 0x3d, 0x13]);
const PROFILE_H264_VLD_NOFGT: GUID = guid(0x1b81be68, 0xa0c7, 0x11d3, [0xb9, 0x84, 0x00, 0xc0, 0x4f, 0x2e, 0x73, 0xc5]);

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

/// DXVA_PicParams_H264 (1040 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct PicParamsH264 {
    frame_width_in_mbs_minus1: u16,
    frame_height_in_mbs_minus1: u16,
    curr_pic: u8,
    num_ref_frames: u8,
    bit_fields: u16,
    bit_depth_luma_minus8: u8,
    bit_depth_chroma_minus8: u8,
    reserved16: u16,
    status_report_feedback_number: u32,
    ref_frame_list: [u8; 16],
    curr_field_order_cnt: [i32; 2],
    field_order_cnt_list: [[i32; 2]; 16],
    pic_init_qs_minus26: i8,
    chroma_qp_index_offset: i8,
    second_chroma_qp_index_offset: i8,
    continuation_flag: u8,
    pic_init_qp_minus26: i8,
    num_ref_idx_l0_active_minus1: u8,
    num_ref_idx_l1_active_minus1: u8,
    reserved8a: u8,
    frame_num_list: [u16; 16],
    used_for_reference_flags: u32,
    non_existing_frame_flags: u16,
    frame_num: u16,
    log2_max_frame_num_minus4: u8,
    pic_order_cnt_type: u8,
    log2_max_pic_order_cnt_lsb_minus4: u8,
    delta_pic_order_always_zero_flag: u8,
    direct_8x8_inference_flag: u8,
    entropy_coding_mode_flag: u8,
    pic_order_present_flag: u8,
    num_slice_groups_minus1: u8,
    slice_group_map_type: u8,
    deblocking_filter_control_present_flag: u8,
    redundant_pic_cnt_present_flag: u8,
    reserved8b: u8,
    slice_group_change_rate_minus1: u16,
    slice_group_map: [u8; 810],
}
const _: () = assert!(std::mem::size_of::<PicParamsH264>() == 1040);

/// DXVA_Qmatrix_H264: six 4x4 and two 8x8 lists in coded (zig-zag) order.
#[repr(C)]
struct QmatrixH264 {
    lists4x4: [[u8; 16]; 6],
    lists8x8: [[u8; 64]; 2],
}
const _: () = assert!(std::mem::size_of::<QmatrixH264>() == 224);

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
    /// On screen now (kept for redraws).
    showing: bool,
    // H.264
    frame_num: u32,
    long_idx: u32,
    bottom_poc: i32,
}

impl Slot {
    const EMPTY: Slot = Slot { poc: 0, reference: RefKind::None, pending: None, showing: false, frame_num: 0, long_idx: 0, bottom_poc: 0 };

    fn free(&self) -> bool {
        self.reference == RefKind::None && self.pending.is_none() && !self.showing
    }
}

struct Proc {
    size: (u32, u32),
    en: Com,
    vp: Com,
    in_views: Vec<Com>,
}

struct HevcState {
    parser: Parser,
    first_picture: bool,
    prev_tid0: Option<PictureData>,
    irap_no_rasl_output: bool,
}

#[derive(Default)]
struct H264State {
    parser: avc::Parser,
    prev_ref_poc_msb: i32,
    prev_ref_poc_lsb: i32,
    prev_frame_num: u32,
    prev_frame_num_offset: u32,
    /// MaxLongTermFrameIdx (None = no long-term frame indices).
    max_long: Option<u32>,
}

enum CodecState {
    Hevc(Box<HevcState>),
    H264(Box<H264State>),
}

pub struct DxvaPlayer {
    track: VideoTrack,
    codec: CodecState,
    video_device: Com,
    video_context: Com,
    decoder: Com,
    textures: Com,
    out_views: Vec<Com>,
    /// One video processor per output size (monitors of different sizes share the decoder).
    procs: Vec<Proc>,
    slots: Vec<Slot>,
    width: u32,
    height: u32,
    /// Visible part of the decoded picture (cropping): left, top, right, bottom.
    crop: [u32; 4],
    fit: Fit,
    // Decoding state.
    next_sample: usize,
    report: u32,
    sample_buf: Vec<u8>,
    annex_b: Vec<u8>,
    bitstream: Vec<u8>,
    // Playback clock.
    started: Instant,
    paused_at: Option<Instant>,
    loop_base: i64,
    /// For each sample (decode order): the earliest presentation time from it to the end.
    /// Frames come out of the decoder in another order than they are shown (B-frames).
    earliest_from: Vec<i64>,
    pub frames: u64,
    pub description: String,
}

/// What can go wrong before anything plays, phrased for the tooltip.
pub fn describe_error(e: &str) -> String {
    format!("Video auf der GPU: {e}")
}

impl DxvaPlayer {
    /// Our own decoder for an H.264 or HEVC MP4. `Ok(None)`: not such a file.
    ///
    /// # Safety
    /// COM must be initialized; `gpu` must have video support.
    pub unsafe fn open(gpu: &Gpu, path: &Path, out_w: u32, out_h: u32, fit: Fit) -> Result<Option<Self>, String> {
        let Some(mut track) = VideoTrack::open(path)? else { return Ok(None) };
        if track.samples.is_empty() {
            return Err("das Video hat keine Bilder".into());
        }
        let mut first = Vec::new();
        track.read_sample(0, &mut first)?;
        let mut annex = Vec::new();
        to_annex_b(&first, track.length_size, &mut annex);
        let mut ps = Vec::new();
        for set in &track.parameter_sets {
            ps.extend_from_slice(&[0, 0, 0, 1]);
            ps.extend_from_slice(set);
        }
        ps.extend_from_slice(&annex);

        // Parameter sets: profile, size, cropping, buffer count.
        let (codec, profile, format, width, height, crop, slot_count, label, align);
        match track.codec {
            Codec::Hevc => {
                let mut parser = Parser::default();
                parse_parameter_sets(&mut parser, &ps);
                let sps = find_sps(&parser).ok_or("keine SPS gefunden")?;
                if sps.chroma_format_idc != 1 {
                    return Err("nur 4:2:0 wird unterstützt".into());
                }
                let ten_bit = sps.bit_depth_luma_minus8 > 0;
                (profile, format) = if ten_bit { (PROFILE_HEVC_MAIN10, DXGI_FORMAT_P010) } else { (PROFILE_HEVC_MAIN, DXGI_FORMAT_NV12) };
                (width, height) = (u32::from(sps.width()), u32::from(sps.height()));
                let v = sps.visible_rectangle();
                crop = [v.min.x, v.min.y, v.max.x, v.max.y];
                let sub = usize::from(sps.max_sub_layers_minus1);
                let dpb = usize::from(sps.max_dec_pic_buffering_minus1[sub]) + 1;
                let reorder = usize::from(sps.max_num_reorder_pics[sub]);
                slot_count = (dpb + reorder + 4).clamp(8, 32);
                label = if ten_bit { "HEVC Main10" } else { "HEVC Main" };
                align = 64;
                codec = CodecState::Hevc(Box::new(HevcState { parser, first_picture: true, prev_tid0: None, irap_no_rasl_output: false }));
            }
            Codec::H264 => {
                let mut st = H264State::default();
                parse_avc_parameter_sets(&mut st.parser, &ps);
                let sps = (0..32u8).find_map(|i| st.parser.get_sps(i).cloned()).ok_or("keine SPS gefunden")?;
                if sps.chroma_format_idc != 1 || sps.bit_depth_luma_minus8 != 0 {
                    return Err("nur 8 Bit 4:2:0 wird unterstützt".into());
                }
                if !sps.frame_mbs_only_flag {
                    return Err("Zeilensprung (interlaced) wird nicht unterstützt".into());
                }
                profile = PROFILE_H264_VLD_NOFGT;
                format = DXGI_FORMAT_NV12;
                (width, height) = (sps.width(), sps.height());
                let v = sps.visible_rectangle();
                crop = [v.min.x, v.min.y, v.max.x, v.max.y];
                let reorder = if sps.vui_parameters_present_flag && sps.vui_parameters.bitstream_restriction_flag {
                    sps.vui_parameters.max_num_reorder_frames as usize
                } else {
                    sps.max_dpb_frames()
                };
                slot_count = (sps.max_num_ref_frames as usize + reorder + 4).clamp(8, 32);
                label = "H.264";
                align = 16;
                codec = CodecState::H264(Box::new(st));
            }
        }

        let video_device = gpu.device.query(&IID_ID3D11_VIDEO_DEVICE)?;
        let video_context = gpu.context.query(&IID_ID3D11_VIDEO_CONTEXT)?;
        let vd = &video_device;
        let n = vcall!(vd, 11, fn() -> u32);
        let found = (0..n).any(|i| {
            let mut g = GUID::default();
            vcall!(vd, 12, fn(u32, *mut GUID) -> i32, i, &mut g) >= 0 && g == profile
        });
        if !found {
            return Err(format!("die Grafikkarte kann {label} nicht dekodieren"));
        }
        let mut supported: BOOL = 0;
        vcall!(vd, 13, fn(*const GUID, u32, *mut BOOL) -> i32, &profile, format, &mut supported);
        if supported == 0 {
            return Err("Ausgabeformat wird nicht unterstützt".into());
        }
        let desc = DecoderDesc { guid: profile, sample_width: width, sample_height: height, output_format: format };
        let mut count = 0u32;
        check(vcall!(vd, 14, fn(*const DecoderDesc, *mut u32) -> i32, &desc, &mut count), "GetVideoDecoderConfigCount")?;
        // The short slice format: ConfigBitstreamRaw 1 for HEVC (its only one), 2 for H.264.
        let want = if track.codec == Codec::Hevc { [1, 2] } else { [2, 2] };
        let mut config = None;
        for i in 0..count {
            let mut c: DecoderConfig = std::mem::zeroed();
            if vcall!(vd, 15, fn(*const DecoderDesc, u32, *mut DecoderConfig) -> i32, &desc, i, &mut c) >= 0 && want.contains(&c.bitstream_raw) {
                config = Some(c);
                break;
            }
        }
        let config = config.ok_or(format!("der Treiber bietet kein DXVA-Kurzformat für {label}"))?;
        let mut decoder = Com::null();
        check(vcall!(vd, 3, fn(*const DecoderDesc, *const DecoderConfig, *mut *mut c_void) -> i32, &desc, &config, &mut decoder.0), "CreateVideoDecoder")?;

        // One texture array holds every picture of the DPB.
        let al = |v: u32| v.div_ceil(align) * align;
        let make_textures = |bind: u32| -> Result<Com, String> {
            let td = Texture2dDesc {
                width: al(width),
                height: al(height),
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
            check(vcall!(gpu.device, 5, fn(*const Texture2dDesc, *const c_void, *mut *mut c_void) -> i32, &td, std::ptr::null(), &mut t.0), "CreateTexture2D")?;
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
            check(vcall!(vd, 7, fn(*mut c_void, *const VdovDesc, *mut *mut c_void) -> i32, textures.0, &d, &mut view.0), "CreateVideoDecoderOutputView")?;
            out_views.push(view);
        }

        let mut player = DxvaPlayer {
            track,
            codec,
            video_device,
            video_context,
            decoder,
            textures,
            out_views,
            procs: Vec::new(),
            slots: vec![Slot::EMPTY; slot_count],
            width,
            height,
            crop,
            fit,
            next_sample: 0,
            report: 0,
            sample_buf: first,
            annex_b: Vec::new(),
            bitstream: Vec::new(),
            started: Instant::now(),
            paused_at: None,
            loop_base: 0,
            earliest_from: Vec::new(),
            frames: 0,
            description: String::new(),
        };
        let mut earliest = i64::MAX;
        player.earliest_from = player.track.samples.iter().rev().map(|s| {
            earliest = earliest.min(s.pts);
            earliest
        }).collect();
        player.earliest_from.reverse();
        let secs = player.track.duration as f64 / player.track.timescale as f64;
        player.description = format!(
            "eigener Decoder auf der GPU ({label}, {}x{}, {:.1} fps, {:.1} s, {} Puffer)",
            crop[2] - crop[0],
            crop[3] - crop[1],
            player.track.samples.len() as f64 / secs.max(0.001),
            secs,
            slot_count
        );
        let p = player.make_processor((out_w, out_h))?;
        player.procs.push(p);
        Ok(Some(player))
    }

    /// A video processor that scales and converts into targets of `size`.
    unsafe fn make_processor(&self, size: (u32, u32)) -> Result<Proc, String> {
        let vd = &self.video_device;
        let content = VpContentDesc {
            input_frame_format: 0,
            input_rate: [30, 1],
            input_width: self.width,
            input_height: self.height,
            output_rate: [60, 1],
            output_width: size.0.max(1),
            output_height: size.1.max(1),
            usage: 0,
        };
        let mut en = Com::null();
        check(vcall!(vd, 10, fn(*const VpContentDesc, *mut *mut c_void) -> i32, &content, &mut en.0), "VideoProcessorEnumerator")?;
        let mut vp = Com::null();
        check(vcall!(vd, 4, fn(*mut c_void, u32, *mut *mut c_void) -> i32, en.0, 0, &mut vp.0), "CreateVideoProcessor")?;
        let mut in_views = Vec::with_capacity(self.slots.len());
        for i in 0..self.slots.len() {
            let in_desc: [u32; 4] = [0, 1, 0, i as u32]; // FourCC 0, TEXTURE2D, mip 0, slice i
            let mut v = Com::null();
            check(vcall!(vd, 8, fn(*mut c_void, *mut c_void, *const [u32; 4], *mut *mut c_void) -> i32, self.textures.0, en.0, &in_desc, &mut v.0), "VideoProcessorInputView")?;
            in_views.push(v);
        }
        let vc = &self.video_context;
        // Black bars, BT.709 limited-range input, full-range RGB output, no driver "enhancements".
        let black: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
        vcall!(vc, 14, fn(*mut c_void, BOOL, *const [f32; 4]), vp.0, 0, &black);
        let out_cs: u32 = 0;
        vcall!(vc, 15, fn(*mut c_void, *const u32), vp.0, &out_cs);
        let in_cs: u32 = 0x4 | 0x10;
        vcall!(vc, 28, fn(*mut c_void, u32, *const u32), vp.0, 0, &in_cs);
        vcall!(vc, 37, fn(*mut c_void, u32, BOOL), vp.0, 0, 0);
        let p = Proc { size, en, vp, in_views };
        self.apply_rects(&p);
        Ok(p)
    }

    unsafe fn apply_rects(&self, p: &Proc) {
        let [l, t, r, b] = self.crop;
        let (vw, vh) = ((r - l) as f32, (b - t) as f32);
        let (src, dst) = self.fit.layout(vw, vh, p.size.0 as f32, p.size.1 as f32);
        let src = RECT {
            left: l as i32 + (src[0] * vw).round() as i32,
            top: t as i32 + (src[1] * vh).round() as i32,
            right: l as i32 + (src[2] * vw).round() as i32,
            bottom: t as i32 + (src[3] * vh).round() as i32,
        };
        let dst = RECT { left: dst[0].round() as i32, top: dst[1].round() as i32, right: dst[2].round() as i32, bottom: dst[3].round() as i32 };
        let vc = &self.video_context;
        vcall!(vc, 30, fn(*mut c_void, u32, BOOL, *const RECT), p.vp.0, 0, 1, &src);
        vcall!(vc, 31, fn(*mut c_void, u32, BOOL, *const RECT), p.vp.0, 0, 1, &dst);
    }

    pub fn set_fit(&mut self, fit: Fit) {
        self.fit = fit;
        for p in &self.procs {
            unsafe { self.apply_rects(p) };
        }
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

    /// When the next decoded frame is due (None: nothing decoded ahead, look again soon). A
    /// frame that is due already counts too: waking right on time, the clock has just passed
    /// it, and looking only ahead would skip every other frame.
    pub fn next_due(&self) -> Option<Instant> {
        if self.paused_at.is_some() {
            return None;
        }
        let next = self.slots.iter().filter_map(|s| s.pending).min()?;
        Some(self.started + Duration::from_secs_f64(next as f64 / self.track.timescale as f64))
    }

    /// Frames per second (samples over the length).
    pub fn frame_rate(&self) -> f64 {
        let secs = self.track.duration as f64 / self.track.timescale as f64;
        self.track.samples.len() as f64 / secs.max(0.001)
    }

    /// Seconds played (counting loops) and the length of one loop.
    pub fn position(&self) -> (f64, f64) {
        (self.now() as f64 / self.track.timescale as f64, self.track.duration as f64 / self.track.timescale as f64)
    }

    /// Move the clock by `secs` (positive: the picture jumps ahead), to follow the sound.
    pub fn shift_clock(&mut self, secs: f64) {
        let d = Duration::from_secs_f64(secs.abs());
        if secs > 0.0 {
            self.started = self.started.checked_sub(d).unwrap_or(self.started);
        } else {
            self.started += d;
        }
    }

    /// Where playback is, in track time units (counting loops).
    fn now(&self) -> i64 {
        let elapsed = self.paused_at.unwrap_or_else(Instant::now).saturating_duration_since(self.started);
        (elapsed.as_secs_f64() * self.track.timescale as f64) as i64
    }

    /// Decode what is needed and draw the frame for the current time into `target`. With
    /// `force` the current frame is drawn again even if it is not new. Returns whether it drew.
    ///
    /// # Safety
    /// `target` must be a live texture of the device this player was made on.
    pub unsafe fn tick(&mut self, target: &Target, force: bool) -> Result<bool, String> {
        let size = (target.w, target.h);
        let pi = match self.procs.iter().position(|p| p.size == size) {
            Some(i) => i,
            None => {
                let p = self.make_processor(size)?;
                if self.procs.len() >= 4 {
                    self.procs.remove(0);
                }
                self.procs.push(p);
                self.procs.len() - 1
            }
        };
        let now = self.now();
        // Decode ahead until the next frame to show is there. That is not simply the first
        // future frame out of the decoder: with B-frames a later picture (P) comes out before
        // the ones shown in between, and stopping there would show only every third or fourth.
        let mut decoded = 0;
        while decoded < 12 && !self.next_frame_ready(now) {
            if !self.slots.iter().any(Slot::free) {
                break;
            }
            self.decode_next()?;
            decoded += 1;
        }
        // Show the newest frame that is due; drop older ones that were late.
        let due = self.slots.iter().enumerate().filter_map(|(i, s)| s.pending.filter(|&p| p <= now).map(|p| (i, p))).max_by_key(|&(_, p)| p);
        let show = match due {
            Some((best, pts)) => {
                for s in &mut self.slots {
                    s.showing = false;
                    if s.pending.is_some_and(|p| p <= pts) {
                        s.pending = None;
                    }
                }
                self.slots[best].showing = true;
                best
            }
            None if force => match self.slots.iter().position(|s| s.showing) {
                Some(i) => i,
                None => return Ok(false),
            },
            None => return Ok(false),
        };
        let mut out = Com::null();
        let out_desc: [u32; 4] = [1, 0, 0, 0]; // TEXTURE2D, mip 0
        check(vcall!(self.video_device, 9, fn(*mut c_void, *mut c_void, *const [u32; 4], *mut *mut c_void) -> i32, target.tex, self.procs[pi].en.0, &out_desc, &mut out.0), "VideoProcessorOutputView")?;
        let stream = VpStream {
            enable: 1,
            output_index: 0,
            input_frame_or_field: 0,
            past_frames: 0,
            future_frames: 0,
            past_surfaces: std::ptr::null_mut(),
            input_surface: self.procs[pi].in_views[show].0,
            future_surfaces: std::ptr::null_mut(),
            past_surfaces_right: std::ptr::null_mut(),
            input_surface_right: std::ptr::null_mut(),
            future_surfaces_right: std::ptr::null_mut(),
        };
        check(vcall!(self.video_context, 53, fn(*mut c_void, *mut c_void, u32, u32, *const VpStream) -> i32, self.procs[pi].vp.0, out.0, 0, 1, &stream), "VideoProcessorBlt")?;
        self.frames += due.is_some() as u64;
        Ok(true)
    }

    /// Whether the next frame to show after `now` is decoded: a future frame that comes before
    /// everything not decoded yet.
    fn next_frame_ready(&self, now: i64) -> bool {
        let Some(next) = self.slots.iter().filter_map(|s| s.pending).filter(|&p| p > now).min() else { return false };
        let undecoded = match self.earliest_from.get(self.next_sample) {
            Some(&p) => self.loop_base + p,
            None => self.loop_base + self.track.duration + self.earliest_from.first().copied().unwrap_or(0),
        };
        next <= undecoded
    }

    /// Decode the next sample (one picture). At the end, start over for the next loop.
    unsafe fn decode_next(&mut self) -> Result<(), String> {
        if self.next_sample >= self.track.samples.len() {
            self.next_sample = 0;
            self.loop_base += self.track.duration;
            match &mut self.codec {
                CodecState::Hevc(h) => {
                    h.first_picture = true;
                    h.prev_tid0 = None;
                }
                CodecState::H264(h) => {
                    h.prev_frame_num = 0;
                    h.prev_frame_num_offset = 0;
                    h.prev_ref_poc_msb = 0;
                    h.prev_ref_poc_lsb = 0;
                }
            }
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
        let r = if matches!(self.codec, CodecState::Hevc(_)) { self.decode_hevc(&annex, pts) } else { self.decode_h264(&annex, pts) };
        self.annex_b = annex;
        r
    }

    /// Copy the slices (3-byte start codes) into the bitstream buffer and build the short
    /// slice control entries (DXVA_Slice_H264_Short / DXVA_Slice_HEVC_Short, 10 bytes each).
    fn pack_slices(&mut self, data: &[u8], slices: &[(usize, usize)]) -> Vec<u8> {
        self.bitstream.clear();
        let mut control = Vec::with_capacity(slices.len() * SLICE_SHORT_SIZE);
        let mut last_size_at = 0;
        for &(offset, size) in slices {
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
        if !control.is_empty() {
            let last = u32::from_le_bytes(control[last_size_at..last_size_at + 4].try_into().unwrap()) + padding as u32;
            control[last_size_at..last_size_at + 4].copy_from_slice(&last.to_le_bytes());
        }
        control
    }

    unsafe fn decode_hevc(&mut self, data: &[u8], pts: i64) -> Result<(), String> {
        let CodecState::Hevc(st) = &mut self.codec else { return Ok(()) };
        // Split into NAL units; keep parameter sets up to date.
        let mut cursor = Cursor::new(data);
        let mut first: Option<Slice> = None;
        let mut slices: Vec<(usize, usize)> = Vec::new();
        while let Ok(nalu) = Nalu::next(&mut cursor) {
            match nalu.header.type_ {
                NaluType::VpsNut => {
                    let _ = st.parser.parse_vps(&nalu);
                }
                NaluType::SpsNut => {
                    let _ = st.parser.parse_sps(&nalu);
                }
                NaluType::PpsNut => {
                    let _ = st.parser.parse_pps(&nalu);
                }
                t if (t as u32) < 32 && nalu.header.nuh_layer_id == 0 => {
                    // `offset` is relative to the NAL's own start code: make it absolute.
                    let at = nalu.as_ref().as_ptr() as usize - data.as_ptr() as usize;
                    slices.push((at, nalu.size));
                    if first.is_none() {
                        let slice = st.parser.parse_slice_header(nalu).map_err(|e| format!("Slice-Header: {e}"))?;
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
        let pps = st.parser.get_pps(slice.header.pic_parameter_set_id).ok_or("PPS fehlt")?.clone();
        let sps = pps.sps.clone();
        let max_lsb = 1i32 << (sps.log2_max_pic_order_cnt_lsb_minus4 + 4);
        let pic = PictureData::new_from_slice(&slice, st.first_picture, false, st.prev_tid0.as_ref(), max_lsb);
        st.first_picture = false;
        let kind = slice.nalu.header.type_;
        if kind.is_irap() {
            st.irap_no_rasl_output = pic.no_rasl_output_flag;
        } else if kind.is_rasl() && st.irap_no_rasl_output {
            return Ok(()); // leading picture whose references are not in the stream
        }
        if pic.valid_for_prev_tid0_pic {
            st.prev_tid0 = Some(pic.clone());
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
            let rps = if hdr.curr_rps_idx == sps.num_short_term_ref_pic_sets { &hdr.short_term_ref_pic_set } else { &sps.short_term_ref_pic_set[usize::from(hdr.curr_rps_idx)] };
            for i in 0..usize::from(rps.num_negative_pics) {
                let p = poc + rps.delta_poc_s0[i];
                if rps.used_by_curr_pic_s0[i] {
                    st_before.push(p)
                } else {
                    st_foll.push(p)
                }
            }
            for i in 0..usize::from(rps.num_positive_pics) {
                let p = poc + rps.delta_poc_s1[i];
                if rps.used_by_curr_pic_s1[i] {
                    st_after.push(p)
                } else {
                    st_foll.push(p)
                }
            }
            for i in 0..usize::from(hdr.num_long_term_sps + hdr.num_long_term_pics) {
                let mut p = hdr.poc_lsb_lt[i] as i32;
                let msb = hdr.delta_poc_msb_present_flag[i];
                if msb {
                    p += poc - hdr.delta_poc_msb_cycle_lt[i] as i32 * max_lsb - (poc & (max_lsb - 1));
                }
                if hdr.used_by_curr_pic_lt[i] {
                    lt_curr.push((p, msb))
                } else {
                    lt_foll.push((p, msb))
                }
            }
        }
        let find_lt = |slots: &[Slot], (p, msb): (i32, bool)| slots.iter().position(|s| s.reference != RefKind::None && if msb { s.poc == p } else { s.poc & (max_lsb - 1) == p });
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

        let control = self.pack_slices(data, &slices);
        let qm = scaling_matrix(&sps, &pps);
        let mut buffers: Vec<(u32, &[u8])> = vec![(BUFFER_PICTURE_PARAMETERS, as_bytes(&pp))];
        if let Some(q) = &qm {
            buffers.push((BUFFER_INVERSE_QUANTIZATION_MATRIX, as_bytes(q)));
        }
        buffers.push((BUFFER_SLICE_CONTROL, &control));
        let bitstream = std::mem::take(&mut self.bitstream);
        buffers.push((BUFFER_BITSTREAM, &bitstream));
        let r = self.submit(cur, &buffers, slices.len() as u32);
        self.bitstream = bitstream;
        r?;

        let out = pic.pic_output_flag;
        let s = &mut self.slots[cur];
        s.poc = poc;
        s.reference = RefKind::Short;
        s.pending = out.then_some(pts);
        Ok(())
    }

    unsafe fn decode_h264(&mut self, data: &[u8], pts: i64) -> Result<(), String> {
        let CodecState::H264(st) = &mut self.codec else { return Ok(()) };
        let mut cursor = Cursor::new(data);
        let mut first: Option<avc::Slice> = None;
        let mut slices: Vec<(usize, usize)> = Vec::new();
        while let Ok(nalu) = avc::Nalu::next(&mut cursor) {
            match nalu.header.type_ {
                avc::NaluType::Sps => {
                    let _ = st.parser.parse_sps(&nalu);
                }
                avc::NaluType::Pps => {
                    let _ = st.parser.parse_pps(&nalu);
                }
                avc::NaluType::Slice | avc::NaluType::SliceIdr => {
                    let at = nalu.as_ref().as_ptr() as usize - data.as_ptr() as usize;
                    let size = nalu.size;
                    if first.is_none() {
                        let slice = st.parser.parse_slice_header(nalu).map_err(|e| format!("Slice-Header: {e}"))?;
                        if slice.header.redundant_pic_cnt > 0 {
                            continue;
                        }
                        first = Some(slice);
                    }
                    slices.push((at, size));
                }
                _ => {}
            }
        }
        let Some(slice) = first else { return Ok(()) };
        let hdr = &slice.header;
        let pps = st.parser.get_pps(hdr.pic_parameter_set_id).ok_or("PPS fehlt")?.clone();
        let sps = pps.sps.clone();
        if hdr.field_pic_flag || !sps.frame_mbs_only_flag {
            return Err("Zeilensprung (interlaced) wird nicht unterstützt".into());
        }
        let idr = slice.nalu.header.idr_pic_flag;
        let ref_idc = slice.nalu.header.ref_idc;
        let frame_num = u32::from(hdr.frame_num);
        let max_frame_num = sps.max_frame_num();

        // Picture order count (8.2.1).
        let frame_num_offset = if idr {
            0
        } else if st.prev_frame_num > frame_num {
            st.prev_frame_num_offset + max_frame_num
        } else {
            st.prev_frame_num_offset
        };
        let (top, bottom, msb) = match sps.pic_order_cnt_type {
            0 => {
                let max_lsb = 1i32 << (sps.log2_max_pic_order_cnt_lsb_minus4 + 4);
                let (prev_msb, prev_lsb) = if idr { (0, 0) } else { (st.prev_ref_poc_msb, st.prev_ref_poc_lsb) };
                let lsb = i32::from(hdr.pic_order_cnt_lsb);
                let msb = if lsb < prev_lsb && prev_lsb - lsb >= max_lsb / 2 {
                    prev_msb + max_lsb
                } else if lsb > prev_lsb && lsb - prev_lsb > max_lsb / 2 {
                    prev_msb - max_lsb
                } else {
                    prev_msb
                };
                let top = msb + lsb;
                (top, top + hdr.delta_pic_order_cnt_bottom, msb)
            }
            1 => {
                let n = u32::from(sps.num_ref_frames_in_pic_order_cnt_cycle);
                let mut abs = if n != 0 { frame_num_offset + frame_num } else { 0 };
                if ref_idc == 0 && abs > 0 {
                    abs -= 1;
                }
                let mut expected = 0i32;
                if abs > 0 {
                    let cycle = (abs - 1) / n;
                    let in_cycle = ((abs - 1) % n) as usize;
                    let per_cycle: i32 = sps.offset_for_ref_frame[..n as usize].iter().sum();
                    expected = cycle as i32 * per_cycle + sps.offset_for_ref_frame[..=in_cycle].iter().sum::<i32>();
                }
                if ref_idc == 0 {
                    expected += sps.offset_for_non_ref_pic;
                }
                let top = expected + hdr.delta_pic_order_cnt[0];
                (top, top + sps.offset_for_top_to_bottom_field + hdr.delta_pic_order_cnt[1], 0)
            }
            _ => {
                let t = if idr {
                    0
                } else if ref_idc == 0 {
                    2 * (frame_num_offset + frame_num) as i32 - 1
                } else {
                    2 * (frame_num_offset + frame_num) as i32
                };
                (t, t, 0)
            }
        };

        if idr {
            for s in &mut self.slots {
                s.reference = RefKind::None;
            }
        }
        let Some(cur) = self.slots.iter().position(Slot::free) else {
            return Err("kein freier Bildpuffer".into());
        };

        // Picture parameters with every reference frame in the DPB.
        let mut pp: PicParamsH264 = std::mem::zeroed();
        pp.frame_width_in_mbs_minus1 = sps.pic_width_in_mbs_minus1;
        pp.frame_height_in_mbs_minus1 = sps.pic_height_in_map_units_minus1;
        pp.curr_pic = cur as u8;
        pp.num_ref_frames = sps.max_num_ref_frames;
        let b = |v: bool, shift: u16| (v as u16) << shift;
        let intra = hdr.slice_type.is_i() || hdr.slice_type.is_si();
        pp.bit_fields = b(sps.separate_colour_plane_flag, 2)
            | (u16::from(sps.chroma_format_idc) & 3) << 4
            | b(ref_idc != 0, 6)
            | b(pps.constrained_intra_pred_flag, 7)
            | b(pps.weighted_pred_flag, 8)
            | (u16::from(pps.weighted_bipred_idc) & 3) << 9
            | b(true, 11)
            | b(sps.frame_mbs_only_flag, 12)
            | b(pps.transform_8x8_mode_flag, 13)
            | b(sps.level_idc as u8 >= 31, 14)
            | b(intra, 15);
        pp.bit_depth_luma_minus8 = sps.bit_depth_luma_minus8;
        pp.bit_depth_chroma_minus8 = sps.bit_depth_chroma_minus8;
        pp.reserved16 = 3;
        self.report = self.report.wrapping_add(1).max(1);
        pp.status_report_feedback_number = self.report;
        pp.ref_frame_list = [0xFF; 16];
        let refs: Vec<usize> = (0..self.slots.len()).filter(|&i| self.slots[i].reference != RefKind::None).take(16).collect();
        for (k, &i) in refs.iter().enumerate() {
            let s = &self.slots[i];
            let long = s.reference == RefKind::Long;
            pp.ref_frame_list[k] = i as u8 | if long { 0x80 } else { 0 };
            pp.field_order_cnt_list[k] = [s.poc, s.bottom_poc];
            pp.frame_num_list[k] = if long { s.long_idx as u16 } else { s.frame_num as u16 };
            pp.used_for_reference_flags |= 3 << (2 * k);
        }
        pp.curr_field_order_cnt = [top, bottom];
        pp.pic_init_qs_minus26 = pps.pic_init_qs_minus26;
        pp.chroma_qp_index_offset = pps.chroma_qp_index_offset;
        pp.second_chroma_qp_index_offset = pps.second_chroma_qp_index_offset;
        pp.continuation_flag = 1;
        pp.pic_init_qp_minus26 = pps.pic_init_qp_minus26;
        pp.num_ref_idx_l0_active_minus1 = pps.num_ref_idx_l0_default_active_minus1;
        pp.num_ref_idx_l1_active_minus1 = pps.num_ref_idx_l1_default_active_minus1;
        pp.frame_num = hdr.frame_num;
        pp.log2_max_frame_num_minus4 = sps.log2_max_frame_num_minus4;
        pp.pic_order_cnt_type = sps.pic_order_cnt_type;
        pp.log2_max_pic_order_cnt_lsb_minus4 = sps.log2_max_pic_order_cnt_lsb_minus4;
        pp.delta_pic_order_always_zero_flag = sps.delta_pic_order_always_zero_flag as u8;
        pp.direct_8x8_inference_flag = sps.direct_8x8_inference_flag as u8;
        pp.entropy_coding_mode_flag = pps.entropy_coding_mode_flag as u8;
        pp.pic_order_present_flag = pps.bottom_field_pic_order_in_frame_present_flag as u8;
        pp.num_slice_groups_minus1 = pps.num_slice_groups_minus1 as u8;
        pp.deblocking_filter_control_present_flag = pps.deblocking_filter_control_present_flag as u8;
        pp.redundant_pic_cnt_present_flag = pps.redundant_pic_cnt_present_flag as u8;

        // Scaling lists in coded order: the picture's, else the sequence's, else flat.
        let (l4, l8) = if pps.pic_scaling_matrix_present_flag {
            (pps.scaling_lists_4x4, pps.scaling_lists_8x8)
        } else if sps.seq_scaling_matrix_present_flag {
            (sps.scaling_lists_4x4, sps.scaling_lists_8x8)
        } else {
            ([[16; 16]; 6], [[16; 64]; 6])
        };
        let qm = QmatrixH264 { lists4x4: l4, lists8x8: [l8[0], l8[1]] };

        let control = self.pack_slices(data, &slices);
        let bitstream = std::mem::take(&mut self.bitstream);
        let buffers: [(u32, &[u8]); 4] = [
            (BUFFER_PICTURE_PARAMETERS, as_bytes(&pp)),
            (BUFFER_INVERSE_QUANTIZATION_MATRIX, as_bytes(&qm)),
            (BUFFER_SLICE_CONTROL, &control),
            (BUFFER_BITSTREAM, &bitstream),
        ];
        let r = self.submit(cur, &buffers, slices.len() as u32);
        self.bitstream = bitstream;
        r?;

        // Reference marking of the decoded picture (8.2.5).
        let CodecState::H264(st) = &mut self.codec else { return Ok(()) };
        let (mut top, mut bottom, mut frame_num_after) = (top, bottom, frame_num);
        let mut mmco5 = false;
        let mut current = RefKind::None;
        let mut current_long = 0u32;
        if ref_idc != 0 {
            let marking = &hdr.dec_ref_pic_marking;
            if idr {
                if marking.long_term_reference_flag {
                    current = RefKind::Long;
                    st.max_long = Some(0);
                } else {
                    current = RefKind::Short;
                    st.max_long = None;
                }
            } else if marking.adaptive_ref_pic_marking_mode_flag {
                let wrap = |fnum: u32| if fnum > frame_num { fnum as i64 - max_frame_num as i64 } else { fnum as i64 };
                current = RefKind::Short;
                for op in &marking.inner {
                    match op.memory_management_control_operation {
                        1 => {
                            let x = frame_num as i64 - (op.difference_of_pic_nums_minus1 as i64 + 1);
                            if let Some(s) = self.slots.iter_mut().find(|s| s.reference == RefKind::Short && wrap(s.frame_num) == x) {
                                s.reference = RefKind::None;
                            }
                        }
                        2 => {
                            if let Some(s) = self.slots.iter_mut().find(|s| s.reference == RefKind::Long && s.long_idx == op.long_term_pic_num) {
                                s.reference = RefKind::None;
                            }
                        }
                        3 => {
                            let x = frame_num as i64 - (op.difference_of_pic_nums_minus1 as i64 + 1);
                            for s in self.slots.iter_mut().filter(|s| s.reference == RefKind::Long && s.long_idx == op.long_term_frame_idx) {
                                s.reference = RefKind::None;
                            }
                            if let Some(s) = self.slots.iter_mut().find(|s| s.reference == RefKind::Short && wrap(s.frame_num) == x) {
                                s.reference = RefKind::Long;
                                s.long_idx = op.long_term_frame_idx;
                            }
                        }
                        4 => {
                            st.max_long = match op.max_long_term_frame_idx {
                                avc::MaxLongTermFrameIdx::Idx(n) => Some(n),
                                avc::MaxLongTermFrameIdx::NoLongTermFrameIndices => None,
                            };
                            for s in self.slots.iter_mut().filter(|s| s.reference == RefKind::Long) {
                                if st.max_long.is_none_or(|m| s.long_idx > m) {
                                    s.reference = RefKind::None;
                                }
                            }
                        }
                        5 => {
                            for s in &mut self.slots {
                                s.reference = RefKind::None;
                            }
                            st.max_long = None;
                            mmco5 = true;
                        }
                        6 => {
                            for s in self.slots.iter_mut().filter(|s| s.reference == RefKind::Long && s.long_idx == op.long_term_frame_idx) {
                                s.reference = RefKind::None;
                            }
                            current = RefKind::Long;
                            current_long = op.long_term_frame_idx;
                        }
                        _ => {}
                    }
                }
            } else {
                // Sliding window: drop the oldest short-term frame when the DPB is full.
                let used = self.slots.iter().filter(|s| s.reference != RefKind::None).count();
                if used >= usize::from(sps.max_num_ref_frames.max(1)) {
                    let wrap = |fnum: u32| if fnum > frame_num { fnum as i64 - max_frame_num as i64 } else { fnum as i64 };
                    if let Some(i) = (0..self.slots.len()).filter(|&i| self.slots[i].reference == RefKind::Short).min_by_key(|&i| wrap(self.slots[i].frame_num)) {
                        self.slots[i].reference = RefKind::None;
                    }
                }
                current = RefKind::Short;
            }
        }
        if mmco5 {
            let temp = top.min(bottom);
            top -= temp;
            bottom -= temp;
            frame_num_after = 0;
        }
        let s = &mut self.slots[cur];
        s.poc = top;
        s.bottom_poc = bottom;
        s.frame_num = frame_num_after;
        s.reference = current;
        s.long_idx = current_long;
        s.pending = Some(pts);
        st.prev_frame_num = frame_num_after;
        st.prev_frame_num_offset = if mmco5 { 0 } else { frame_num_offset };
        if ref_idc != 0 {
            if mmco5 {
                st.prev_ref_poc_msb = 0;
                st.prev_ref_poc_lsb = top;
            } else {
                st.prev_ref_poc_msb = msb;
                st.prev_ref_poc_lsb = i32::from(hdr.pic_order_cnt_lsb);
            }
        }
        Ok(())
    }

    unsafe fn submit(&self, cur: usize, buffers: &[(u32, &[u8])], slices: u32) -> Result<(), String> {
        let vc = &self.video_context;
        let dec = self.decoder.0;
        // The GPU may still be busy with the surface.
        let mut tries = 0;
        loop {
            let hr = vcall!(vc, 9, fn(*mut c_void, *mut c_void, u32, *const c_void) -> i32, dec, self.out_views[cur].0, 0, std::ptr::null());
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
        let mut descs: Vec<DecoderBufferDesc> = Vec::with_capacity(buffers.len());
        let mut result = Ok(());
        for &(kind, bytes) in buffers {
            let mut size = 0u32;
            let mut ptr: *mut c_void = std::ptr::null_mut();
            if let Err(e) = check(vcall!(vc, 7, fn(*mut c_void, u32, *mut u32, *mut *mut c_void) -> i32, dec, kind, &mut size, &mut ptr), "GetDecoderBuffer") {
                result = Err(e);
                break;
            }
            if (size as usize) < bytes.len() {
                vcall!(vc, 8, fn(*mut c_void, u32) -> i32, dec, kind);
                result = Err("Decoder-Puffer zu klein".into());
                break;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
            vcall!(vc, 8, fn(*mut c_void, u32) -> i32, dec, kind);
            let mbs = if kind == BUFFER_SLICE_CONTROL || kind == BUFFER_BITSTREAM { slices } else { 0 };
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
        }
        if result.is_ok() {
            let hr = vcall!(vc, 11, fn(*mut c_void, u32, *const DecoderBufferDesc) -> i32, dec, descs.len() as u32, descs.as_ptr());
            vcall!(vc, 10, fn(*mut c_void) -> i32, dec);
            check(hr, "SubmitDecoderBuffers")
        } else {
            vcall!(vc, 10, fn(*mut c_void) -> i32, dec);
            result
        }
    }
}

fn as_bytes<T>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

fn parse_avc_parameter_sets(parser: &mut avc::Parser, data: &[u8]) {
    let mut cursor = Cursor::new(data);
    while let Ok(nalu) = avc::Nalu::next(&mut cursor) {
        match nalu.header.type_ {
            avc::NaluType::Sps => drop(parser.parse_sps(&nalu)),
            avc::NaluType::Pps => drop(parser.parse_pps(&nalu)),
            _ => {}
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
