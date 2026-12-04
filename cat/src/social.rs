//! Pairwise relationships and short, optional interactions between resident cats.
//!
//! This module contains no I/O. IDs are assigned by the host and must remain stable when cats
//! are reordered. The host owns the returned persistence text and advances the group once per
//! simulation step, before applying each signal to its matching cat.

use std::collections::BTreeMap;
use crate::math::{v2, V2};
use crate::world::Surface;

#[derive(Clone, Copy, Debug)]
pub struct AnimalView {
    pub id: u64,
    pub pos: V2,
    pub surface: Option<Surface>,
    /// Screen pixels per cat-space unit.
    pub scale: f32,
    /// False while held, hidden, playing with the user, or otherwise unavailable.
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocialAction { Approach, Greet, Groom, Nap, Chase, Avoid }

#[derive(Clone, Copy, Debug)]
pub struct SocialSignal {
    pub id: u64,
    pub action: SocialAction,
    /// Desired feet position on the current surface, when movement is needed.
    pub target: V2,
    pub partner: V2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Relationship {
    pub familiarity: f32,
    pub affinity: f32,
    /// Last day for which calm proximity earned relationship progress.
    pub last_day: i64,
}
impl Default for Relationship {
    fn default() -> Self { Self { familiarity: 0.0, affinity: 0.0, last_day: i64::MIN } }
}

#[derive(Clone, Copy, Debug)]
struct Encounter {
    pair: (u64, u64),
    action: SocialAction,
    center: V2,
    separation: f32,
    elapsed: f32,
    arrived: bool,
    a_left: bool,
}

/// One group per set of resident cats. A single cat always yields no signals.
#[derive(Default)]
pub struct SocialGroup {
    pairs: BTreeMap<(u64, u64), Relationship>,
    active: Option<Encounter>,
    cooldown: f32,
    sequence: u64,
    /// Seconds of calm proximity accumulated today for a particular pair.
    contact: BTreeMap<(u64, u64), (i64, f32)>,
    /// A brief need for space after being crowded; deliberately not persisted.
    grumpy: BTreeMap<u64, f32>,
}

fn key(a: u64, b: u64) -> (u64, u64) { if a < b { (a, b) } else { (b, a) } }
fn valid(v: &AnimalView) -> bool {
    v.ready && v.surface.is_some() && v.pos.x.is_finite() && v.pos.y.is_finite() && v.scale.is_finite() && v.scale > 0.0
}

impl SocialGroup {
    pub fn relationship(&self, a: u64, b: u64) -> Relationship {
        self.pairs.get(&key(a, b)).copied().unwrap_or_default()
    }

    /// Stable, line-oriented data; invalid lines are ignored and values are clamped.
    pub fn load(text: &str) -> Self {
        let mut group = Self::default();
        for line in text.lines() {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields.len() != 5 { continue; }
            let (Ok(a), Ok(b), Ok(familiarity), Ok(affinity), Ok(last_day)) =
                (fields[0].parse::<u64>(), fields[1].parse::<u64>(), fields[2].parse::<f32>(), fields[3].parse::<f32>(), fields[4].parse::<i64>()) else { continue };
            if a == b || !familiarity.is_finite() || !affinity.is_finite() { continue; }
            group.pairs.insert(key(a, b), Relationship { familiarity: familiarity.clamp(0.0, 1.0), affinity: affinity.clamp(-1.0, 1.0), last_day });
        }
        group
    }

    pub fn save(&self) -> String {
        use std::fmt::Write;
        let mut text = String::new();
        for (&(a, b), r) in &self.pairs {
            let _ = writeln!(text, "{a} {b} {} {} {}", r.familiarity, r.affinity, r.last_day);
        }
        text
    }

    /// Advance the group and return at most one signal per participant. `day` is the local day
    /// number; absent or unavailable cats do not gain familiarity or initiate interactions.
    pub fn update(&mut self, dt: f32, day: i64, animals: &[AnimalView]) -> Vec<SocialSignal> {
        let dt = if dt.is_finite() { dt.clamp(0.0, 1.0) } else { 0.0 };
        self.grumpy.retain(|_, time| { *time -= dt; *time > 0.0 });
        let mut crowded = false;
        let mut eligible = Vec::new();
        for (i, a) in animals.iter().enumerate() {
            if !valid(a) { continue; }
            for b in &animals[i + 1..] {
                if a.id == b.id || !valid(b) || a.surface != b.surface || (a.pos.y - b.pos.y).abs() > 25.0 { continue; }
                let dist = (a.pos.x - b.pos.x).abs();
                let scale = ((a.scale + b.scale) * 0.5).clamp(0.5, 4.0);
                if dist > 300.0 * scale { continue; }
                if dist < 12.0 * scale && !self.grumpy.contains_key(&a.id) && !self.grumpy.contains_key(&b.id) {
                    self.grumpy.insert(a.id, 15.0);
                    self.grumpy.insert(b.id, 15.0);
                    crowded = true;
                }
                let k = key(a.id, b.id);
                let r = self.pairs.entry(k).or_default();
                let contact = self.contact.entry(k).or_insert((day, 0.0));
                if contact.0 != day { *contact = (day, 0.0); }
                if day > r.last_day {
                    contact.1 += dt;
                    if contact.1 >= 30.0 {
                        r.familiarity = (r.familiarity + 0.20).min(1.0);
                        r.affinity = (r.affinity + 0.18).min(1.0);
                        r.last_day = day;
                    }
                }
                eligible.push((k, scale));
            }
        }
        if crowded { self.active = None; self.cooldown = 0.0; }
        self.cooldown = (self.cooldown - dt).max(0.0);
        if self.active.is_none() && self.cooldown <= 0.0 && !eligible.is_empty() {
            eligible.sort_unstable_by_key(|x| x.0);
            let (pair, scale) = eligible[self.sequence as usize % eligible.len()];
            let a = animals.iter().find(|x| x.id == pair.0).unwrap();
            let b = animals.iter().find(|x| x.id == pair.1).unwrap();
            let relation = self.relationship(pair.0, pair.1);
            let action = if relation.affinity < -0.2 || self.grumpy.contains_key(&pair.0) || self.grumpy.contains_key(&pair.1) { SocialAction::Avoid }
                else if relation.familiarity < 0.4 { SocialAction::Greet }
                else { match self.sequence % 4 { 0 => SocialAction::Greet, 1 => SocialAction::Groom, 2 => SocialAction::Nap, _ => SocialAction::Chase } };
            self.sequence = self.sequence.wrapping_add(1);
            let separation = match action { SocialAction::Nap => 90.0, SocialAction::Avoid => 150.0, _ => 40.0 } * scale;
            self.active = Some(Encounter { pair, action, center: v2((a.pos.x + b.pos.x) * 0.5, (a.pos.y + b.pos.y) * 0.5), separation, elapsed: 0.0, arrived: false, a_left: a.pos.x <= b.pos.x });
        }
        let Some(mut encounter) = self.active else { return Vec::new() };
        let Some(a) = animals.iter().find(|a| a.id == encounter.pair.0 && valid(a)) else { self.active = None; self.cooldown = 30.0; return Vec::new() };
        let Some(b) = animals.iter().find(|a| a.id == encounter.pair.1 && valid(a)) else { self.active = None; self.cooldown = 30.0; return Vec::new() };
        if a.surface != b.surface || (a.pos.y - b.pos.y).abs() > 25.0 { self.active = None; self.cooldown = 30.0; return Vec::new() }
        encounter.elapsed += dt;
        let sign = if encounter.a_left { -1.0 } else { 1.0 };
        let mut ta = v2(encounter.center.x + sign * encounter.separation * 0.5, a.pos.y);
        let mut tb = v2(encounter.center.x - sign * encounter.separation * 0.5, b.pos.y);
        if !encounter.arrived && (a.pos.x - ta.x).abs() < 15.0 && (b.pos.x - tb.x).abs() < 15.0 {
            encounter.arrived = true;
            encounter.elapsed = 0.0;
        }
        if encounter.arrived && encounter.action == SocialAction::Chase {
            // Shift the whole formation back and forth; the trailing cat alternates.
            let direction = if (encounter.elapsed / 3.0) as u32 % 2 == 0 { 1.0 } else { -1.0 };
            ta.x += direction * encounter.separation;
            tb.x += direction * encounter.separation;
        }
        let limit = if encounter.arrived { match encounter.action { SocialAction::Nap => 45.0, SocialAction::Chase => 12.0, _ => 8.0 } } else { 20.0 };
        if encounter.elapsed >= limit { self.active = None; self.cooldown = 90.0; return Vec::new(); }
        let action = if encounter.arrived { encounter.action } else { SocialAction::Approach };
        self.active = Some(encounter);
        vec![SocialSignal { id: a.id, action, target: ta, partner: b.pos }, SocialSignal { id: b.id, action, target: tb, partner: a.pos }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(id: u64, x: f32) -> AnimalView {
        AnimalView { id, pos: v2(x, 100.0), surface: Some(Surface::Floor), scale: 1.0, ready: true }
    }

    fn friends(group: &mut SocialGroup) {
        group.pairs.insert((1, 2), Relationship { familiarity: 0.8, affinity: 0.8, last_day: 0 });
    }

    #[test]
    fn friends_develop_over_distinct_days_and_survive_round_trip() {
        let mut group = SocialGroup::default();
        let cats = [cat(1, -20.0), cat(2, 20.0)];
        for day in 1..=5 {
            for _ in 0..30 { group.update(1.0, day, &cats); }
        }
        let relation = group.relationship(2, 1);
        assert!(relation.familiarity >= 0.99 && relation.affinity >= 0.89);
        let loaded = SocialGroup::load(&group.save());
        assert_eq!(loaded.relationship(1, 2), relation);
        let mut loaded = loaded;
        for _ in 0..90 { loaded.update(1.0, 5, &cats); }
        assert_eq!(loaded.relationship(1, 2), relation);
        assert!(SocialGroup::load("1 2 NaN 0 1\n1 1 1 1 1\n").pairs.is_empty());
    }

    #[test]
    fn friends_nap_at_distinct_stable_positions() {
        let mut group = SocialGroup::default();
        friends(&mut group);
        group.sequence = 2;
        let signals = group.update(0.1, 1, &[cat(1, -45.0), cat(2, 45.0)]);
        assert_eq!(signals.len(), 2);
        assert!(signals.iter().all(|s| s.action == SocialAction::Nap));
        assert!((signals[0].target.x - signals[1].target.x).abs() >= 80.0);
        let again = group.update(0.1, 1, &[cat(1, -45.0), cat(2, 45.0)]);
        assert_eq!(signals[0].target, again[0].target);
        assert_eq!(signals[1].target, again[1].target);
    }

    #[test]
    fn chase_alternates_and_ends() {
        let mut group = SocialGroup::default();
        friends(&mut group);
        group.sequence = 3;
        let cats = [cat(1, -20.0), cat(2, 20.0)];
        let first = group.update(1.0, 1, &cats);
        assert_eq!(first[0].action, SocialAction::Chase);
        let mut later = Vec::new();
        for _ in 0..3 { later = group.update(1.0, 1, &cats); }
        assert!(first[0].target.x > later[0].target.x);
        for _ in 0..9 { later = group.update(1.0, 1, &cats); }
        assert!(later.is_empty());
    }

    #[test]
    fn crowding_asks_for_space() {
        let mut group = SocialGroup::default();
        let signals = group.update(0.1, 1, &[cat(1, -2.0), cat(2, 2.0)]);
        assert_eq!(signals.len(), 2);
        assert_eq!(signals[0].action, SocialAction::Approach);
        assert!((signals[0].target.x - signals[1].target.x).abs() >= 150.0);
    }

    #[test]
    fn formation_keeps_its_sides_if_cats_cross() {
        let mut group = SocialGroup::default();
        let first = group.update(0.1, 1, &[cat(1, -100.0), cat(2, 100.0)]);
        let crossed = group.update(0.1, 1, &[cat(1, 10.0), cat(2, -10.0)]);
        assert_eq!(first[0].target, crossed[0].target);
        assert_eq!(first[1].target, crossed[1].target);
        assert!(SocialGroup::default().update(1.0, 1, &[cat(1, 0.0)]).is_empty());
    }
}
