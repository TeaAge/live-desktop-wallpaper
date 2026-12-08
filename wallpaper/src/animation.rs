//! Animated GIFs: how the frames are composed and timed. These are the rules of the Windows
//! code (`picture.rs` composes, `scenes/picture.rs` times), kept free of any platform so that
//! the Linux port uses them and the tests run everywhere.

use std::time::{Duration, Instant};

/// Frames above this many bytes in total are not kept (very long, large GIFs).
pub const MAX_BYTES: usize = 1 << 30;

/// Whether `count` frames of `width`×`height` stay within [`MAX_BYTES`].
pub fn fits(width: u32, height: u32, count: usize) -> bool {
    (width as usize * height as usize).saturating_mul(4).saturating_mul(count) <= MAX_BYTES
}

/// How long a frame with a delay of `hundredths` of a second is shown, in milliseconds.
/// Browsers show frames of 0 or 10 ms for 100 ms.
pub fn delay_ms(hundredths: u32) -> u32 {
    let ms = hundredths * 10;
    if ms <= 10 {
        100
    } else {
        ms
    }
}

/// One frame as stored in the file: a rectangle of the screen and what happens to it afterwards.
pub struct Patch<'a> {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    /// GIF disposal method: 2 clears the rectangle afterwards, 3 puts back what was there.
    pub disposal: u8,
    /// 4 bytes per pixel, alpha last, premultiplied; `width`×`height` pixels.
    pub pixels: &'a [u8],
}

/// The logical screen of a GIF, on which the frames are composed. It starts transparent, which
/// shows as black.
pub struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Canvas {
        Canvas { width: width as usize, height: height as usize, pixels: vec![0; width as usize * height as usize * 4] }
    }

    /// Draw the next frame over the screen, return what is shown, then dispose of the frame.
    pub fn compose(&mut self, patch: &Patch) -> Vec<u8> {
        let before = (patch.disposal == 3).then(|| self.pixels.clone());
        let (cw, ch) = (self.width, self.height);
        let (left, top) = (patch.left as usize, patch.top as usize);
        let (fw, fh) = (patch.width as usize, patch.height as usize);
        // The part of the frame that lies on the screen.
        let (right, bottom) = ((left + fw).min(cw), (top + fh).min(ch));
        if left < right {
            for (y, row) in (top..bottom).zip(patch.pixels.chunks_exact(fw * 4)) {
                let dst = &mut self.pixels[(y * cw + left) * 4..(y * cw + right) * 4];
                for (d, s) in dst.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                    match s[3] {
                        0 => {}
                        255 => d.copy_from_slice(s),
                        a => {
                            for k in 0..4 {
                                d[k] = (s[k] as u32 + d[k] as u32 * (255 - a as u32) / 255) as u8;
                            }
                        }
                    }
                }
            }
        }
        let shown = self.pixels.clone();
        match patch.disposal {
            2 if left < right => {
                for y in top..bottom {
                    self.pixels[(y * cw + left) * 4..(y * cw + right) * 4].fill(0);
                }
            }
            3 => {
                if let Some(before) = before {
                    self.pixels = before;
                }
            }
            _ => {}
        }
        shown
    }
}

/// Where a playing animation is. Made when its first frame is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Playback {
    /// The frame to show.
    pub frame: usize,
    /// When the next one is wanted.
    pub due: Instant,
}

impl Playback {
    pub fn new(now: Instant) -> Playback {
        Playback { frame: 0, due: now }
    }

    /// Playing again after a pause: continue at once instead of racing through missed frames.
    pub fn resume(&mut self, now: Instant) {
        self.due = now;
    }

    /// Move on if the time of the current frame has passed; true then. `drawn` says whether the
    /// current frame has been on screen (else it is shown first). `delays` has one entry per
    /// frame; the animation loops for ever.
    pub fn tick(&mut self, delays: &[u32], drawn: bool, now: Instant) -> bool {
        if delays.is_empty() || now < self.due {
            return false;
        }
        if drawn {
            self.frame = (self.frame + 1) % delays.len();
        }
        let delay = Duration::from_millis(delays[self.frame] as u64);
        let due = self.due + delay;
        // After a pause, continue from now instead of racing through missed frames.
        self.due = if due < now { now + delay } else { due };
        // Presented late (frame rate cap, battery): skip the frames whose time has passed so the
        // animation keeps its speed. A long gap (pause) restarts from now as above.
        if due < now && now - due < Duration::from_secs(1) {
            let (mut frame, mut at) = (self.frame, due);
            loop {
                let next = (frame + 1) % delays.len();
                let next_at = at + Duration::from_millis(delays[next].max(1) as u64);
                if next_at > now {
                    self.frame = next;
                    self.due = next_at;
                    break;
                }
                frame = next;
                at = next_at;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: [u8; 4] = [0; 4]; // transparent
    const R: [u8; 4] = [255, 0, 0, 255];
    const G: [u8; 4] = [0, 255, 0, 255];

    fn patch(left: u32, width: u32, disposal: u8, pixels: &[u8]) -> Patch<'_> {
        Patch { left, top: 0, width, height: 1, disposal, pixels }
    }

    #[test]
    fn short_delays_become_a_tenth_of_a_second() {
        assert_eq!([0, 1, 2, 3, 10, 250].map(delay_ms), [100, 100, 20, 30, 100, 2500]);
    }

    #[test]
    fn the_memory_limit() {
        assert!(fits(1024, 1024, 256));
        assert!(!fits(1024, 1024, 257));
        assert!(!fits(65535, 65535, usize::MAX));
    }

    #[test]
    fn transparent_pixels_keep_what_is_below() {
        let mut c = Canvas::new(3, 1);
        assert_eq!(c.compose(&patch(0, 2, 1, &[R, R].concat())), [R, R, O].concat());
        assert_eq!(c.compose(&patch(1, 2, 0, &[O, G].concat())), [R, R, G].concat());
    }

    #[test]
    fn disposal_2_clears_the_rectangle_and_3_restores_it() {
        let mut c = Canvas::new(3, 1);
        c.compose(&patch(0, 3, 1, &[R, R, R].concat()));
        assert_eq!(c.compose(&patch(1, 1, 2, &G)), [R, G, R].concat());
        assert_eq!(c.compose(&patch(2, 1, 3, &G)), [R, O, G].concat());
        assert_eq!(c.compose(&patch(0, 1, 0, &O)), [R, O, R].concat());
    }

    #[test]
    fn frames_reaching_outside_the_screen_are_cut() {
        let mut c = Canvas::new(2, 2);
        let four = [R, G, G, R].concat();
        let shown = c.compose(&Patch { left: 1, top: 1, width: 2, height: 2, disposal: 2, pixels: &four });
        assert_eq!(shown, [O, O, O, R].concat());
        assert_eq!(c.compose(&Patch { left: 5, top: 0, width: 2, height: 2, disposal: 2, pixels: &four }), [O; 4].concat());
        assert_eq!(c.compose(&Patch { left: 0, top: 9, width: 2, height: 2, disposal: 3, pixels: &four }), [O; 4].concat());
        assert_eq!(c.compose(&Patch { left: 0, top: 0, width: 0, height: 0, disposal: 2, pixels: &[] }), [O; 4].concat());
    }

    #[test]
    fn playback_shows_each_frame_for_its_time_and_loops() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let delays = [100, 50];
        let mut p = Playback::new(t);
        assert!(p.tick(&delays, false, t));
        assert_eq!((p.frame, p.due), (0, ms(100)));
        assert!(!p.tick(&delays, true, ms(99)));
        // A little late: the beat stays.
        assert!(p.tick(&delays, true, ms(103)));
        assert_eq!((p.frame, p.due), (1, ms(150)));
        assert!(p.tick(&delays, true, ms(150)));
        assert_eq!((p.frame, p.due), (0, ms(250)));
    }

    #[test]
    fn late_frames_are_skipped_but_a_pause_is_not_caught_up() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let delays = [100, 100, 100, 100];
        let mut p = Playback::new(t);
        p.tick(&delays, false, t);
        // Drawn only at 350 ms: the frame of 300..400 ms is shown, not the one of 100 ms.
        assert!(p.tick(&delays, true, ms(350)));
        assert_eq!((p.frame, p.due), (3, ms(400)));
        // More than a second behind: one step, timed from now.
        assert!(p.tick(&delays, true, ms(5000)));
        assert_eq!((p.frame, p.due), (0, ms(5100)));
        // Resumed after a pause: the next frame at once.
        p.resume(ms(9000));
        assert!(p.tick(&delays, true, ms(9000)));
        assert_eq!((p.frame, p.due), (1, ms(9100)));
    }
}
