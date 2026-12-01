//! Hit sounds: note mapping plus a small additive synthesizer.
//!
//! Frontends render each (instrument, note) once with [`render_note`], cache the samples and
//! play them when a [`crate::HitEvent`] is audible. That keeps the sound identical on every
//! platform without needing a real-time audio callback.

use std::f64::consts::TAU;

use crate::rng::Rng;

/// Major pentatonic over three octaves: any combination of hits sounds consonant.
pub const NOTE_COUNT: u32 = 15;
const PENTATONIC: [u32; 5] = [0, 2, 4, 7, 9];
/// G3.
const BASE_FREQUENCY: f64 = 196.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instrument {
    Pluck,
    Bell,
    Marimba,
    Click,
}

impl Instrument {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Bell,
            2 => Self::Marimba,
            3 => Self::Click,
            _ => Self::Pluck,
        }
    }
}

pub fn note_frequency(note: u32) -> f64 {
    let note = note.min(NOTE_COUNT - 1);
    let semitones = 12 * (note / 5) + PENTATONIC[(note % 5) as usize];
    BASE_FREQUENCY * 2f64.powf(semitones as f64 / 12.0)
}

/// (frequency ratio, amplitude, decay rate in 1/s)
type Partial = (f64, f64, f64);

const PLUCK: [Partial; 8] = [
    (1.0, 1.00, 3.0),
    (2.0, 0.42, 5.5),
    (3.0, 0.24, 8.0),
    (4.0, 0.15, 10.5),
    (5.0, 0.10, 13.0),
    (6.0, 0.07, 15.5),
    (7.0, 0.05, 18.0),
    (8.0, 0.04, 20.5),
];
const BELL: [Partial; 5] = [
    (1.0, 1.00, 0.9),
    (2.0, 0.35, 1.4),
    (2.76, 0.45, 1.8),
    (5.40, 0.25, 2.8),
    (8.93, 0.12, 4.5),
];
const MARIMBA: [Partial; 3] = [(1.0, 1.0, 5.0), (3.93, 0.30, 14.0), (9.24, 0.08, 30.0)];
const CLICK: [Partial; 2] = [(2.0, 1.0, 90.0), (5.3, 0.4, 140.0)];

struct Voice {
    partials: &'static [Partial],
    attack: f64,
    length: f64,
    noise: f64,
}

fn voice(instrument: Instrument) -> Voice {
    match instrument {
        Instrument::Pluck => Voice { partials: &PLUCK, attack: 0.002, length: 1.6, noise: 0.04 },
        Instrument::Bell => Voice { partials: &BELL, attack: 0.003, length: 4.0, noise: 0.0 },
        Instrument::Marimba => Voice { partials: &MARIMBA, attack: 0.002, length: 1.0, noise: 0.02 },
        Instrument::Click => Voice { partials: &CLICK, attack: 0.0005, length: 0.08, noise: 0.3 },
    }
}

/// Render one hit sound as mono samples (peak 0.7) into `out` (cleared first).
pub fn render_note(instrument: Instrument, note: u32, sample_rate: f64, out: &mut Vec<f32>) {
    out.clear();
    let sr = if sample_rate.is_finite() { sample_rate.clamp(8_000.0, 192_000.0) } else { 48_000.0 };
    let v = voice(instrument);
    let f = note_frequency(note);
    let nyquist = sr * 0.45;
    let n = (v.length * sr) as usize;
    let mut rng = Rng::new(0xA5A5 + note as u64);
    out.reserve(n);
    for i in 0..n {
        let t = i as f64 / sr;
        let mut s = 0.0;
        for &(ratio, amp, decay) in v.partials {
            let pf = f * ratio;
            if pf < nyquist {
                s += amp * (-decay * t).exp() * (TAU * pf * t).sin();
            }
        }
        if v.noise > 0.0 {
            s += v.noise * (rng.next_f64() * 2.0 - 1.0) * (-t * 400.0).exp();
        }
        let env = if v.attack > 0.0 { (t / v.attack).min(1.0) } else { 1.0 };
        out.push((s * env) as f32);
    }
    let peak = out.iter().fold(0f32, |m, x| m.max(x.abs()));
    if peak > 0.0 {
        let k = 0.7 / peak;
        out.iter_mut().for_each(|x| *x *= k);
    }
    // Short fade-out so the buffer never ends with a click.
    let fade = ((0.005 * sr) as usize).min(out.len());
    let len = out.len();
    for j in 0..fade {
        out[len - fade + j] *= 1.0 - (j as f32 + 1.0) / fade as f32;
    }
}
