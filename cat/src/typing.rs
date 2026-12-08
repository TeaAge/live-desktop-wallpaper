//! Tells typing from mouse use without ever looking at a key: the host only knows when the last
//! input of any kind happened, and whether the pointer or a button changed.
//!
//! New input with an unchanged pointer is not enough to call it a key: a mouse that reports many
//! times per pixel does that all the time while it is moved slowly, and so does a click that is
//! over between two samples. So the mouse has to have been quiet for a moment, and one such input
//! alone does not count.

/// How long the pointer and buttons must have been unchanged (ms).
const QUIET_MS: u32 = 600;
/// Two key-like inputs this close together are typing (ms).
const PAIR_MS: u32 = 2000;
/// "Long ago" at the start (ms).
const LONG_AGO: u32 = 3_600_000;

/// All times are millisecond ticks that may wrap around.
#[derive(Clone, Copy, Debug)]
pub struct Typing {
    input_at: u32,
    mouse_at: u32,
    candidate_at: u32,
    typed_at: u32,
}

impl Typing {
    pub fn new(now: u32) -> Typing {
        let long_ago = now.wrapping_sub(LONG_AGO);
        Typing { input_at: long_ago, mouse_at: long_ago, candidate_at: long_ago, typed_at: long_ago }
    }

    /// One look at the system: the tick `now`, the tick of the last input of any kind, and whether
    /// the pointer or a button differs from the last look. Returns the seconds since typing.
    pub fn sample(&mut self, now: u32, input_at: u32, mouse: bool) -> f32 {
        if mouse {
            self.mouse_at = now;
        }
        if input_at != self.input_at {
            self.input_at = input_at;
            if !mouse && now.wrapping_sub(self.mouse_at) >= QUIET_MS {
                if input_at.wrapping_sub(self.candidate_at) <= PAIR_MS {
                    self.typed_at = input_at;
                }
                self.candidate_at = input_at;
            }
        }
        now.wrapping_sub(self.typed_at) as f32 / 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: u32 = 10_000_000;

    #[test]
    fn typing_with_a_resting_mouse_is_seen_from_the_second_key() {
        let mut t = Typing::new(T0);
        assert!(t.sample(T0 + 100, T0 + 90, false) > 100.0, "one input alone");
        assert!(t.sample(T0 + 300, T0 + 290, false) < 0.1);
        assert!(t.sample(T0 + 5_000, T0 + 290, false) > 4.0);
    }

    #[test]
    fn slow_mouse_movement_is_not_typing() {
        let mut t = Typing::new(T0);
        // Input at every look, the pointer only changes every third of a second.
        for i in 1..600u32 {
            let now = T0 + i * 16;
            let since = t.sample(now, now - 1, i % 20 == 1);
            assert!(since > 100.0, "typing seen at look {i}");
        }
    }

    #[test]
    fn a_single_stray_input_is_not_typing() {
        let mut t = Typing::new(T0);
        t.sample(T0, T0, true);
        assert!(t.sample(T0 + 1_000, T0 + 990, false) > 100.0);
        assert!(t.sample(T0 + 9_000, T0 + 8_990, false) > 100.0);
    }

    #[test]
    fn the_tick_may_wrap_around() {
        let start = u32::MAX - 150;
        let mut t = Typing::new(start);
        t.sample(start, start, false);
        assert!(t.sample(start.wrapping_add(400), start.wrapping_add(390), false) < 0.1);
    }
}
