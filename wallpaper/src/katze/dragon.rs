//! Windows presentation for the portable pixel dragon. Desktop sensing and persistence stay
//! here; the dragon simulation itself remains deterministic and platform independent.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::config;
use super::desk::MONITOR_DEFAULTTONEAREST;
use super::ffi::*;
use super::sprite::Sprite;
use crate::win32::{MonitorFromPoint, POINT, RECT};
use windmill_cat::dragon::{window_disturbed, Dragon, DragonInput, DragonPhase, PerchKind, WINDOW_DISTURB_PX};
use windmill_cat::raster::Image;
use windmill_cat::sim::Input;
use windmill_cat::world::{Desk, Rect};

const TRUST_FILE: &str = "drachen-gedaechtnis.txt";

pub struct DragonHost {
    dragon: Dragon,
    sprite: Sprite,
    image: Image,
    trust_path: PathBuf,
    last_save: Instant,
    cursor: (i32, i32),
    perch_id: Option<u64>,
    perch_kind: Option<PerchKind>,
    perch_point: (i32, i32),
    /// Rect of the perch window at the previous observation (window perches only).
    perch_rect: Option<Rect>,
    scale: usize,
    scale_monitor: Option<Rect>,
    last_perch_search: Instant,
}

impl DragonHost {
    pub fn new(class: &[u16], dir: &std::path::Path, seed: u64, hide_from_capture: bool) -> Result<Self, String> {
        let mut dragon = Dragon::new(seed ^ 0xD12A_60);
        let trust_path = dir.join(TRUST_FILE);
        if let Ok(s) = std::fs::read_to_string(&trust_path) {
            if let Some(v) = parse_trust(&s) { dragon.state.trust = v; }
        }
        let sprite = Sprite::new(class, -3)?;
        sprite.exclude_from_capture(hide_from_capture);
        Ok(Self { dragon, sprite, image: Image::default(), trust_path, last_save: Instant::now(), cursor: (0,0), perch_id: None, perch_kind: None, perch_point: (0,0), perch_rect: None, scale: 2, scale_monitor: None, last_perch_search: Instant::now()-Duration::from_secs(10) })
    }

    pub fn set_frequency(&mut self, n: u8) { self.dragon.set_frequency(n); }

    /// Simulate and draw. Fullscreen, lock/remote-away, hidden cat, or disabled config hides it.
    pub fn frame(&mut self, dt: f32, desk: &Desk, input: &Input, enabled: bool, primary_only: bool) {
        if !enabled || input.fullscreen || input.away {
            self.cursor = (input.cursor.x as i32, input.cursor.y as i32);
            self.sprite.hide();
            return;
        }
        let calm_now = (12.0..60.0).contains(&input.idle) && !input.button;
        if self.dragon.state.phase == DragonPhase::Away && calm_now && self.last_perch_search.elapsed() >= Duration::from_secs(5) {
            self.last_perch_search = Instant::now();
            if let Some((kind, id, rect)) = choose_perch(desk, primary_only) {
                self.perch_kind = Some(kind); self.perch_id = id;
                self.perch_point = perch_point(rect, kind);
                self.perch_rect = (kind == PerchKind::Window).then_some(rect);
            }
        }
        let perch = self.perch_kind.and_then(|kind| resolve_perch(desk, self.perch_id, kind));
        let valid = perch.is_some();
        if let Some((rect, kind)) = perch { self.perch_point = perch_point(rect, kind); }
        let disturbed = self.observe_perch_window(desk);
        let phase = self.dragon.state.phase;
        let monitor = desk.monitors.iter().min_by(|a,b| {
            let dist = |r: &Rect| (self.perch_point.0 as f32-r.center().x).abs() + (self.perch_point.1 as f32-r.center().y).abs();
            dist(&a.rect).total_cmp(&dist(&b.rect))
        });
        let scale = if phase == DragonPhase::Away { self.scale } else { self.scale_for(self.perch_point, monitor.map(|m| m.rect)) };
        let size = (24 * scale) as i32;
        let at = position(self.dragon.state, phase, self.perch_point, monitor.map(|m| &m.rect), size);
        let rect = RECT { left: at.0, top: at.1, right: at.0 + size, bottom: at.1 + size };
        let pointer = input.cursor;
        let over = pointer.x >= rect.left as f32 && pointer.x < rect.right as f32 && pointer.y >= rect.top as f32 && pointer.y < rect.bottom as f32;
        let now_cursor = (pointer.x as i32,pointer.y as i32);
        let rapid = (now_cursor.0-self.cursor.0).abs() + (now_cursor.1-self.cursor.1).abs() > 36;
        self.cursor = now_cursor;
        let calm = valid && calm_now && !input.fullscreen && !input.away;
        self.dragon.step(dt, DragonInput { calm, perch_valid: valid, perch: self.perch_kind, pointer: Some(((pointer.x as i32-rect.left as i32).clamp(i16::MIN as i32,i16::MAX as i32) as i16,(pointer.y as i32-rect.top as i32).clamp(i16::MIN as i32,i16::MAX as i32) as i16)), rapid_pointer: over && rapid, hover: over, clicked: over && input.button, disturbed });
        if self.dragon.state.phase == DragonPhase::Away {
            self.perch_kind=None; self.perch_id=None; self.perch_rect=None;
            self.sprite.hide();
        } else {
            let phase = self.dragon.state.phase;
            let at = position(self.dragon.state, phase, self.perch_point, monitor.map(|m| &m.rect), size);
            self.dragon.draw(&mut self.image, scale);
            self.sprite.show(&self.image, at, 1.0);
            self.sprite.set_clickable(false);
        }
        if self.last_save.elapsed() > Duration::from_secs(120) { self.save_trust(); }
    }

    /// Follows the perch window as it is now (even while it is in front, which makes the perch
    /// invalid) and reports whether it was moved or resized since the last observation.
    /// Taskbar perches are never disturbed.
    fn observe_perch_window(&mut self, desk: &Desk) -> bool {
        if self.perch_kind != Some(PerchKind::Window) { return false; }
        let Some(now) = desk.windows.iter().find(|w| Some(w.id) == self.perch_id).map(|w| w.rect) else { return false };
        let disturbed = self.perch_rect.is_some_and(|before| window_disturbed(before, now, WINDOW_DISTURB_PX));
        self.perch_rect = Some(now);
        self.perch_point = perch_point(now, PerchKind::Window);
        disturbed
    }

    fn scale_for(&mut self, at: (i32,i32), monitor: Option<Rect>) -> usize {
        if monitor.is_some() && monitor != self.scale_monitor {
            let dpi = unsafe { monitor_dpi(MonitorFromPoint(POINT { x: at.0, y: at.1 }, MONITOR_DEFAULTTONEAREST)) };
            self.scale = if dpi >= 192 { 4 } else if dpi >= 144 { 3 } else { 2 };
            self.scale_monitor = monitor;
        }
        self.scale
    }

    pub fn fps(&self) -> Option<f32> {
        match self.dragon.state.phase {
            DragonPhase::Away => None,
            DragonPhase::Perched => Some(8.0),
            DragonPhase::Dazed => Some(6.0),
            _ => Some(30.0),
        }
    }

    fn save_trust(&mut self) {
        self.last_save=Instant::now();
        if let Err(e)=config::write_atomic(&self.trust_path, format!("{:.6}\n", self.dragon.state.trust).as_bytes()) {
            super::host::log(&format!("Saving dragon memory: {e}"));
        }
    }

    pub fn shutdown(&mut self) { self.save_trust(); self.sprite.hide(); }
}

fn position(state: windmill_cat::dragon::DragonState, phase: DragonPhase, perch: (i32,i32), monitor: Option<&Rect>, size: i32) -> (i32,i32) {
    let scale = (size / 24).max(1) as f32;
    let x = perch.0 as f32 - size as f32 * 0.5;
    let y = perch.1 as f32 - size as f32;
    let (mut px, mut py) = match phase {
        DragonPhase::Entering | DragonPhase::Flying => {
            let t = ((state.x-state.start_x)/(state.target_x-state.start_x).abs().max(0.001)).clamp(0.0,1.0);
            let dy=state.target_y-state.start_y;
            let ty = ((state.y-state.start_y)/if dy.abs()<0.001 { 0.001 } else { dy }).clamp(0.0,1.0);
            let source_x = monitor.map_or(x - size as f32, |r| (x - r.w() * 0.12).max(r.l));
            let source_y = monitor.map_or(y - 180.0, |r| r.t - size as f32);
            let descent = ty.max(t * 0.85);
            (source_x + (x - source_x) * t, source_y + (y - source_y) * descent)
        }
        DragonPhase::Startled | DragonPhase::Leaving => {
            let top = monitor.map_or(y - 180.0, |r| r.t - size as f32);
            // The core climbs at 80 units/s for three seconds. Project its motion
            // to the full height of this monitor, including from the taskbar.
            let lift = ((state.target_y - state.y) / 220.0).clamp(0.0, 1.0);
            (x + (state.x - state.target_x) * scale, y + (top - y) * lift)
        }
        DragonPhase::Tumbling | DragonPhase::Dazed => (
            x + (state.x - state.target_x) * scale,
            y + (state.y - state.target_y) * scale,
        ),
        DragonPhase::Perched => (x,y),
        DragonPhase::Away => (x,y),
    };
    if let Some(r) = monitor {
        let allow_edge = matches!(phase, DragonPhase::Entering | DragonPhase::Flying | DragonPhase::Startled | DragonPhase::Leaving);
        px = px.clamp(r.l as i32 as f32-size as f32, (r.r as i32-size) as f32);
        let top = if allow_edge { r.t - size as f32 } else { r.t };
        py = py.clamp(top, (r.b as i32 - size).max(top as i32) as f32);
    }
    (px.round() as i32,py.round() as i32)
}

fn choose_perch(desk: &Desk, primary_only: bool) -> Option<(PerchKind,Option<u64>,Rect)> {
    let win = desk.windows.iter().filter(|w| w.still >= 20.0 && !w.foreground && w.rect.w() >= 180.0).max_by(|a,b| a.still.total_cmp(&b.still));
    if let Some(w)=win { return Some((PerchKind::Window,Some(w.id),w.rect)); }
    desk.monitors.iter().enumerate().find(|(i,_)| !primary_only || *i==0).map(|(_,m)|(PerchKind::Taskbar,None,m.work))
}

fn resolve_perch(desk: &Desk, id: Option<u64>, kind: PerchKind) -> Option<(Rect,PerchKind)> {
    match kind {
        PerchKind::Window => desk.windows.iter().find(|w|Some(w.id)==id && w.still>=2.0 && !w.foreground).map(|w|(w.rect,kind)),
        PerchKind::Taskbar => desk.monitors.first().map(|m|(m.work,kind)),
    }
}

fn perch_point(r: Rect, kind: PerchKind) -> (i32,i32) {
    match kind {
        PerchKind::Window => (r.center().x as i32, r.t as i32),
        PerchKind::Taskbar => (r.center().x as i32, r.b as i32),
    }
}

fn parse_trust(raw: &str) -> Option<f32> {
    raw.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_trust_rejects_non_finite_values_and_clamps_range() {
        assert_eq!(parse_trust("NaN"), None);
        assert_eq!(parse_trust("inf"), None);
        assert_eq!(parse_trust("-2"), Some(0.0));
        assert_eq!(parse_trust("1.5"), Some(1.0));
        assert_eq!(parse_trust("0.42"), Some(0.42));
    }

    #[test]
    fn leave_motion_moves_the_sprite_up_from_its_perch() {
        let mut state = windmill_cat::dragon::Dragon::new(1).state;
        state.target_x = 30.0;
        state.target_y = 14.0;
        state.x = state.target_x;
        state.y = state.target_y - 20.0;
        let monitor = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let perch = (960, 1040);
        let at = position(state, DragonPhase::Leaving, perch, Some(&monitor), 96);
        assert!(at.1 < perch.1 - 96);
        state.y = state.target_y - 220.0;
        assert_eq!(position(state, DragonPhase::Leaving, perch, Some(&monitor), 96).1, -96);
        state.start_x = -12.0;
        state.start_y = 32.0;
        state.x = state.start_x;
        state.y = state.start_y;
        assert_eq!(position(state, DragonPhase::Entering, perch, Some(&monitor), 96).1, -96);
    }
}
