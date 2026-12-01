//! C ABI over `windmill-core`.
//!
//! The same exports serve two kinds of host:
//! * **wasm32** (browser debug viewer): built without wasm-bindgen, so the module has no imports
//!   and JS reads the packed frame straight out of linear memory.
//! * **native** `.dll` / `.so` / `.dylib`: usable from C, C++, C#, Python, ... (see `windmill.h`).
//!   Rust hosts should depend on `windmill-core` directly instead.
//!
//! Every function tolerates a null handle. Pointers returned by `wm_frame`, `wm_audio_ptr` and
//! `wm_style_json` stay valid until the next call on the same handle.

use std::f64::consts::TAU;

use windmill_core::{
    render_note, AddPointError, Config, Instrument, Rotation, Side, StartMode, Vec2, Windmill,
    STYLES,
};

/// Layout of the packed frame returned by [`wm_frame`] (all values `f32`):
/// `HEADER_LEN` header floats, then `point_count` points, `event_count` events,
/// `sweep_count` trail wedges, `chord_count` chords and `ripple_count` ripples,
/// each with the stride below.
pub mod layout {
    pub const VERSION: u32 = 2;
    pub const HEADER_LEN: usize = 24;

    pub const WIDTH: usize = 0;
    pub const HEIGHT: usize = 1;
    pub const POINT_COUNT: usize = 2;
    pub const PIVOT: usize = 3;
    /// -1 if none yet.
    pub const PREV_PIVOT: usize = 4;
    /// Oriented line direction in `[0, 2π)`.
    pub const ANGLE: usize = 5;
    pub const HALF_TURNS: usize = 6;
    /// Line clipped to the world rectangle: (ax, ay) – (bx, by).
    pub const LINE_AX: usize = 7;
    pub const LINE_AY: usize = 8;
    pub const LINE_BX: usize = 9;
    pub const LINE_BY: usize = 10;
    pub const LEFT_COUNT: usize = 11;
    pub const RIGHT_COUNT: usize = 12;
    pub const ON_LINE_COUNT: usize = 13;
    pub const VISITED_COUNT: usize = 14;
    pub const EVENT_COUNT: usize = 15;
    pub const SWEEP_COUNT: usize = 16;
    pub const TIME: usize = 17;
    pub const TOTAL_HITS: usize = 18;
    pub const TRAIL_SECONDS: usize = 19;
    pub const CHORD_COUNT: usize = 20;
    pub const RIPPLE_COUNT: usize = 21;
    pub const CHORD_SECONDS: usize = 22;
    pub const RIPPLE_SECONDS: usize = 23;

    /// x, y, flash (0..1), visits, note, side (-1 left, 0 pivot/on line, +1 right)
    pub const POINT_STRIDE: usize = 6;
    /// new pivot, previous pivot, time within step (s), note, pan (-1..1), audible (0/1)
    pub const EVENT_STRIDE: usize = 6;
    /// pivot x, pivot y, start angle in [0, 2π), signed delta, age (s)
    pub const SWEEP_STRIDE: usize = 5;
    /// from x, from y, to x, to y, age (s)
    pub const CHORD_STRIDE: usize = 5;
    /// x, y, age (s), note
    pub const RIPPLE_STRIDE: usize = 4;
}

pub struct WmInstance {
    sim: Windmill,
    frame: Vec<f32>,
    audio: Vec<f32>,
    text: String,
}

unsafe fn get<'a>(h: *mut WmInstance) -> Option<&'a mut WmInstance> {
    h.as_mut()
}

#[no_mangle]
pub extern "C" fn wm_layout_version() -> u32 {
    layout::VERSION
}

#[no_mangle]
pub extern "C" fn wm_note_count() -> u32 {
    windmill_core::NOTE_COUNT
}

#[no_mangle]
pub extern "C" fn wm_style_count() -> u32 {
    STYLES.len() as u32
}

/// `start_mode`: 0 balanced (proof), 1 random, 2 hull edge.
#[no_mangle]
pub extern "C" fn wm_create(
    width: f32,
    height: f32,
    num_points: u32,
    seed: u32,
    start_mode: u32,
) -> *mut WmInstance {
    let cfg = Config {
        num_points: num_points as usize,
        seed: seed as u64,
        start_mode: StartMode::from_u32(start_mode),
        ..Config::default()
    };
    Box::into_raw(Box::new(WmInstance {
        sim: Windmill::new(cfg, width as f64, height as f64),
        frame: Vec::new(),
        audio: Vec::new(),
        text: String::new(),
    }))
}

/// # Safety
/// `h` must come from [`wm_create`] and must not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn wm_destroy(h: *mut WmInstance) {
    if !h.is_null() {
        drop(Box::from_raw(h));
    }
}

/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_reset(h: *mut WmInstance, num_points: u32, seed: u32, start_mode: u32) {
    if let Some(i) = get(h) {
        i.sim.reset(num_points as usize, seed as u64, StartMode::from_u32(start_mode));
    }
}

/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_resize(h: *mut WmInstance, width: f32, height: f32) {
    if let Some(i) = get(h) {
        i.sim.resize(width as f64, height as f64);
    }
}

/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_set_speed(h: *mut WmInstance, radians_per_sec: f32) {
    if let Some(i) = get(h) {
        i.sim.set_speed(radians_per_sec as f64);
    }
}

/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_set_clockwise(h: *mut WmInstance, clockwise: u32) {
    if let Some(i) = get(h) {
        i.sim.set_rotation(if clockwise != 0 { Rotation::Clockwise } else { Rotation::CounterClockwise });
    }
}

/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_set_trail_seconds(h: *mut WmInstance, seconds: f32) {
    if let Some(i) = get(h) {
        i.sim.set_trail_seconds(seconds as f64);
    }
}

/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_set_max_sounds_per_sec(h: *mut WmInstance, rate: f32) {
    if let Some(i) = get(h) {
        i.sim.set_max_sounds_per_sec(rate as f64);
    }
}

/// Switch the simulation's effect lifetimes (chords, ripples) to the given style preset.
///
/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_set_style(h: *mut WmInstance, index: u32) {
    if let (Some(i), Some(style)) = (get(h), STYLES.get(index as usize)) {
        i.sim.apply_style(style);
    }
}

/// Style preset `index` as UTF-8 JSON; the length is [`wm_text_len`]. Null for a bad index.
///
/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_style_json(h: *mut WmInstance, index: u32) -> *const u8 {
    let Some(i) = get(h) else { return std::ptr::null() };
    let Some(style) = STYLES.get(index as usize) else { return std::ptr::null() };
    i.text = style.to_json();
    i.text.as_ptr()
}

/// Byte length of the text returned by the last [`wm_style_json`] call.
///
/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_text_len(h: *mut WmInstance) -> u32 {
    get(h).map_or(0, |i| i.text.len() as u32)
}

/// Returns the new point's index, or -1 out of bounds, -2 too close, -3 collinear, -4 full.
///
/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_add_point(h: *mut WmInstance, x: f32, y: f32) -> i32 {
    let Some(i) = get(h) else { return -1 };
    match i.sim.add_point(Vec2::new(x as f64, y as f64)) {
        Ok(idx) => idx as i32,
        Err(AddPointError::OutOfBounds) => -1,
        Err(AddPointError::TooClose) => -2,
        Err(AddPointError::Collinear) => -3,
        Err(AddPointError::Full) => -4,
    }
}

/// Advance by `dt` seconds (call with 0 while paused). Returns the number of hit events.
///
/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_step(h: *mut WmInstance, dt: f32) -> u32 {
    get(h).map_or(0, |i| i.sim.step(dt as f64).len() as u32)
}

/// Rotate exactly to the next pivot change. Returns the number of hit events (0 or 1).
///
/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_step_to_next_hit(h: *mut WmInstance) -> u32 {
    get(h).map_or(0, |i| i.sim.step_to_next_hit().len() as u32)
}

/// Pack the current state (see [`layout`]) and return a pointer to it.
///
/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_frame(h: *mut WmInstance) -> *const f32 {
    let Some(i) = get(h) else { return std::ptr::null() };
    build_frame(&i.sim, &mut i.frame);
    i.frame.as_ptr()
}

/// Length (in floats) of the frame produced by the last [`wm_frame`] call.
///
/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_frame_len(h: *mut WmInstance) -> u32 {
    get(h).map_or(0, |i| i.frame.len() as u32)
}

/// Render a hit sound (mono f32). Returns the sample count; samples are at [`wm_audio_ptr`].
/// `instrument`: 0 pluck, 1 bell, 2 marimba, 3 click.
///
/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_render_note(
    h: *mut WmInstance,
    instrument: u32,
    note: u32,
    sample_rate: f32,
) -> u32 {
    let Some(i) = get(h) else { return 0 };
    render_note(Instrument::from_u32(instrument), note, sample_rate as f64, &mut i.audio);
    i.audio.len() as u32
}

/// # Safety
/// `h` must be null or a live handle from [`wm_create`].
#[no_mangle]
pub unsafe extern "C" fn wm_audio_ptr(h: *mut WmInstance) -> *const f32 {
    get(h).map_or(std::ptr::null(), |i| i.audio.as_ptr())
}

fn build_frame(sim: &Windmill, out: &mut Vec<f32>) {
    use layout::*;
    out.clear();
    let points = sim.points();
    let events = sim.events();
    let trail = sim.trail();
    let chords = sim.chords();
    let ripples = sim.ripples();
    let (a, b) = sim.line_endpoints();
    let sides = sim.side_counts();
    let cfg = sim.config();
    let now = sim.time();

    out.resize(HEADER_LEN, 0.0);
    out[WIDTH] = sim.width() as f32;
    out[HEIGHT] = sim.height() as f32;
    out[POINT_COUNT] = points.len() as f32;
    out[PIVOT] = sim.pivot() as f32;
    out[PREV_PIVOT] = sim.prev_pivot().map_or(-1.0, |p| p as f32);
    out[ANGLE] = sim.angle().rem_euclid(TAU) as f32;
    out[HALF_TURNS] = sim.half_turns() as f32;
    out[LINE_AX] = a.x as f32;
    out[LINE_AY] = a.y as f32;
    out[LINE_BX] = b.x as f32;
    out[LINE_BY] = b.y as f32;
    out[LEFT_COUNT] = sides.left as f32;
    out[RIGHT_COUNT] = sides.right as f32;
    out[ON_LINE_COUNT] = sides.on_line as f32;
    out[VISITED_COUNT] = sim.visited_count() as f32;
    out[EVENT_COUNT] = events.len() as f32;
    out[SWEEP_COUNT] = trail.len() as f32;
    out[TIME] = now as f32;
    out[TOTAL_HITS] = sim.total_hits() as f32;
    out[TRAIL_SECONDS] = cfg.trail_seconds as f32;
    out[CHORD_COUNT] = chords.len() as f32;
    out[RIPPLE_COUNT] = ripples.len() as f32;
    out[CHORD_SECONDS] = cfg.chord_seconds as f32;
    out[RIPPLE_SECONDS] = cfg.ripple_seconds as f32;

    out.reserve(
        points.len() * POINT_STRIDE
            + events.len() * EVENT_STRIDE
            + trail.len() * SWEEP_STRIDE
            + chords.len() * CHORD_STRIDE
            + ripples.len() * RIPPLE_STRIDE,
    );
    for (p, side) in points.iter().zip(sim.sides()) {
        let side = match side {
            Side::Left => -1.0,
            Side::Right => 1.0,
            Side::OnLine => 0.0,
        };
        out.extend_from_slice(&[
            p.pos.x as f32,
            p.pos.y as f32,
            p.flash as f32,
            p.visits as f32,
            p.note as f32,
            side,
        ]);
    }
    for e in events {
        out.extend_from_slice(&[
            e.point as f32,
            e.from as f32,
            e.time as f32,
            e.note as f32,
            e.pan as f32,
            if e.audible { 1.0 } else { 0.0 },
        ]);
    }
    for s in trail {
        out.extend_from_slice(&[
            s.pivot.x as f32,
            s.pivot.y as f32,
            s.start_angle.rem_euclid(TAU) as f32,
            s.delta as f32,
            (now - s.birth).max(0.0) as f32,
        ]);
    }
    for c in chords {
        out.extend_from_slice(&[
            c.from.x as f32,
            c.from.y as f32,
            c.to.x as f32,
            c.to.y as f32,
            (now - c.birth).max(0.0) as f32,
        ]);
    }
    for r in ripples {
        out.extend_from_slice(&[
            r.pos.x as f32,
            r.pos.y as f32,
            (now - r.birth).max(0.0) as f32,
            r.note as f32,
        ]);
    }
}
