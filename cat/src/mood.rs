//! What the cat is like (personality), what she needs right now (needs), and how she feels
//! about her person (mood: affection and hurt), with the memory that survives a restart.

use crate::rng::Rng;

/// Character traits, all 0..1 unless noted: from the chosen [`Character`] and the cat's seed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Personality {
    /// Lazy … lively.
    pub energy: f32,
    pub curious: f32,
    pub playful: f32,
    /// Aloof … cuddly.
    pub cuddly: f32,
    /// Shy … bold.
    pub bold: f32,
    /// Quiet … chatty.
    pub vocal: f32,
    /// Seconds of petting she enjoys before it gets too much.
    pub tolerance: f32,
    /// Fetches balls.
    pub fetch: f32,
    /// How readily she gets up and goes somewhere (1 = calm; larger moves more often).
    pub activity: f32,
    /// How much she likes a long deep sleep (1 = calm; larger: more often and longer).
    pub sleep: f32,
}

impl Personality {
    pub fn roll(seed: u64) -> Personality {
        let mut r = Rng::new(seed ^ 0x9E50);
        let mut t = || (0.5 + r.normal() * 0.2).clamp(0.05, 0.95);
        let energy = t();
        let curious = t();
        let playful = t();
        let cuddly = t();
        let bold = t();
        let vocal = t();
        let tol = t();
        let fetch = t();
        let (activity, sleep) = (0.4 + energy * 1.2, 1.5 - energy);
        Personality { energy, curious, playful, cuddly, bold, vocal, tolerance: 25.0 + tol * 110.0, fetch: (fetch - 0.25).max(0.0), activity, sleep }
    }
}

/// The personality the person picks for her.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Character {
    /// Mostly sleeps, moves rarely.
    Lazy,
    /// Rests most of the time, moves now and then.
    #[default]
    Calm,
    /// Explores more.
    Curious,
    /// Asks for play more often.
    Playful,
    /// Moves a lot, zoomies included.
    Lively,
    /// Whatever her seed rolled ([`Personality::roll`]).
    Random,
}

impl Character {
    pub const ALL: [Character; 6] = [Character::Lazy, Character::Calm, Character::Curious, Character::Playful, Character::Lively, Character::Random];

    /// The word in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            Character::Lazy => "faul",
            Character::Calm => "ruhig",
            Character::Curious => "neugierig",
            Character::Playful => "verspielt",
            Character::Lively => "wild",
            Character::Random => "zufall",
        }
    }

    /// From the settings file (German, or the English word); anything else is calm.
    pub fn parse(s: &str) -> Character {
        match s.trim().to_lowercase().as_str() {
            "faul" | "lazy" => Character::Lazy,
            "neugierig" | "curious" => Character::Curious,
            "verspielt" | "playful" => Character::Playful,
            "wild" | "lively" => Character::Lively,
            "zufall" | "random" => Character::Random,
            _ => Character::Calm,
        }
    }

    /// Her traits with this character. Each cat keeps something of her own: boldness, how long
    /// she likes being petted, fetching, and a little of every other trait.
    pub fn personality(self, seed: u64) -> Personality {
        let own = Personality::roll(seed);
        // energy, curious, playful, cuddly, vocal, activity, sleep
        let [energy, curious, playful, cuddly, vocal, activity, sleep] = match self {
            Character::Lazy => [0.15, 0.25, 0.2, 0.5, 0.2, 0.45, 1.6],
            Character::Calm => [0.4, 0.45, 0.45, 0.55, 0.35, 1.0, 1.0],
            Character::Curious => [0.6, 0.9, 0.5, 0.45, 0.45, 1.7, 0.7],
            Character::Playful => [0.65, 0.55, 0.9, 0.7, 0.55, 2.0, 0.65],
            Character::Lively => [0.85, 0.7, 0.8, 0.5, 0.65, 2.8, 0.45],
            Character::Random => return own,
        };
        let near = |base: f32, mine: f32| (base + (mine - 0.5) * 0.2).clamp(0.05, 0.95);
        Personality {
            energy: near(energy, own.energy),
            curious: near(curious, own.curious),
            playful: near(playful, own.playful),
            cuddly: near(cuddly, own.cuddly),
            vocal: near(vocal, own.vocal),
            activity,
            sleep,
            ..own
        }
    }
}

/// Needs, all 0..1 (1 = strong need), drifting over time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Needs {
    /// 1 = rested.
    pub energy: f32,
    pub play: f32,
    pub explore: f32,
    pub attention: f32,
    pub groom: f32,
}

impl Default for Needs {
    fn default() -> Self {
        Needs { energy: 0.8, play: 0.4, explore: 0.5, attention: 0.3, groom: 0.3 }
    }
}

/// How strongly the day pulls her towards activity (cats are most lively at dawn and dusk).
pub fn day_activity(hour: f32) -> f32 {
    let bump = |c: f32, w: f32| {
        let d = ((hour - c + 12.0).rem_euclid(24.0) - 12.0) / w;
        (-d * d).exp()
    };
    (0.25 + 0.75 * bump(7.0, 1.8).max(bump(19.5, 2.2)) + 0.25 * bump(15.0, 3.0)).min(1.0)
}

impl Needs {
    /// Drift over `dt` seconds. `asleep`, `active` (running, playing) and the time of day
    /// change the rates.
    pub fn tick(&mut self, dt: f32, me: &Personality, asleep: bool, active: f32, hour: f32) {
        let day = day_activity(hour);
        if asleep {
            self.energy += dt / (35.0 * 60.0) * (1.3 - day * 0.5);
        } else {
            self.energy -= dt / (3.0 * 3600.0) * (0.6 + active * 4.0) * (1.4 - day * 0.6) * (1.2 - me.energy * 0.4);
        }
        self.play += dt / (2.2 * 3600.0) * (0.4 + me.playful) * (0.5 + day) * if asleep { 0.3 } else { 1.0 };
        self.explore += dt / (40.0 * 60.0) * (0.4 + me.curious) * if asleep { 0.2 } else { 1.0 };
        self.attention += dt / (2.0 * 3600.0) * (0.3 + me.cuddly) * if asleep { 0.2 } else { 1.0 };
        self.groom += dt / (75.0 * 60.0) * if asleep { 0.3 } else { 1.0 };
        self.clamp();
    }

    pub fn clamp(&mut self) {
        for v in [&mut self.energy, &mut self.play, &mut self.explore, &mut self.attention, &mut self.groom] {
            *v = v.clamp(0.0, 1.0);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sensitivity {
    Off,
    Relaxed,
    Normal,
    Diva,
}

impl Sensitivity {
    pub fn factor(self) -> f32 {
        match self {
            Sensitivity::Off => 0.0,
            Sensitivity::Relaxed => 0.5,
            Sensitivity::Normal => 1.0,
            Sensitivity::Diva => 2.0,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Sensitivity::Off => "aus",
            Sensitivity::Relaxed => "gelassen",
            Sensitivity::Normal => "normal",
            Sensitivity::Diva => "diva",
        }
    }
    pub fn parse(s: &str) -> Sensitivity {
        match s.trim() {
            "aus" | "off" => Sensitivity::Off,
            "gelassen" | "relaxed" => Sensitivity::Relaxed,
            "diva" => Sensitivity::Diva,
            _ => Sensitivity::Normal,
        }
    }
}

/// How offended she is, as she shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    Fine,
    /// Turns away, tail twitches, invites less.
    Miffed,
    /// Back to the cursor, ears back, ignores the first attempt to play.
    Offended,
    /// Withdraws to the edge or another monitor, grooms demonstratively.
    Sulking,
}

/// The toys, for preferences.
pub const TOYS: [&str; 3] = ["feder", "laser", "ball"];

/// Feelings and memory that are saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Mood {
    /// 0..100.
    pub affection: f32,
    /// 0..100.
    pub hurt: f32,
    /// Unix seconds.
    pub last_seen: f64,
    pub last_play: f64,
    pub last_invite: f64,
    /// Present time (seconds) since the last play, counted only while she is visible and
    /// someone is at the computer.
    pub lonely: f32,
    pub treats_today: u32,
    pub treat_day: i64,
    /// Learned liking of each toy.
    pub toy_like: [f32; 3],
    /// Attempts still ignored while offended or sulking.
    pub cold_shoulder: u32,
    pub played_total: f64,
    pub petted_total: f64,
    pub invites_accepted: u32,
    pub invites_ignored: u32,
    /// The time she came back from a long absence (to greet), unix seconds.
    pub welcome: bool,
    pub energy: f32,
}

impl Default for Mood {
    fn default() -> Self {
        Mood {
            affection: 40.0,
            hurt: 0.0,
            last_seen: 0.0,
            last_play: 0.0,
            last_invite: 0.0,
            lonely: 0.0,
            treats_today: 0,
            treat_day: 0,
            toy_like: [0.5, 0.5, 0.5],
            cold_shoulder: 0,
            played_total: 0.0,
            petted_total: 0.0,
            invites_accepted: 0,
            invites_ignored: 0,
            welcome: false,
            energy: 0.8,
        }
    }
}

pub const TREATS_PER_DAY: u32 = 4;

impl Mood {
    pub fn stage(&self, sens: Sensitivity) -> Stage {
        if sens == Sensitivity::Off {
            return Stage::Fine;
        }
        match self.hurt {
            h if h >= 78.0 => Stage::Sulking,
            h if h >= 48.0 => Stage::Offended,
            h if h >= 20.0 => Stage::Miffed,
            _ => Stage::Fine,
        }
    }

    /// Called at start: after a long absence she is simply glad you're back.
    pub fn arrive(&mut self, now: f64) {
        if self.last_seen > 0.0 && now - self.last_seen > 2.0 * 86400.0 {
            self.hurt = 0.0;
            self.cold_shoulder = 0;
            self.lonely = 0.0;
            self.welcome = true;
        } else if self.last_seen > 0.0 && now - self.last_seen > 4.0 * 3600.0 {
            self.welcome = true;
        }
        self.last_seen = now;
    }

    /// Time passes while she is visible and someone is there.
    pub fn present(&mut self, dt: f32, sens: Sensitivity) {
        self.lonely += dt;
        // After six hours of presence without any play, being ignored starts to sting.
        if self.lonely > 6.0 * 3600.0 {
            self.hurt += dt / 3600.0 * 3.5 * sens.factor();
        }
        // Affection fades very slowly.
        self.affection -= dt / 86400.0 * 1.5;
        self.clamp();
    }

    fn reconcile(&mut self, amount: f32) {
        // The fonder she is of you, the quicker she forgives.
        self.hurt -= amount * (0.6 + self.affection / 80.0);
        if self.hurt < 20.0 {
            self.cold_shoulder = 0;
        }
    }

    pub fn played(&mut self, dt: f32, toy: usize, now: f64) {
        self.reconcile(dt * 0.25);
        self.affection += dt * 0.02;
        self.lonely = 0.0;
        self.last_play = now;
        self.played_total += dt as f64;
        if toy < 3 {
            self.toy_like[toy] = (self.toy_like[toy] + dt * 0.0015).min(1.0);
            for (i, l) in self.toy_like.iter_mut().enumerate() {
                if i != toy {
                    *l = (*l - dt * 0.0005).max(0.0);
                }
            }
        }
        self.clamp();
    }

    pub fn petted(&mut self, dt: f32) {
        self.reconcile(dt * 0.15);
        self.affection += dt * 0.012;
        self.lonely = (self.lonely - dt * 30.0).max(0.0);
        self.petted_total += dt as f64;
        self.clamp();
    }

    /// A treat. Returns false when she had enough for today.
    pub fn treat(&mut self, day: i64) -> bool {
        if self.treat_day != day {
            self.treat_day = day;
            self.treats_today = 0;
        }
        if self.treats_today >= TREATS_PER_DAY {
            return false;
        }
        self.treats_today += 1;
        self.reconcile(9.0);
        self.affection += 0.6;
        self.clamp();
        true
    }

    pub fn invite_accepted(&mut self) {
        self.invites_accepted += 1;
        self.affection += 2.0;
        self.reconcile(8.0);
        self.lonely = 0.0;
        self.clamp();
    }

    pub fn invite_ignored(&mut self, sens: Sensitivity) {
        self.invites_ignored += 1;
        self.hurt += 9.0 * sens.factor();
        self.clamp();
        // The first attempts are ignored when offended.
        match self.stage(sens) {
            Stage::Offended => self.cold_shoulder = self.cold_shoulder.max(1),
            Stage::Sulking => self.cold_shoulder = self.cold_shoulder.max(3),
            _ => {}
        }
    }

    /// Picked up and held for a long time, or overstimulated: a small grudge.
    pub fn annoyed(&mut self, amount: f32, sens: Sensitivity) {
        self.hurt += amount * sens.factor().min(1.0);
        self.clamp();
    }

    fn clamp(&mut self) {
        self.affection = self.affection.clamp(0.0, 100.0);
        self.hurt = self.hurt.clamp(0.0, 100.0);
    }

    /// The favourite toy right now (with a little randomness from the caller).
    pub fn favourite(&self) -> usize {
        let mut best = 0;
        for i in 1..3 {
            if self.toy_like[i] > self.toy_like[best] {
                best = i;
            }
        }
        best
    }

    pub fn save(&self, needs: &Needs) -> String {
        let mut s = String::new();
        let mut kv = |k: &str, v: String| {
            s.push_str(k);
            s.push('=');
            s.push_str(&v);
            s.push('\n');
        };
        kv("zuneigung", format!("{:.2}", self.affection));
        kv("gekraenkt", format!("{:.2}", self.hurt));
        kv("zuletzt_gesehen", format!("{:.0}", self.last_seen));
        kv("zuletzt_gespielt", format!("{:.0}", self.last_play));
        kv("zuletzt_eingeladen", format!("{:.0}", self.last_invite));
        kv("einsam", format!("{:.0}", self.lonely));
        kv("leckerli_heute", format!("{}", self.treats_today));
        kv("leckerli_tag", format!("{}", self.treat_day));
        kv("spielzeug", format!("{:.3},{:.3},{:.3}", self.toy_like[0], self.toy_like[1], self.toy_like[2]));
        kv("kalte_schulter", format!("{}", self.cold_shoulder));
        kv("gespielt_gesamt", format!("{:.0}", self.played_total));
        kv("gestreichelt_gesamt", format!("{:.0}", self.petted_total));
        kv("einladungen_angenommen", format!("{}", self.invites_accepted));
        kv("einladungen_ignoriert", format!("{}", self.invites_ignored));
        kv("energie", format!("{:.3}", needs.energy));
        kv("spieltrieb", format!("{:.3}", needs.play));
        kv("neugier", format!("{:.3}", needs.explore));
        kv("aufmerksamkeit", format!("{:.3}", needs.attention));
        kv("putzen", format!("{:.3}", needs.groom));
        s
    }

    pub fn load(text: &str) -> (Mood, Needs) {
        let mut m = Mood::default();
        let mut n = Needs::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            let f = || v.parse::<f64>().unwrap_or(0.0);
            match k.trim() {
                "zuneigung" => m.affection = f() as f32,
                "gekraenkt" => m.hurt = f() as f32,
                "zuletzt_gesehen" => m.last_seen = f(),
                "zuletzt_gespielt" => m.last_play = f(),
                "zuletzt_eingeladen" => m.last_invite = f(),
                "einsam" => m.lonely = f() as f32,
                "leckerli_heute" => m.treats_today = f() as u32,
                "leckerli_tag" => m.treat_day = f() as i64,
                "spielzeug" => {
                    for (i, p) in v.split(',').take(3).enumerate() {
                        m.toy_like[i] = p.trim().parse().unwrap_or(0.5);
                    }
                }
                "kalte_schulter" => m.cold_shoulder = f() as u32,
                "gespielt_gesamt" => m.played_total = f(),
                "gestreichelt_gesamt" => m.petted_total = f(),
                "einladungen_angenommen" => m.invites_accepted = f() as u32,
                "einladungen_ignoriert" => m.invites_ignored = f() as u32,
                "energie" => n.energy = f() as f32,
                "spieltrieb" => n.play = f() as f32,
                "neugier" => n.explore = f() as f32,
                "aufmerksamkeit" => n.attention = f() as f32,
                "putzen" => n.groom = f() as f32,
                _ => {}
            }
        }
        m.clamp();
        n.clamp();
        (m, n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_have_names_and_differ_in_activity() {
        for c in Character::ALL {
            assert_eq!(Character::parse(c.name()), c);
        }
        assert_eq!(Character::parse(""), Character::Calm);
        assert_eq!(Character::parse("quatsch"), Character::Calm);
        let of = |c: Character| c.personality(7);
        assert!(of(Character::Lazy).activity < of(Character::Calm).activity);
        assert!(of(Character::Calm).activity < of(Character::Curious).activity);
        assert!(of(Character::Curious).activity < of(Character::Lively).activity);
        assert!(of(Character::Lazy).sleep > of(Character::Lively).sleep);
        assert_eq!(of(Character::Random), Personality::roll(7));
        assert_ne!(Character::Calm.personality(1), Character::Calm.personality(2), "each cat keeps her own");
    }

    #[test]
    fn stages_and_forgiving() {
        let mut m = Mood::default();
        let s = Sensitivity::Normal;
        assert_eq!(m.stage(s), Stage::Fine);
        for _ in 0..3 {
            m.invite_ignored(s);
        }
        assert_eq!(m.stage(s), Stage::Miffed);
        for _ in 0..3 {
            m.invite_ignored(s);
        }
        assert_eq!(m.stage(s), Stage::Offended);
        assert_eq!(m.cold_shoulder, 1);
        assert_eq!(m.stage(Sensitivity::Off), Stage::Fine);
        // A few minutes of play make up for it.
        for _ in 0..240 {
            m.played(1.0, 0, 0.0);
        }
        assert_eq!(m.stage(s), Stage::Fine);
        assert_eq!(m.cold_shoulder, 0);
    }

    #[test]
    fn a_long_absence_is_forgiven() {
        let mut m = Mood { hurt: 90.0, last_seen: 1000.0, ..Mood::default() };
        m.arrive(1000.0 + 3.0 * 86400.0);
        assert_eq!(m.hurt, 0.0);
        assert!(m.welcome);
    }

    #[test]
    fn treats_are_limited_and_memory_round_trips() {
        let mut m = Mood::default();
        for _ in 0..TREATS_PER_DAY {
            assert!(m.treat(5));
        }
        assert!(!m.treat(5));
        assert!(m.treat(6));
        let n = Needs { energy: 0.25, ..Needs::default() };
        let (m2, n2) = Mood::load(&m.save(&n));
        assert_eq!(m2.treats_today, m.treats_today);
        assert!((m2.affection - m.affection).abs() < 0.01);
        assert!((n2.energy - 0.25).abs() < 1e-3);
    }

    #[test]
    fn dawn_and_dusk_are_lively() {
        assert!(day_activity(7.0) > 0.9);
        assert!(day_activity(19.5) > 0.9);
        assert!(day_activity(3.0) < 0.4);
        assert!(day_activity(13.0) < day_activity(19.0));
    }
}
