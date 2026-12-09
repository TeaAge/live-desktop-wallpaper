//! Her paw on the real mouse pointer: whether she may push it, and how far.
//!
//! The cat never moves anything herself. When her paw meets the pointer she only *asks*, with a
//! [`Nudge`]. The host collects [`Facts`] about the computer and the person, [`may_push`]
//! decides, and [`Paw`] turns an allowed nudge into a few small positions for the host to put
//! the pointer at. The person always wins: if the pointer is anywhere else than where it was
//! last put, or a button or key goes down, the push is over.
//!
//! The rule throughout: **when in doubt, leave the pointer alone.** [`Facts::default`] forbids
//! everything, so a fact the host cannot find out counts against the push.
//!
//! Nothing here sends a click or a key; there is no way to ask for one.

use crate::world::Rect;

/// What she asks for when her paw meets the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nudge {
    /// The way the paw goes: -1 left, +1 right.
    pub dir: f32,
    /// How hard, 0..1.
    pub strength: f32,
    /// One swipe (1), or a few small taps as with a toy (2 or 3).
    pub taps: u8,
}

/// The shortest and the longest push, in pixels at 100 % scaling.
pub const SHORTEST: f32 = 40.0;
pub const LONGEST: f32 = 120.0;
/// Seconds between two pushes at the least.
pub const REST: f32 = 8.0 * 60.0;
/// Seconds of peace after a push the person reacted to.
pub const REST_AFTER_REACTION: f32 = 30.0 * 60.0;
/// The pointer counts as slow below this speed (pixels a second at 100 % scaling).
pub const SLOW: f32 = 90.0;
/// How long it must have been slow (s).
pub const SLOW_FOR: f32 = 0.35;
/// Seconds without a key.
pub const QUIET_KEYS: f32 = 10.0;
/// Seconds without a mouse button.
pub const QUIET_BUTTONS: f32 = 1.5;
/// One tap moves the pointer for this long, then pauses (s). Her paw keeps the same time.
pub const TAP_MOVE: f32 = 0.16;
pub const TAP_PAUSE: f32 = 0.24;
/// Seconds after a push in which moving the pointer counts as a reaction.
const WATCH: f64 = 4.0;
/// A move this large (pixels at 100 %) in that time is a reaction.
const REACTION: f32 = 12.0;
/// A gap between two looks longer than this ends a push (s): the computer stalled or slept, and
/// the pointer must not jump afterwards.
const STALL: f64 = 0.25;

/// Everything that can forbid a push, as plain data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facts {
    /// The setting "The cat may push the mouse pointer".
    pub enabled: bool,
    /// A mouse button is down, or was a moment ago: dragging, drawing, selecting.
    pub button: bool,
    /// Pointer speed now, pixels a second at 100 % scaling.
    pub speed: f32,
    /// Seconds the pointer has been slow.
    pub slow_for: f32,
    /// Seconds since the last key.
    pub since_key: f32,
    /// A fullscreen program or a game is in front.
    pub fullscreen: bool,
    /// The system says the person is open to interruptions: no fullscreen program, no
    /// presentation, no quiet hours.
    pub interruptible: bool,
    /// A remote session, or someone is controlling this one from outside.
    pub remote: bool,
    /// The camera, the microphone or screen capture is in use: a call, a recording, maybe a
    /// shared screen.
    pub on_air: bool,
    /// The pointer is shown and nothing holds it: not captured, not confined to a part of the
    /// screen, no menu open, no window being moved.
    pub pointer_free: bool,
    /// A tool that helps with the pointer or reads the screen is on (mouse keys, screen reader).
    pub assistive: bool,
    /// The person has been told about this, or can be told right now.
    pub explainable: bool,
    /// Seconds since the last push, if there was one.
    pub since_push: Option<f32>,
    /// The person reacted to the last push.
    pub reacted: bool,
}

impl Default for Facts {
    /// Nothing is known, so nothing is allowed.
    fn default() -> Facts {
        Facts {
            enabled: false,
            button: true,
            speed: f32::INFINITY,
            slow_for: 0.0,
            since_key: 0.0,
            fullscreen: true,
            interruptible: false,
            remote: true,
            on_air: true,
            pointer_free: false,
            assistive: true,
            explainable: false,
            since_push: Some(0.0),
            reacted: true,
        }
    }
}

/// Why she may not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    SwitchedOff,
    ButtonHeld,
    PointerMoving,
    Typing,
    Fullscreen,
    DoNotDisturb,
    Remote,
    OnAir,
    PointerTaken,
    Assistive,
    CannotExplain,
    TooSoon,
}

/// May she push the pointer now? Every rule has to agree.
pub fn may_push(f: &Facts) -> Result<(), Refusal> {
    // Written so that a number that is not a number refuses too.
    let slow = f.speed < SLOW && f.slow_for >= SLOW_FOR;
    let quiet = f.since_key >= QUIET_KEYS;
    let rest = if f.reacted { REST_AFTER_REACTION } else { REST };
    let rested = match f.since_push {
        None => true,
        Some(t) => t >= rest,
    };
    let rules = [
        (f.enabled, Refusal::SwitchedOff),
        (!f.button, Refusal::ButtonHeld),
        (slow, Refusal::PointerMoving),
        (quiet, Refusal::Typing),
        (!f.fullscreen, Refusal::Fullscreen),
        (f.interruptible, Refusal::DoNotDisturb),
        (!f.remote, Refusal::Remote),
        (!f.on_air, Refusal::OnAir),
        (f.pointer_free, Refusal::PointerTaken),
        (!f.assistive, Refusal::Assistive),
        (f.explainable, Refusal::CannotExplain),
        (rested, Refusal::TooSoon),
    ];
    match rules.iter().find(|r| !r.0) {
        Some(&(_, why)) => Err(why),
        None => Ok(()),
    }
}

/// How far a nudge goes in all, in screen pixels.
pub fn distance(strength: f32, scale: f32) -> f32 {
    let k = if strength.is_finite() { strength.clamp(0.0, 1.0) } else { 0.0 };
    (SHORTEST + (LONGEST - SHORTEST) * k) * scale.clamp(1.0, 5.0)
}

/// A push under way.
#[derive(Clone, Copy, Debug)]
struct Push {
    from: (f32, f32),
    by: (f32, f32),
    taps: u8,
    t: f32,
    /// Where the pointer was last put; anywhere else means the person moved it.
    put: (i32, i32),
}

impl Push {
    /// The share of the way done `t` seconds in.
    fn done(&self) -> f32 {
        let beat = TAP_MOVE + TAP_PAUSE;
        let whole = (self.t / beat).floor();
        let part = ((self.t - whole * beat) / TAP_MOVE).clamp(0.0, 1.0);
        // Fast off the paw, slowing down.
        let part = 1.0 - (1.0 - part) * (1.0 - part);
        ((whole + part) / self.taps as f32).min(1.0)
    }

    fn over(&self) -> bool {
        self.t >= (self.taps - 1) as f32 * (TAP_MOVE + TAP_PAUSE) + TAP_MOVE
    }
}

/// What the host sees of the mouse and keyboard in one frame.
#[derive(Clone, Copy, Debug)]
pub struct Hand {
    /// Pointer position, screen pixels.
    pub pointer: (i32, i32),
    /// Any mouse button is down.
    pub button: bool,
    /// Seconds since the last key.
    pub since_key: f32,
    /// Screen scaling where the pointer is (1 = 100 %).
    pub scale: f32,
}

/// Keeps an eye on the pointer, carries out allowed pushes and remembers when the last was.
#[derive(Debug, Default)]
pub struct Paw {
    last: Option<f64>,
    reacted: bool,
    push: Option<Push>,
    /// Where a finished push left the pointer, and until when moving it is a reaction to it.
    watching: Option<((i32, i32), f64)>,
    seen: Option<((i32, i32), f64)>,
    speed: f32,
    slow_since: Option<f64>,
    button_at: Option<f64>,
}

impl Paw {
    /// A push is under way.
    pub fn pushing(&self) -> bool {
        self.push.is_some()
    }

    /// Her paw met the pointer. `facts` is what the host found out; the pointer's speed, the
    /// buttons of the last moments and the time since the last push are filled in here.
    /// `area` is the screen the pointer is on: it never leaves it.
    pub fn strike(&mut self, now: f64, nudge: Nudge, hand: &Hand, area: Rect, facts: Facts) -> Result<(), Refusal> {
        let seen = self.seen.is_some_and(|(_, t)| now - t < 1.0);
        let f = Facts {
            button: facts.button || hand.button || self.button_at.is_some_and(|t| now - t < QUIET_BUTTONS as f64),
            // Without a recent look at the pointer, its speed is not known.
            speed: if seen { self.speed } else { f32::INFINITY },
            slow_for: self.slow_since.filter(|_| seen).map(|t| (now - t) as f32).unwrap_or(0.0),
            since_key: facts.since_key.min(hand.since_key),
            since_push: self.last.map(|t| (now - t) as f32),
            reacted: self.reacted,
            ..facts
        };
        if self.pushing() {
            return Err(Refusal::TooSoon);
        }
        may_push(&f)?;
        let at = hand.pointer;
        let dir = if nudge.dir < 0.0 { -1.0 } else { 1.0 };
        let far = distance(nudge.strength, hand.scale);
        // Sideways and a little up, as a paw flicks something.
        let (dx, dy) = (dir * far * 0.94, -far * 0.34);
        let x = (at.0 as f32 + dx).clamp(area.l, (area.r - 1.0).max(area.l));
        let y = (at.1 as f32 + dy).clamp(area.t, (area.b - 1.0).max(area.t));
        if !area.contains(crate::math::v2(at.0 as f32, at.1 as f32)) {
            return Err(Refusal::PointerTaken);
        }
        let from = (at.0 as f32, at.1 as f32);
        self.push = Some(Push { from, by: (x - from.0, y - from.1), taps: nudge.taps.clamp(1, 3), t: 0.0, put: at });
        self.last = Some(now);
        self.reacted = false;
        self.watching = None;
        Ok(())
    }

    /// Call every frame. Returns where to put the pointer, if she is pushing it.
    pub fn tick(&mut self, now: f64, dt: f32, hand: &Hand) -> Option<(i32, i32)> {
        let p = hand.pointer;
        let apart = |a: (i32, i32), b: (i32, i32)| (((a.0 - b.0) as f32).powi(2) + ((a.1 - b.1) as f32).powi(2)).sqrt();
        let scale = hand.scale.max(0.5);
        let stalled = self.seen.is_none_or(|(_, t)| now - t > STALL);
        if let Some((last, t)) = self.seen {
            let step = (now - t) as f32;
            if step > 0.0 {
                self.speed = apart(p, last) / scale / step.max(0.008);
                // Her own push does not count as the person moving.
                if self.speed >= SLOW && !self.pushing() {
                    self.slow_since = None;
                } else if self.slow_since.is_none() {
                    self.slow_since = Some(now);
                }
            }
        }
        self.seen = Some((p, now));
        if hand.button {
            self.button_at = Some(now);
        }

        if stalled {
            self.push = None;
        }
        if let Some(mut push) = self.push {
            // The person always wins: they moved the mouse, pressed a button or typed.
            let theirs = apart(p, push.put) > 1.5;
            if theirs || hand.button || hand.since_key < 0.5 {
                self.push = None;
                self.reacted = true;
                return None;
            }
            push.t += dt.max(0.0);
            let k = push.done();
            let to = ((push.from.0 + push.by.0 * k).round() as i32, (push.from.1 + push.by.1 * k).round() as i32);
            let moved = to != push.put;
            push.put = to;
            if push.over() {
                self.push = None;
                self.watching = Some((to, now + WATCH));
            } else {
                self.push = Some(push);
            }
            return moved.then_some(to);
        }
        if let Some((spot, until)) = self.watching {
            if now > until {
                self.watching = None;
            } else if apart(p, spot) / scale > REACTION {
                self.reacted = true;
                self.watching = None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything in order.
    fn fine() -> Facts {
        Facts {
            enabled: true,
            button: false,
            speed: 0.0,
            slow_for: 3.0,
            since_key: 600.0,
            fullscreen: false,
            interruptible: true,
            remote: false,
            on_air: false,
            pointer_free: true,
            assistive: false,
            explainable: true,
            since_push: None,
            reacted: false,
        }
    }

    const SCREEN: Rect = Rect { l: 0.0, t: 0.0, r: 1920.0, b: 1080.0 };

    fn hand(x: i32, y: i32) -> Hand {
        Hand { pointer: (x, y), button: false, since_key: 600.0, scale: 1.0 }
    }

    /// Look at a resting pointer for a second.
    fn settle(paw: &mut Paw, now: &mut f64, h: &Hand) {
        for _ in 0..30 {
            *now += 1.0 / 30.0;
            assert_eq!(paw.tick(*now, 1.0 / 30.0, h), None);
        }
    }

    /// Let a push run its course, moving the pointer as asked; returns the positions.
    fn run(paw: &mut Paw, now: &mut f64, h: &mut Hand) -> Vec<(i32, i32)> {
        let mut way = Vec::new();
        for _ in 0..90 {
            *now += 1.0 / 30.0;
            if let Some(p) = paw.tick(*now, 1.0 / 30.0, h) {
                h.pointer = p;
                way.push(p);
            }
        }
        way
    }

    fn nudge(strength: f32, taps: u8) -> Nudge {
        Nudge { dir: 1.0, strength, taps }
    }

    #[test]
    fn allowed_only_when_nothing_speaks_against_it() {
        assert_eq!(may_push(&fine()), Ok(()));
    }

    #[test]
    fn knowing_nothing_means_no() {
        assert!(may_push(&Facts::default()).is_err());
        // And each unknown on its own is enough.
        let d = Facts::default();
        let each = [
            Facts { enabled: d.enabled, ..fine() },
            Facts { button: d.button, ..fine() },
            Facts { speed: d.speed, ..fine() },
            Facts { slow_for: d.slow_for, ..fine() },
            Facts { since_key: d.since_key, ..fine() },
            Facts { fullscreen: d.fullscreen, ..fine() },
            Facts { interruptible: d.interruptible, ..fine() },
            Facts { remote: d.remote, ..fine() },
            Facts { on_air: d.on_air, ..fine() },
            Facts { pointer_free: d.pointer_free, ..fine() },
            Facts { assistive: d.assistive, ..fine() },
            Facts { explainable: d.explainable, ..fine() },
            Facts { since_push: d.since_push, ..fine() },
        ];
        for (i, f) in each.iter().enumerate() {
            assert!(may_push(f).is_err(), "unknown number {i} allowed a push");
        }
    }

    #[test]
    fn every_rule_refuses() {
        let cases = [
            (Facts { enabled: false, ..fine() }, Refusal::SwitchedOff),
            (Facts { button: true, ..fine() }, Refusal::ButtonHeld),
            (Facts { speed: 900.0, ..fine() }, Refusal::PointerMoving),
            (Facts { slow_for: 0.1, ..fine() }, Refusal::PointerMoving),
            (Facts { speed: f32::NAN, ..fine() }, Refusal::PointerMoving),
            (Facts { since_key: 2.0, ..fine() }, Refusal::Typing),
            (Facts { since_key: f32::NAN, ..fine() }, Refusal::Typing),
            (Facts { fullscreen: true, ..fine() }, Refusal::Fullscreen),
            (Facts { interruptible: false, ..fine() }, Refusal::DoNotDisturb),
            (Facts { remote: true, ..fine() }, Refusal::Remote),
            (Facts { on_air: true, ..fine() }, Refusal::OnAir),
            (Facts { pointer_free: false, ..fine() }, Refusal::PointerTaken),
            (Facts { assistive: true, ..fine() }, Refusal::Assistive),
            (Facts { explainable: false, ..fine() }, Refusal::CannotExplain),
            (Facts { since_push: Some(60.0), ..fine() }, Refusal::TooSoon),
            (Facts { since_push: Some(REST + 1.0), reacted: true, ..fine() }, Refusal::TooSoon),
        ];
        for (f, why) in cases {
            assert_eq!(may_push(&f), Err(why), "{f:?}");
        }
        assert_eq!(may_push(&Facts { since_push: Some(REST + 1.0), ..fine() }), Ok(()));
        assert_eq!(may_push(&Facts { since_push: Some(REST_AFTER_REACTION + 1.0), reacted: true, ..fine() }), Ok(()));
    }

    #[test]
    fn a_push_is_short_and_scales_with_the_screen() {
        assert_eq!(distance(0.0, 1.0), SHORTEST);
        assert_eq!(distance(1.0, 1.0), LONGEST);
        assert_eq!(distance(7.0, 1.0), LONGEST);
        assert_eq!(distance(f32::NAN, 1.0), SHORTEST);
        assert_eq!(distance(1.0, 1.5), LONGEST * 1.5);
        for (scale, taps) in [(1.0f32, 1u8), (1.5, 3), (2.0, 2), (1.0, 200)] {
            let (mut paw, mut now) = (Paw::default(), 100.0);
            let mut h = Hand { scale, ..hand(500, 500) };
            settle(&mut paw, &mut now, &h);
            paw.strike(now, nudge(1.0, taps), &h, SCREEN, fine()).unwrap();
            let way = run(&mut paw, &mut now, &mut h);
            assert!(!way.is_empty() && !paw.pushing());
            for p in &way {
                let d = (((p.0 - 500).pow(2) + (p.1 - 500).pow(2)) as f32).sqrt();
                assert!(d <= LONGEST * scale + 1.5, "{d} px at {scale}");
            }
            let end = *way.last().unwrap();
            let d = (((end.0 - 500).pow(2) + (end.1 - 500).pow(2)) as f32).sqrt();
            assert!((d - LONGEST * scale).abs() < 2.0, "ends {d} px away");
        }
    }

    #[test]
    fn the_pointer_stays_on_its_screen() {
        let (mut paw, mut now) = (Paw::default(), 100.0);
        let mut h = hand(1915, 3);
        settle(&mut paw, &mut now, &h);
        paw.strike(now, nudge(1.0, 1), &h, SCREEN, fine()).unwrap();
        for p in run(&mut paw, &mut now, &mut h) {
            assert!(p.0 < 1920 && p.1 >= 0, "{p:?}");
        }
    }

    #[test]
    fn the_person_always_wins() {
        let (mut paw, mut now) = (Paw::default(), 100.0);
        let mut h = hand(500, 500);
        settle(&mut paw, &mut now, &h);
        paw.strike(now, nudge(1.0, 3), &h, SCREEN, fine()).unwrap();
        now += 0.03;
        h.pointer = paw.tick(now, 0.03, &h).expect("first step");
        // Their hand moves the mouse a few pixels: over, at once and for good.
        h.pointer.0 -= 4;
        assert!(run(&mut paw, &mut now, &mut h).is_empty());
        assert!(!paw.pushing());
        // And she leaves them alone much longer.
        now += (REST + 5.0) as f64;
        settle(&mut paw, &mut now, &h);
        assert_eq!(paw.strike(now, nudge(1.0, 1), &h, SCREEN, fine()), Err(Refusal::TooSoon));
        now += REST_AFTER_REACTION as f64;
        settle(&mut paw, &mut now, &h);
        assert_eq!(paw.strike(now, nudge(1.0, 1), &h, SCREEN, fine()), Ok(()));
    }

    #[test]
    fn after_a_stall_the_pointer_does_not_jump() {
        let (mut paw, mut now, h) = (Paw::default(), 0.0, hand(600, 500));
        settle(&mut paw, &mut now, &h);
        paw.strike(now, nudge(1.0, 1), &h, SCREEN, fine()).unwrap();
        assert_eq!(paw.tick(now + 5.0, 5.0, &h), None);
        assert!(!paw.pushing());
    }

    #[test]
    fn a_button_or_a_key_stops_it() {
        for stop in [Hand { button: true, ..hand(0, 0) }, Hand { since_key: 0.0, ..hand(0, 0) }] {
            let (mut paw, mut now) = (Paw::default(), 100.0);
            let mut h = hand(500, 500);
            settle(&mut paw, &mut now, &h);
            paw.strike(now, nudge(1.0, 3), &h, SCREEN, fine()).unwrap();
            now += 0.03;
            let h2 = Hand { pointer: h.pointer, ..stop };
            assert_eq!(paw.tick(now, 0.03, &h2), None);
            h.since_key = 600.0;
            assert!(run(&mut paw, &mut now, &mut h).is_empty());
        }
    }

    #[test]
    fn moving_the_pointer_back_afterwards_counts_as_a_reaction() {
        for reacts in [true, false] {
            let (mut paw, mut now) = (Paw::default(), 100.0);
            let mut h = hand(500, 500);
            settle(&mut paw, &mut now, &h);
            paw.strike(now, nudge(0.5, 1), &h, SCREEN, fine()).unwrap();
            for _ in 0..10 {
                now += 1.0 / 30.0;
                if let Some(p) = paw.tick(now, 1.0 / 30.0, &h) {
                    h.pointer = p;
                }
            }
            assert!(!paw.pushing());
            if reacts {
                h.pointer = (500, 500);
            }
            settle(&mut paw, &mut now, &h);
            now += (REST + 5.0) as f64;
            settle(&mut paw, &mut now, &h);
            let again = paw.strike(now, nudge(0.5, 1), &h, SCREEN, fine());
            assert_eq!(again, if reacts { Err(Refusal::TooSoon) } else { Ok(()) });
        }
    }

    #[test]
    fn a_fast_hand_or_a_fresh_click_is_left_alone() {
        let (mut paw, mut now) = (Paw::default(), 100.0);
        let mut h = hand(500, 500);
        // Never looked at the pointer: its speed is unknown.
        assert_eq!(paw.strike(now, nudge(0.5, 1), &h, SCREEN, fine()), Err(Refusal::PointerMoving));
        for i in 0..30 {
            now += 1.0 / 30.0;
            h.pointer = (500 + i * 20, 500);
            paw.tick(now, 1.0 / 30.0, &h);
        }
        assert_eq!(paw.strike(now, nudge(0.5, 1), &h, SCREEN, fine()), Err(Refusal::PointerMoving));
        settle(&mut paw, &mut now, &h);
        h.button = true;
        now += 0.03;
        paw.tick(now, 0.03, &h);
        h.button = false;
        now += 0.2;
        paw.tick(now, 0.2, &h);
        assert_eq!(paw.strike(now, nudge(0.5, 1), &h, SCREEN, fine()), Err(Refusal::ButtonHeld));
        settle(&mut paw, &mut now, &h);
        settle(&mut paw, &mut now, &h);
        assert_eq!(paw.strike(now, nudge(0.5, 1), &h, SCREEN, fine()), Ok(()));
    }

    #[test]
    fn switched_off_never_moves_anything() {
        let (mut paw, mut now) = (Paw::default(), 100.0);
        let mut h = hand(500, 500);
        settle(&mut paw, &mut now, &h);
        assert_eq!(paw.strike(now, nudge(1.0, 1), &h, SCREEN, Facts { enabled: false, ..fine() }), Err(Refusal::SwitchedOff));
        assert!(run(&mut paw, &mut now, &mut h).is_empty());
    }
}
