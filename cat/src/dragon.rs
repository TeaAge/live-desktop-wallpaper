//! A tiny, shy pixel dragon. Timing and desktop observations are supplied by the host.
//!
//! The core never reads the clock or desktop: [`Dragon::step`] accepts elapsed seconds and
//! observations, while [`Dragon::draw`] paints crisp integer-scaled pixels into a transparent
//! BGRA [`Image`]. Hosts own scheduling, window selection and pointer hit testing.

use crate::raster::Image;
use crate::world::Rect;

/// A window the dragon sits on that moves or resizes by more than this many pixels on any edge
/// between two observations startles it.
pub const WINDOW_DISTURB_PX: f32 = 4.0;

/// True when the perched window changed position or size by more than `threshold` on any edge.
pub fn window_disturbed(before: Rect, now: Rect, threshold: f32) -> bool {
    (before.l - now.l).abs() > threshold
        || (before.t - now.t).abs() > threshold
        || (before.r - now.r).abs() > threshold
        || (before.b - now.b).abs() > threshold
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragonPhase { Away, Entering, Flying, Perched, Startled, Tumbling, Dazed, Leaving }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerchKind { Window, Taskbar }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragonColor { Moss, Azure, Ember, Lilac, Shiny }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EntryStyle { #[default] Glide, Flutter, Clumsy }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DragonExpression { #[default] Rest, Preen, Doze, Puff }

/// Host observations for one simulation step. Pointer coordinates use sprite-local pixels.
#[derive(Clone, Copy, Debug, Default)]
pub struct DragonInput {
    pub calm: bool,
    pub perch_valid: bool,
    pub perch: Option<PerchKind>,
    pub pointer: Option<(i16, i16)>,
    pub rapid_pointer: bool,
    pub hover: bool,
    pub clicked: bool,
    /// The perched window was moved or resized: startle and flee, like a fast pointer.
    pub disturbed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragonState {
    pub phase: DragonPhase,
    pub color: DragonColor,
    pub x: f32,
    pub y: f32,
    pub trust: f32,
    pub stars: f32,
    pub wing_phase: f32,
    pub shiny: bool,
    /// Flight coordinates in the simulation's nominal 24-pixel units.
    pub start_x: f32,
    pub start_y: f32,
    pub target_x: f32,
    pub target_y: f32,
    pub entry: EntryStyle,
    pub expression: DragonExpression,
}

/// Deterministic behavior core. All times are seconds; visits remain rare by default.
#[derive(Clone, Debug)]
pub struct Dragon {
    pub state: DragonState,
    seed: u64,
    clock: f32,
    next_visit: f32,
    phase_time: f32,
    visit_time: f32,
    calm_time: f32,
    target_perch: Option<PerchKind>,
    frequency: u8,
    hover_time: f32,
    panic: bool,
}

impl Dragon {
    pub fn new(seed: u64) -> Self {
        Self { state: DragonState { phase: DragonPhase::Away, color: DragonColor::Moss, x: 0.0, y: 0.0, trust: 0.0, stars: 0.0, wing_phase: 0.0, shiny: false, start_x: 0.0, start_y: 0.0, target_x: 0.0, target_y: 0.0, entry: EntryStyle::Glide, expression: DragonExpression::Rest }, seed, clock: 0.0, next_visit: 1800.0 + unit(seed) * 5400.0, phase_time: 0.0, visit_time: 0.0, calm_time: 0.0, target_perch: None, frequency: 0, hover_time: 0.0, panic: false }
    }

    /// Set visit frequency: 0 is rare, 1 is occasional, 2 is more frequent.
    pub fn set_frequency(&mut self, frequency: u8) {
        let frequency = frequency.min(2);
        if frequency != self.frequency {
            self.frequency = frequency;
            if self.state.phase == DragonPhase::Away {
                self.next_visit = self.clock + self.visit_interval();
            }
        }
    }

    fn visit_interval(&self) -> f32 {
        let base = 1800.0 + unit(self.seed ^ self.clock.to_bits() as u64) * 5400.0;
        base / (1.0 + self.frequency as f32 * 0.8)
    }

    pub fn state(&self) -> DragonState { self.state }

    /// Advance the dragon. `dt` is clamped to avoid giant jumps after a suspended host.
    pub fn step(&mut self, dt: f32, input: DragonInput) {
        let dt = dt.clamp(0.0, 0.25);
        self.clock += dt;
        self.phase_time += dt;
        self.state.wing_phase += dt * 13.0;
        if input.calm { self.calm_time += dt; } else { self.calm_time = (self.calm_time - dt * 2.0).max(0.0); }
        let calm_visit = input.calm && !matches!(self.state.phase, DragonPhase::Away | DragonPhase::Leaving);
        if calm_visit {
            self.state.trust = (self.state.trust + dt * 0.00008).min(1.0);
        } else if !input.calm {
            self.state.trust = (self.state.trust - dt * 0.00003).max(0.0);
        }
        if self.state.phase == DragonPhase::Away && self.clock >= self.next_visit && input.calm {
            self.begin_visit(input);
        }
        match self.state.phase {
            DragonPhase::Away => {},
            DragonPhase::Entering => {
                self.fly_to(dt, if self.state.entry == EntryStyle::Glide { 15.0 } else { 14.0 });
                if self.state.entry == EntryStyle::Flutter { self.state.y += (self.clock * 8.0).sin() * dt * 1.6; }
                if self.phase_time > 2.8 { self.state.phase = DragonPhase::Flying; self.phase_time = 0.0; }
            }
            DragonPhase::Flying => {
                let speed = if self.state.entry == EntryStyle::Glide { 14.0 } else if self.state.entry == EntryStyle::Flutter { 17.0 } else { 42.0 };
                self.fly_to(dt, speed);
                if self.state.entry == EntryStyle::Flutter { self.state.y += (self.clock * 8.0).sin() * dt * 1.8; }
                if self.state.entry == EntryStyle::Clumsy && self.phase_time > 1.2 {
                    self.state.x = self.state.target_x;
                    self.state.y = self.state.target_y + 7.0;
                    self.state.phase = DragonPhase::Tumbling;
                    self.phase_time = 0.0;
                } else if self.phase_time > 2.0 {
                    self.state.phase = DragonPhase::Perched;
                    self.phase_time = 0.0;
                    self.state.x = self.state.target_x;
                    self.state.y = self.state.target_y;
                }
            }
            DragonPhase::Perched => {
                self.visit_time += dt;
                let t = self.visit_time % 24.0;
                self.state.expression = if (18.0..20.0).contains(&t) { DragonExpression::Puff }
                    else if (12.0..14.0).contains(&t) { DragonExpression::Preen }
                    else if (6.0..10.0).contains(&t) { DragonExpression::Doze }
                    else { DragonExpression::Rest };
                if input.hover { self.hover_time += dt; } else { self.hover_time = (self.hover_time - dt * 2.0).max(0.0); }
                if input.disturbed { self.panic = true; self.state.phase = DragonPhase::Startled; self.phase_time = 0.0; }
                else if !input.perch_valid { self.state.phase = DragonPhase::Leaving; self.phase_time = 0.0; }
                else if input.rapid_pointer { self.panic = true; self.state.phase = DragonPhase::Startled; self.phase_time = 0.0; }
                else if input.clicked || self.hover_time > 0.65 { self.panic = false; self.state.phase = DragonPhase::Leaving; self.phase_time = 0.0; }
                else if self.visit_time > 50.0 + self.state.trust * 100.0 { self.state.phase = DragonPhase::Leaving; self.phase_time = 0.0; }
            }
            DragonPhase::Startled => {
                self.state.y -= dt * 80.0;
                self.state.x += (self.clock * 15.0).sin() * dt * 8.0;
                if self.phase_time > 0.55 {
                    if self.panic { self.state.phase = DragonPhase::Leaving; self.panic = false; }
                    else { self.state.phase = DragonPhase::Tumbling; }
                    self.phase_time = 0.0;
                }
            }
            DragonPhase::Tumbling => {
                self.state.y += dt * (20.0 + self.phase_time * 26.0);
                if self.phase_time > 0.8 { self.state.phase = DragonPhase::Dazed; self.phase_time = 0.0; self.state.stars = 2.0; }
            }
            DragonPhase::Dazed => {
                self.state.stars = (self.state.stars - dt).max(0.0);
                self.state.x = approach(self.state.x, self.state.target_x, dt * 18.0);
                self.state.y = approach(self.state.y, self.state.target_y, dt * 18.0);
                if self.phase_time > 1.8 && (self.state.x-self.state.target_x).abs() < 1.0 && (self.state.y-self.state.target_y).abs() < 1.0 { self.state.phase = DragonPhase::Perched; self.phase_time = 0.0; }
            }
            DragonPhase::Leaving => {
                self.state.y -= dt * 80.0;
                self.state.x += (self.clock * 4.0).sin() * dt * 3.0;
                if self.phase_time > 3.0 { self.state.phase = DragonPhase::Away; self.phase_time = 0.0; self.visit_time = 0.0; self.next_visit = self.clock + self.visit_interval(); }
            }
        }
    }

    fn begin_visit(&mut self, input: DragonInput) {
        self.state.phase = DragonPhase::Entering; self.phase_time = 0.0; self.visit_time = 0.0;
        self.target_perch = input.perch.or(Some(PerchKind::Window));
        let h = mix(self.seed ^ self.clock.to_bits() as u64);
        self.state.color = match h % 20 { 0 => DragonColor::Shiny, 1..=4 => DragonColor::Azure, 5..=9 => DragonColor::Ember, 10..=14 => DragonColor::Lilac, _ => DragonColor::Moss };
        self.state.shiny = self.state.color == DragonColor::Shiny;
        self.state.entry = match h % 6 { 0 => EntryStyle::Clumsy, 1 | 2 => EntryStyle::Flutter, _ => EntryStyle::Glide };
        self.state.expression = DragonExpression::Rest;
        self.state.start_x = -12.0; self.state.start_y = 25.0 + unit(h) * 12.0;
        self.state.target_x = 18.0 + unit(h.rotate_left(17)) * 30.0;
        self.state.target_y = if self.target_perch == Some(PerchKind::Taskbar) { 40.0 } else { 14.0 };
        self.state.x = self.state.start_x; self.state.y = self.state.start_y;
    }

    fn fly_to(&mut self, dt: f32, speed: f32) {
        let dx = self.state.target_x - self.state.x;
        let dy = self.state.target_y - self.state.y;
        let d = (dx * dx + dy * dy).sqrt().max(0.001);
        self.state.x += dx / d * speed * dt;
        self.state.y += dy / d * speed * dt;
    }

    /// Draw one nominal 24×24 sprite, enlarged with nearest-neighbor integer scaling.
    /// `scale` is clamped to 1..16. Output pixels are premultiplied BGRA.
    pub fn draw(&self, out: &mut Image, scale: usize) {
        let scale = scale.clamp(1, 16);
        let (w,h) = (24*scale,24*scale);
        out.w=w; out.h=h; out.px.resize(w*h*4,0); out.px.fill(0);
        let mut small = [[0u8;4]; 24*24];
        let palette = match self.state.color {
            DragonColor::Moss => ([70,155,83],[40,102,55],[224,192,132]),
            DragonColor::Azure => ([74,151,202],[40,91,145],[236,216,154]),
            DragonColor::Ember => ([222,111,58],[147,61,40],[250,207,120]),
            DragonColor::Lilac => ([171,119,197],[104,70,143],[242,208,172]),
            DragonColor::Shiny => ([80,207,203],[39,131,166],[255,239,145]),
        };
        let (body, shade, belly) = palette;
        let mut put = |x:i32,y:i32,c:[u8;3]| { if x>=0 && y>=0 && x<24 && y<24 { let i=y as usize*24+x as usize; small[i]=[c[2],c[1],c[0],255]; } };
        let flap = (self.state.wing_phase.sin().abs()*2.0) as i32;
        // Tail, feet and folded/flying wings.
        for i in 0..5 { put(5-i,14+i/2,shade); }
        for (x,y) in [(7,17),(8,17),(15,17),(16,17)] { put(x,y,shade); }
        let wing_y = match self.state.phase {
            DragonPhase::Entering | DragonPhase::Flying | DragonPhase::Startled | DragonPhase::Tumbling | DragonPhase::Leaving => 9-flap,
            DragonPhase::Dazed if self.state.stars > 0.0 => 10-flap,
            DragonPhase::Perched => 11-flap,
            _ => 11,
        };
        for x in 7..11 { for y in wing_y..14 { if x+y%2<14 { put(x,y,shade); } } }
        for x in 14..18 { for y in wing_y..14 { if x-y%2>11 { put(x,y,shade); } } }
        if self.state.expression == DragonExpression::Preen { put(12,12,belly); put(13,11,belly); }
        if self.state.expression == DragonExpression::Puff {
            let puff = [185,218,228];
            put(20,7,puff); put(21,6,puff); put(22,7,puff); put(22,8,puff);
        }
        // Softly rounded body/head, with lighter belly.
        for y in 8..18 { for x in 7..18 { let dx=x-12; let dy=y-13; if dx*dx*2+dy*dy<=65 { put(x,y,body); if y>=14 && (x-12).abs()<3 { put(x,y,belly); } } } }
        for y in 5..12 { for x in 10..18 { let dx=x-14; let dy=y-8; if dx*dx+dy*dy<=17 { put(x,y,body); } } }
        // Horns and snout.
        put(11,5,belly); put(12,4,belly); put(16,5,belly); put(17,4,belly);
        put(17,9,belly); put(18,9,belly); put(17,10,belly);
        if self.state.expression == DragonExpression::Doze {
            put(12,8,[25,31,42]); put(13,8,[25,31,42]); put(16,8,[25,31,42]); put(17,8,[25,31,42]);
        } else {
            put(12,7,[255,255,255]); put(16,7,[255,255,255]); put(12,8,[25,31,42]); put(16,8,[25,31,42]);
        }
        if self.state.shiny { put(6,5,[255,236,133]); put(19,5,[255,236,133]); }
        if self.state.stars>0.0 { put(19,3,[255,232,92]); put(21,5,[255,232,92]); put(19,7,[255,232,92]); }
        drop(put);
        for y in 0..24 { for x in 0..24 { let p=small[y*24+x]; if p[3]!=0 { for sy in 0..scale { for sx in 0..scale { let i=((y*scale+sy)*w+x*scale+sx)*4; out.px[i..i+4].copy_from_slice(&p); } } } } }
    }
}

fn mix(mut x:u64)->u64 { x^=x>>30; x=x.wrapping_mul(0xbf58476d1ce4e5b9); x^=x>>27; x=x.wrapping_mul(0x94d049bb133111eb); x^(x>>31) }
fn unit(x:u64)->f32 { (mix(x)>>40) as f32 / 16_777_216.0 }

fn approach(x:f32, target:f32, step:f32)->f32 { if x<target { (x+step).min(target) } else { (x-step).max(target) } }

#[cfg(test)]
mod tests {
    use super::*;

    fn perch(d: &mut Dragon) {
        d.state.phase = DragonPhase::Perched;
        d.state.x = d.state.target_x;
        d.state.y = d.state.target_y;
    }
    #[test] fn visits_are_rare_and_deterministic() {
        let mut a=Dragon::new(9); let mut b=Dragon::new(9);
        for _ in 0..100 { let i=DragonInput{calm:true,perch_valid:true,perch:Some(PerchKind::Window),..Default::default()}; a.step(0.25,i); b.step(0.25,i); assert_eq!(a.state,b.state); }
        assert_eq!(a.state.phase,DragonPhase::Away);
    }
    #[test] fn sprite_is_crisp_scaled_and_transparent() {
        let d=Dragon::new(1); let mut img=Image::default(); d.draw(&mut img,3);
        assert_eq!((img.w,img.h),(72,72)); assert_eq!(img.alpha(0,0),0);
        assert!(img.px.chunks_exact(4).any(|p|p[3]==255));
        for y in 0..24 { for x in 0..24 { let p=&img.px[(y*3*72+x*3)*4..][..4]; for sy in 0..3 { for sx in 0..3 { assert_eq!(p,&img.px[((y*3+sy)*72+x*3+sx)*4..][..4]); } } } }
    }
    #[test] fn rapid_pointer_causes_startle_then_flight_away() {
        let mut d=Dragon::new(4); d.begin_visit(DragonInput{perch:Some(PerchKind::Window),..Default::default()});
        perch(&mut d);
        d.step(0.05,DragonInput{perch_valid:true,rapid_pointer:true,..Default::default()}); assert_eq!(d.state.phase,DragonPhase::Startled);
        for _ in 0..20 { if d.state.phase != DragonPhase::Startled { break; } d.step(0.05,DragonInput{perch_valid:true,..Default::default()}); }
        assert_eq!(d.state.phase,DragonPhase::Leaving);
        assert!(d.state.y < d.state.target_y-40.0);
        for _ in 0..13 { d.step(0.25,DragonInput{perch_valid:true,..Default::default()}); }
        assert_eq!(d.state.phase,DragonPhase::Away);
    }

    #[test] fn startle_to_departure_keeps_position_continuous() {
        let mut d=Dragon::new(4); d.begin_visit(DragonInput{perch:Some(PerchKind::Window),..Default::default()});
        perch(&mut d);
        d.step(0.05,DragonInput{perch_valid:true,rapid_pointer:true,..Default::default()});
        for _ in 0..5 { d.step(0.05,DragonInput{perch_valid:true,..Default::default()}); }
        assert_eq!(d.state.phase,DragonPhase::Startled);
        let mut y=d.state.y;
        while d.state.phase == DragonPhase::Startled { y=d.state.y; d.step(0.05,DragonInput{perch_valid:true,..Default::default()}); }
        assert_eq!(d.state.phase,DragonPhase::Leaving);
        assert!((d.state.y-y).abs()<10.0);
    }

    #[test] fn dazed_recovery_moves_towards_perch_without_a_snap() {
        let mut d=Dragon::new(4); d.begin_visit(DragonInput{perch:Some(PerchKind::Window),..Default::default()});
        d.state.phase=DragonPhase::Dazed; d.state.x=d.state.target_x+12.0; d.state.y=d.state.target_y+20.0; d.state.stars=2.0;
        let before=(d.state.x,d.state.y);
        d.step(0.1,DragonInput{perch_valid:true,..Default::default()});
        assert!(d.state.x<before.0 && d.state.y<before.1);
        for _ in 0..100 { d.step(0.05,DragonInput{perch_valid:true,..Default::default()}); }
        assert_eq!(d.state.phase,DragonPhase::Perched);
        assert!((d.state.x-d.state.target_x).abs()<0.01 && (d.state.y-d.state.target_y).abs()<0.01);
    }

    #[test] fn leaving_keeps_climbing_until_it_is_gone() {
        let mut d=Dragon::new(4); d.begin_visit(DragonInput{perch:Some(PerchKind::Window),..Default::default()});
        d.state.phase=DragonPhase::Leaving; d.state.y=d.state.target_y; let y=d.state.y;
        d.step(0.25,DragonInput{perch_valid:true,..Default::default()});
        assert_eq!(d.state.phase,DragonPhase::Leaving); assert!(d.state.y<y-15.0);
        for _ in 0..12 { d.step(0.25,DragonInput{perch_valid:true,..Default::default()}); }
        assert_eq!(d.state.phase,DragonPhase::Away);
    }

    #[test] fn entry_styles_are_deterministic_and_crash_recovers() {
        let mut styles = [false; 3];
        let mut found_crash = false;
        for seed in 0..64 {
            let mut d=Dragon::new(seed);
            d.begin_visit(DragonInput{perch:Some(PerchKind::Window),..Default::default()});
            styles[d.state.entry as usize]=true;
            if d.state.entry == EntryStyle::Clumsy && !found_crash {
                found_crash = true;
                d.state.phase=DragonPhase::Flying;
                for _ in 0..5 { d.step(0.25,DragonInput{perch_valid:true,..Default::default()}); }
                assert_eq!(d.state.phase,DragonPhase::Tumbling);
                for _ in 0..5 { d.step(0.25,DragonInput{perch_valid:true,..Default::default()}); }
                assert_eq!(d.state.phase,DragonPhase::Dazed);
                for _ in 0..100 { d.step(0.05,DragonInput{perch_valid:true,..Default::default()}); }
                assert_eq!(d.state.phase,DragonPhase::Perched);
            }
        }
        assert!(found_crash && styles.into_iter().all(|seen|seen));
    }

    #[test] fn moving_or_resizing_the_perch_window_startles_then_flees() {
        let before = Rect::new(300.0, 200.0, 900.0, 700.0);
        let moved = Rect::new(340.0, 230.0, 940.0, 730.0);
        let resized = Rect::new(300.0, 200.0, 900.0, 760.0);
        assert!(window_disturbed(before, moved, WINDOW_DISTURB_PX));
        assert!(window_disturbed(before, resized, WINDOW_DISTURB_PX));
        let mut d=Dragon::new(4); d.begin_visit(DragonInput{perch:Some(PerchKind::Window),..Default::default()});
        perch(&mut d);
        // The window is now in the foreground and still resets, so the perch is invalid as well.
        d.step(0.05,DragonInput{perch_valid:false,disturbed:true,..Default::default()});
        assert_eq!(d.state.phase,DragonPhase::Startled);
        for _ in 0..30 { if d.state.phase != DragonPhase::Startled { break; } d.step(0.05,DragonInput{perch_valid:false,..Default::default()}); }
        assert_eq!(d.state.phase,DragonPhase::Leaving);
        assert!(d.state.y < d.state.target_y-40.0);
    }

    #[test] fn tiny_window_jitter_does_not_startle_a_perched_dragon() {
        let before = Rect::new(300.0, 200.0, 900.0, 700.0);
        let jittered = Rect::new(301.0, 199.0, 901.0, 701.0);
        assert!(!window_disturbed(before, jittered, WINDOW_DISTURB_PX));
        let mut d=Dragon::new(4); d.begin_visit(DragonInput{perch:Some(PerchKind::Window),..Default::default()});
        perch(&mut d);
        for _ in 0..20 { d.step(0.05,DragonInput{perch_valid:true,disturbed:window_disturbed(before,jittered,WINDOW_DISTURB_PX),..Default::default()}); }
        assert_eq!(d.state.phase,DragonPhase::Perched);
    }

    #[test] fn hover_has_a_grace_period_and_click_leaves_immediately() {
        let mut d=Dragon::new(7);
        d.begin_visit(DragonInput{perch:Some(PerchKind::Window),..Default::default()});
        perch(&mut d);
        for _ in 0..5 { d.step(0.05,DragonInput{perch_valid:true,hover:true,..Default::default()}); }
        assert_eq!(d.state.phase,DragonPhase::Perched);
        d.step(0.05,DragonInput{perch_valid:true,clicked:true,..Default::default()});
        assert_eq!(d.state.phase,DragonPhase::Leaving);
    }
}
