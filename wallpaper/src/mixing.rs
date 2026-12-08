//! The part of sound output both systems share: the windmill's notes as voices, their mixing and
//! the master volume. The devices are in `sound.rs` (Windows) and `linux/scenes/windmill_sound.rs`.

use std::collections::HashMap;
use std::sync::Arc;

use windmill_core::{render_note, Instrument};

pub const RATE: u32 = 48_000;
/// Notes sounding at once; further ones are dropped.
const MAX_VOICES: usize = 48;

pub struct Voice {
    pub(crate) samples: Arc<Vec<f32>>,
    pub(crate) pos: usize,
    pub(crate) delay: usize,
    pub(crate) gl: f32,
    pub(crate) gr: f32,
}

/// Every (instrument, note) is rendered once.
#[derive(Default)]
pub struct Notes(HashMap<(u32, u32), Arc<Vec<f32>>>);

impl Notes {
    /// One windmill note `delay` seconds from now; `pan` -1..1.
    pub fn voice(&mut self, instrument: Instrument, note: u32, pan: f32, delay: f32, gain: f32) -> Voice {
        let samples = self
            .0
            .entry((instrument as u32, note))
            .or_insert_with(|| {
                let mut v = Vec::new();
                render_note(instrument, note, RATE as f64, &mut v);
                Arc::new(v)
            })
            .clone();
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        Voice { samples, pos: 0, delay: (delay.max(0.0) * RATE as f32) as usize, gl: gain * a.cos(), gr: gain * a.sin() }
    }
}

pub fn add_voice(voices: &mut Vec<Voice>, voice: Voice) {
    if voices.len() < MAX_VOICES {
        voices.push(voice);
    }
}

/// Add the voices to the interleaved stereo `out` and drop the finished ones.
pub fn mix_voices(voices: &mut Vec<Voice>, out: &mut [f32]) {
    let frames = out.len() / 2;
    for v in voices.iter_mut() {
        let mut i = 0;
        if v.delay > 0 {
            let skip = v.delay.min(frames);
            v.delay -= skip;
            i = skip;
        }
        while i < frames && v.pos < v.samples.len() {
            let s = v.samples[v.pos];
            out[2 * i] += s * v.gl;
            out[2 * i + 1] += s * v.gr;
            v.pos += 1;
            i += 1;
        }
    }
    voices.retain(|v| v.pos < v.samples.len());
}

/// Apply the master volume, gliding `gain` towards `target`, and keep the peaks soft.
pub fn master(out: &mut [f32], gain: &mut f32, target: f32) {
    let step = 1.0 / (RATE as f32 * 0.25); // full fade in 250 ms
    for f in out.chunks_exact_mut(2) {
        *gain += (target - *gain).clamp(-step, step);
        let g = *gain * *gain; // perceptual curve
        f[0] = soft_clip(f[0] * g);
        f[1] = soft_clip(f[1] * g);
    }
}

fn soft_clip(x: f32) -> f32 {
    if x.abs() <= 0.8 {
        x
    } else {
        x.signum() * (0.8 + 0.2 * ((x.abs() - 0.8) / 0.2).tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(volume: f32, pan: f32) -> (f32, f32, usize) {
        let mut voices = Vec::new();
        add_voice(&mut voices, Notes::default().voice(Instrument::from_u32(0), 3, pan, 0.01, 0.22));
        let mut gain = 0.0;
        let (mut left, mut right) = (0.0f32, 0.0f32);
        let mut out = vec![0.0; 960];
        let mut blocks = 0;
        while !voices.is_empty() {
            out.fill(0.0);
            mix_voices(&mut voices, &mut out);
            master(&mut out, &mut gain, volume);
            for f in out.chunks_exact(2) {
                left = left.max(f[0].abs());
                right = right.max(f[1].abs());
            }
            blocks += 1;
        }
        (left, right, blocks)
    }

    #[test]
    fn a_note_is_panned_ends_and_is_silent_at_volume_zero() {
        let (l, r, blocks) = heard(1.0, -1.0);
        assert!(l > 0.01 && r < 1e-6 && blocks > 1);
        let (l, r, _) = heard(0.0, 0.0);
        assert_eq!((l, r), (0.0, 0.0));
    }
}
