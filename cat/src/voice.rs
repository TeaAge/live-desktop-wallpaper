//! The cat's voice, synthesised: a glottal source through moving formant filters for meows
//! and trills, a pulsed rattle for purring, noise bursts for chattering and the offended
//! “hmpf”. Every call varies pitch, length and timbre a little, so she never sounds like a
//! recording. Output: mono f32 at [`RATE`].

use crate::math::*;
use crate::rng::Rng;

pub const RATE: f32 = 48_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// Short greeting “mrrp”, rising.
    Trill,
    /// A meow: short, asking (rising end), complaining (long, falling), or a tiny silent-ish one.
    Meow,
    MeowAsk,
    MeowComplain,
    MeowTiny,
    /// The rapid “ek-ek-ek” at birds (or a fast pointer).
    Chatter,
    /// A short chirp while playing.
    Chirp,
    /// Offended exhale.
    Hmpf,
    /// Eating.
    Crunch,
    /// A soft snore in deep sleep.
    Snore,
    /// A small sneeze: a sniff in, then "tsch".
    Sneeze,
    /// A hiss: breath through bared teeth.
    Hiss,
    /// A little squeaking yawn.
    Yawn,
}

/// Two-pole resonator (band-pass).
#[derive(Clone, Copy, Default)]
struct Reso {
    y1: f32,
    y2: f32,
}

impl Reso {
    fn run(&mut self, x: f32, f: f32, bw: f32) -> f32 {
        let r = (-PI * bw / RATE).exp();
        let b1 = 2.0 * r * (TAU * f / RATE).cos();
        let b2 = -r * r;
        let y = (1.0 - r) * x + b1 * self.y1 + b2 * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Vowel formants (F1, F2, F3) for the meow's mouth shapes.
const M: [f32; 3] = [300.0, 1150.0, 2600.0];
const I: [f32; 3] = [420.0, 2100.0, 3100.0];
const A: [f32; 3] = [950.0, 1600.0, 2900.0];
const U: [f32; 3] = [450.0, 950.0, 2500.0];

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

/// Vowel path over 0..1: a list of (time, formants).
fn vowel_at(path: &[(f32, [f32; 3])], t: f32) -> [f32; 3] {
    for w in path.windows(2) {
        if t <= w[1].0 {
            let k = smooth01((t - w[0].0) / (w[1].0 - w[0].0).max(1e-4));
            return mix3(w[0].1, w[1].1, k);
        }
    }
    path.last().map(|p| p.1).unwrap_or(A)
}

struct Voiced {
    dur: f32,
    /// Pitch over normalised time.
    f0: Box<dyn Fn(f32) -> f32>,
    amp: Box<dyn Fn(f32) -> f32>,
    vowels: Vec<(f32, [f32; 3])>,
    breath: f32,
    /// Amplitude roll (trill), Hz.
    roll: f32,
}

fn voiced(v: Voiced, rng: &mut Rng) -> Vec<f32> {
    let n = (v.dur * RATE) as usize;
    let mut out = Vec::with_capacity(n);
    let mut ph = 0.0f32;
    let mut res = [Reso::default(); 3];
    let mut noise = rng.u32() | 1;
    let jitter_seed = rng.u32();
    for i in 0..n {
        let t = i as f32 / n as f32;
        let secs = i as f32 / RATE;
        let f0 = (v.f0)(t) * (1.0 + 0.012 * noise1(secs * 30.0, jitter_seed));
        ph += f0 / RATE;
        if ph >= 1.0 {
            ph -= 1.0;
        }
        // Glottal pulse: a soft sawtooth-like wave with a closed phase.
        let g = if ph < 0.6 { (ph / 0.6 * PI).sin().powi(2) } else { 0.0 };
        let src = g - 0.35;
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        let nz = (noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
        let x = src + nz * v.breath;
        let f = vowel_at(&v.vowels, t);
        let y = res[0].run(x, f[0], 90.0) * 1.0 + res[1].run(x, f[1], 130.0) * 0.6 + res[2].run(x, f[2], 220.0) * 0.25;
        let roll = if v.roll > 0.0 { 0.55 + 0.45 * (secs * TAU * v.roll).sin() } else { 1.0 };
        out.push(y * (v.amp)(t) * roll);
    }
    normalize(&mut out, 0.5);
    out
}

fn normalize(s: &mut [f32], peak: f32) {
    let m = s.iter().fold(0.0f32, |a, &x| a.max(x.abs()));
    if m > 1e-6 {
        let k = peak / m;
        for x in s.iter_mut() {
            *x *= k;
        }
    }
}

fn env(t: f32, attack: f32, release: f32) -> f32 {
    smooth01(t / attack) * smooth01((1.0 - t) / release)
}

/// Synthesise a call. `size` (0.5..1.5) makes the voice lower for bigger cats.
pub fn synth(call: Call, rng: &mut Rng, size: f32) -> Vec<f32> {
    let pitch = rng.around(1.0, 0.07) / size.clamp(0.6, 1.6).sqrt();
    match call {
        Call::Trill => {
            let base = 420.0 * pitch;
            let top = base * rng.range(1.35, 1.7);
            voiced(
                Voiced {
                    dur: rng.range(0.22, 0.38),
                    f0: Box::new(move |t| lerp(base, top, smooth01(t * 1.4))),
                    amp: Box::new(|t| env(t, 0.12, 0.25)),
                    vowels: vec![(0.0, M), (0.6, M), (1.0, mix3(M, I, 0.5))],
                    breath: 0.05,
                    roll: rng.range(24.0, 32.0),
                },
                rng,
            )
        }
        Call::Meow | Call::MeowAsk | Call::MeowComplain | Call::MeowTiny => {
            let (dur, base, rise, fall_end, vowels) = match call {
                Call::Meow => (rng.range(0.45, 0.7), 560.0, 1.35, 0.75, vec![(0.0, M), (0.12, I), (0.45, A), (1.0, U)]),
                Call::MeowAsk => (rng.range(0.35, 0.5), 540.0, 1.15, 1.35, vec![(0.0, M), (0.15, I), (0.6, A), (1.0, mix3(A, I, 0.6))]),
                Call::MeowComplain => (rng.range(0.8, 1.2), 480.0, 1.3, 0.65, vec![(0.0, M), (0.1, mix3(M, A, 0.5)), (0.5, A), (0.8, A), (1.0, U)]),
                _ => (rng.range(0.18, 0.28), 720.0, 1.1, 1.0, vec![(0.0, I), (1.0, mix3(I, A, 0.5))]),
            };
            let base = base * pitch;
            voiced(
                Voiced {
                    dur,
                    f0: Box::new(move |t| {
                        // Rise to the peak around a third, then the call's own ending.
                        if t < 0.35 {
                            base * lerp(1.0, rise, smooth01(t / 0.35))
                        } else {
                            base * lerp(rise, fall_end, smooth01((t - 0.35) / 0.65))
                        }
                    }),
                    amp: Box::new(|t| env(t, 0.1, 0.3)),
                    vowels,
                    breath: 0.08,
                    roll: 0.0,
                },
                rng,
            )
        }
        Call::Chirp => {
            let base = 850.0 * pitch;
            voiced(
                Voiced {
                    dur: rng.range(0.08, 0.13),
                    f0: Box::new(move |t| base * (1.0 + 0.4 * t)),
                    amp: Box::new(|t| env(t, 0.15, 0.4)),
                    vowels: vec![(0.0, I), (1.0, A)],
                    breath: 0.04,
                    roll: 0.0,
                },
                rng,
            )
        }
        Call::Chatter => {
            // Six to ten tiny clicks with a voiced edge, about eight a second.
            let k = 6 + rng.below(5);
            let gap = rng.range(0.1, 0.14);
            let mut out = vec![0.0f32; ((k as f32 * gap + 0.2) * RATE) as usize];
            for j in 0..k {
                let mut c = voiced(
                    Voiced {
                        dur: 0.045,
                        f0: Box::new(move |_| 900.0 * pitch),
                        amp: Box::new(|t| (1.0 - t).powi(3)),
                        vowels: vec![(0.0, I), (1.0, I)],
                        breath: 0.5,
                        roll: 0.0,
                    },
                    rng,
                );
                let at = ((j as f32 * gap + rng.range(0.0, 0.02)) * RATE) as usize;
                let g = 0.7 + 0.3 * rng.f();
                for (i, s) in c.drain(..).enumerate() {
                    if at + i < out.len() {
                        out[at + i] += s * g;
                    }
                }
            }
            normalize(&mut out, 0.4);
            out
        }
        Call::Hmpf => {
            // A low grunt, then breath through the nose.
            let n = (rng.range(0.25, 0.35) * RATE) as usize;
            let mut out = Vec::with_capacity(n);
            let mut r1 = Reso::default();
            let mut r2 = Reso::default();
            let mut noise = rng.u32() | 1;
            let f = 170.0 * pitch;
            for i in 0..n {
                let t = i as f32 / n as f32;
                let secs = i as f32 / RATE;
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let nz = (noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
                let grunt = (secs * TAU * f).sin() * smooth01((0.3 - t) / 0.2) * 0.6;
                let breath = r1.run(nz, 900.0, 600.0) * 3.0 + r2.run(nz, 2200.0, 900.0) * 1.5;
                out.push((grunt + breath * smooth01(t / 0.1)) * (1.0 - t).powf(1.5));
            }
            normalize(&mut out, 0.3);
            out
        }
        Call::Crunch => {
            let n = (0.09 * RATE) as usize;
            let mut out = Vec::with_capacity(n);
            let mut noise = rng.u32() | 1;
            let mut r = Reso::default();
            for i in 0..n {
                let t = i as f32 / n as f32;
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let nz = (noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
                let crackle = if (noise >> 7) % 9 == 0 { nz * 2.0 } else { nz * 0.3 };
                out.push(r.run(crackle, 2500.0, 2500.0) * (1.0 - t).powi(2));
            }
            normalize(&mut out, 0.15);
            out
        }
        Call::Sneeze => {
            // A short sniff in, a pause of held breath, then the burst and a little squeak.
            let (sniff, hold, burst) = (rng.range(0.12, 0.15), 0.05, rng.range(0.1, 0.13));
            let n = ((sniff + hold + burst + 0.06) * RATE) as usize;
            let mut out = Vec::with_capacity(n);
            let mut noise = rng.u32() | 1;
            let (mut r1, mut r2) = (Reso::default(), Reso::default());
            for i in 0..n {
                let secs = i as f32 / RATE;
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let nz = (noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
                let x = if secs < sniff {
                    // Breath in: rising, thin.
                    let k = secs / sniff;
                    r1.run(nz, (1800.0 + 1500.0 * k) * pitch, 1400.0) * 2.4 * k * (1.0 - k * 0.4)
                } else if secs < sniff + hold {
                    0.0
                } else {
                    // "tsch": a sharp onset that dies away fast, with a faint squeak under it.
                    let k = (secs - sniff - hold) / burst;
                    let a = (-k * 5.0).exp() * smooth01(k * 40.0);
                    let squeak = (secs * TAU * 1250.0 * pitch * (1.0 - 0.25 * k.min(1.0))).sin() * 0.25;
                    (r2.run(nz, 4300.0, 3200.0) * 3.2 + squeak) * a
                };
                out.push(x);
            }
            normalize(&mut out, 0.3);
            out
        }
        Call::Hiss => {
            // Breath through the teeth: filtered noise that swells, holds and trails off.
            let n = (rng.range(0.85, 1.25) * RATE) as usize;
            let mut out = Vec::with_capacity(n);
            let mut noise = rng.u32() | 1;
            let (mut r1, mut r2) = (Reso::default(), Reso::default());
            let seed = rng.u32();
            for i in 0..n {
                let t = i as f32 / n as f32;
                let secs = i as f32 / RATE;
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let nz = (noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
                let sh = r1.run(nz, 5200.0, 3800.0) * 2.0 + r2.run(nz, 2600.0, 1800.0) * 0.9;
                let swell = 0.8 + 0.2 * noise1(secs * 9.0, seed);
                out.push(sh * swell * env(t, 0.08, 0.5));
            }
            normalize(&mut out, 0.28);
            out
        }
        Call::Yawn => {
            // A breathy "ee-aah" that rises and then slides down.
            let base = 520.0 * pitch;
            voiced(
                Voiced {
                    dur: rng.range(1.1, 1.5),
                    f0: Box::new(move |t| base * (1.0 + 0.55 * (t * 1.6).min(1.0) - 0.5 * smooth01((t - 0.5) / 0.5))),
                    amp: Box::new(|t| env(t, 0.3, 0.45) * 0.5),
                    vowels: vec![(0.0, I), (0.45, A), (1.0, U)],
                    breath: 0.35,
                    roll: 0.0,
                },
                rng,
            )
        }
        Call::Snore => {
            // One breath in through a soft palate: low noise that flutters, swelling and fading.
            let n = (rng.range(1.0, 1.5) * RATE) as usize;
            let mut out = Vec::with_capacity(n);
            let mut noise = rng.u32() | 1;
            let mut r = Reso::default();
            let flutter = rng.range(24.0, 32.0) * pitch;
            for i in 0..n {
                let t = i as f32 / n as f32;
                let secs = i as f32 / RATE;
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let nz = (noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
                let rattle = (0.5 + 0.5 * (secs * TAU * flutter).sin()).powi(2);
                out.push(r.run(nz, 220.0 * pitch, 160.0) * rattle * env(t, 0.4, 0.45));
            }
            normalize(&mut out, 0.12);
            out
        }
    }
}

/// Peak of the scratching: far below the meows (0.5).
pub const SCRATCH_PEAK: f32 = 0.16;

/// Soft claw scratching on glass for a slide that lasts `total` seconds: short rasping strokes
/// (band-passed noise, about eleven a second with some jitter) inside each of `spans`
/// (start, end), silence elsewhere. Mono at [`RATE`].
pub fn scratch(rng: &mut Rng, spans: &[(f32, f32)], total: f32) -> Vec<f32> {
    let n = (total.max(0.0) * RATE) as usize;
    let mut out = vec![0.0f32; n];
    let mut noise = rng.u32() | 1;
    let mut hi = Reso::default();
    let mut lo = Reso::default();
    let pitch = rng.around(1.0, 0.1);
    for &(a, b) in spans {
        let mut t = a;
        while t < b {
            // One stroke: 60 to 140 ms of rasp, a little louder in the middle of the span.
            let len = rng.range(0.06, 0.14).min(b - t);
            let amp = rng.range(0.5, 1.0) * (0.6 + 0.4 * smooth01((t - a) / 0.3).min(smooth01((b - t) / 0.4)));
            let m = (len * RATE) as usize;
            let start = (t * RATE) as usize;
            for i in 0..m {
                let k = i as f32 / m as f32;
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let nz = (noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
                // Fast attack, slow-ish decay; the grit is the noise itself.
                let e = smooth01(k / 0.08) * (1.0 - k).powf(1.5);
                let y = hi.run(nz, 3800.0 * pitch, 2400.0) + lo.run(nz, 1500.0 * pitch, 1200.0) * 0.5;
                if let Some(o) = out.get_mut(start + i) {
                    *o += y * e * amp;
                }
            }
            t += len + rng.range(0.01, 0.05);
        }
    }
    normalize(&mut out, SCRATCH_PEAK);
    // Soft ends of the whole sound.
    let fade = ((0.03 * RATE) as usize).min(n / 2);
    for i in 0..fade {
        let g = i as f32 / fade as f32;
        out[i] *= g;
        out[n - 1 - i] *= g;
    }
    out
}

/// A continuous purr: pulses at ~25 Hz, louder on the out-breath, in a slow breathing rhythm.
pub struct Purr {
    t: f32,
    pulse: f32,
    noise: u32,
    lp: f32,
    lp2: f32,
    res: Reso,
    level: f32,
    rate: f32,
    breath: f32,
}

impl Purr {
    pub fn new(seed: u32) -> Purr {
        let mut r = Rng::new(seed as u64);
        Purr { t: 0.0, pulse: 0.0, noise: seed | 1, lp: 0.0, lp2: 0.0, res: Reso::default(), level: 0.0, rate: r.range(23.0, 28.0), breath: r.range(2.0, 2.6) }
    }

    pub fn active(&self) -> bool {
        self.level > 0.001
    }

    /// Fill `out` (mono) while easing towards `target` level (0 = silent).
    pub fn fill(&mut self, out: &mut [f32], target: f32) {
        for s in out.iter_mut() {
            self.level += (target - self.level) * (1.0 / (0.3 * RATE));
            self.t += 1.0 / RATE;
            let cyc = (self.t / self.breath).fract();
            // Out-breath 55 %, in-breath 45 %, a tiny pause between.
            let (out_b, amp, f) = if cyc < 0.55 { (true, (cyc / 0.55 * PI).sin().powf(0.4), self.rate) } else { (false, ((cyc - 0.55) / 0.45 * PI).sin().powf(0.4) * 0.65, self.rate * 1.08) };
            let _ = out_b;
            self.pulse += f / RATE;
            let hit = if self.pulse >= 1.0 {
                self.pulse -= 1.0;
                1.0
            } else {
                0.0
            };
            self.noise ^= self.noise << 13;
            self.noise ^= self.noise >> 17;
            self.noise ^= self.noise << 5;
            let nz = (self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
            // Each pulse: a decaying burst of low rumble.
            let burst = (-(self.pulse) * 9.0).exp();
            self.lp += (nz * burst - self.lp) * 0.02;
            self.lp2 += (self.lp - self.lp2) * 0.05;
            let thump = self.res.run(hit * 4.0, 120.0, 60.0);
            *s = (self.lp2 * 9.0 + thump * 0.6) * amp * self.level * 0.35;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_are_clean_and_vary() {
        let mut r = Rng::new(3);
        for c in [Call::Trill, Call::Meow, Call::MeowAsk, Call::MeowComplain, Call::MeowTiny, Call::Chatter, Call::Chirp, Call::Hmpf, Call::Crunch, Call::Snore, Call::Sneeze, Call::Hiss, Call::Yawn] {
            let a = synth(c, &mut r, 1.0);
            let b = synth(c, &mut r, 1.0);
            assert!(a.len() > 1000, "{c:?}");
            assert!(a.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{c:?}");
            assert!(a.len() != b.len() || a[a.len() / 2] != b[b.len() / 2], "{c:?} repeats");
        }
    }

    /// Crossings of zero per second: high for a hiss, low for a voice.
    fn crossings(s: &[f32]) -> f32 {
        s.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f32 / (s.len() as f32 / RATE)
    }

    #[test]
    fn the_new_sounds_have_the_right_character_and_stay_quiet() {
        let mut r = Rng::new(11);
        for _ in 0..5 {
            let hiss = synth(Call::Hiss, &mut r, 1.0);
            let meow = synth(Call::Meow, &mut r, 1.0);
            assert!(crossings(&hiss) > crossings(&meow) * 2.5, "a hiss is all high noise");
            assert!(hiss.len() as f32 / RATE > 0.8);
            // The sneeze: a sniff, a moment of held breath, then the loud burst.
            let sneeze = synth(Call::Sneeze, &mut r, 1.0);
            let at = |t: f32| (t * RATE) as usize;
            let peak = |a: f32, b: f32| sneeze[at(a)..at(b)].iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak(0.15, 0.165) < 0.02, "held breath");
            assert!(peak(0.17, 0.30) > peak(0.0, 0.12), "the burst is louder than the sniff");
            assert!(sneeze.len() as f32 / RATE < 0.45, "a sneeze is short");
            // Nothing is louder than the meows (0.5), and the yawn is a soft sound.
            let yawn = synth(Call::Yawn, &mut r, 1.0);
            assert!(yawn.iter().fold(0.0f32, |m, x| m.max(x.abs())) <= 0.5 + 1e-3);
            assert!(hiss.iter().chain(&sneeze).fold(0.0f32, |m, x| m.max(x.abs())) <= 0.31);
        }
    }

    #[test]
    fn purr_fades_in_and_out() {
        let mut p = Purr::new(9);
        let mut buf = vec![0.0; 48000];
        p.fill(&mut buf, 1.0);
        let loud = buf[24000..].iter().fold(0.0f32, |a, &x| a.max(x.abs()));
        assert!(loud > 0.01 && loud < 1.0, "{loud}");
        let mut buf2 = vec![0.0; 96000];
        p.fill(&mut buf2, 0.0);
        let tail = buf2[90000..].iter().fold(0.0f32, |a, &x| a.max(x.abs()));
        assert!(tail < loud * 0.05);
    }

    #[test]
    fn scratching_is_soft_and_only_where_claws_are() {
        let mut r = Rng::new(11);
        let s = scratch(&mut r, &[(0.5, 1.5), (2.0, 2.5)], 3.0);
        assert_eq!(s.len(), 3 * RATE as usize);
        assert!(s.iter().all(|x| x.is_finite()));
        let peak = s.iter().fold(0.0f32, |a, &x| a.max(x.abs()));
        assert!(peak > 0.05 && peak <= SCRATCH_PEAK + 1e-4, "{peak}");
        let quiet = &s[(1.6 * RATE) as usize..(1.95 * RATE) as usize];
        assert!(quiet.iter().all(|x| x.abs() < 0.02));
        assert!(s[(0.6 * RATE) as usize..(1.4 * RATE) as usize].iter().any(|x| x.abs() > 0.03));
        assert!(scratch(&mut r, &[], 1.0).iter().all(|x| *x == 0.0));
    }
}
