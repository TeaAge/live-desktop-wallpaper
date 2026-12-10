//! Several animals in one world.
//!
//! A [`Group`] owns a few [`Cat`]s. Each one stays a complete single animal (its own body,
//! mood, needs, personality, memory and bonds); the group only does what a shared desktop
//! does: it gives every animal the same desk, and before every step tells each one what the
//! others look like (a list of [`Peer`]s: where they are, what they are doing, whether they are
//! asleep, what they are showing towards whom). A group of one behaves exactly like a lone cat.

use crate::sim::{Cat, Input, Settings};
use crate::social::{AnimalId, Peer};
use crate::world::Desk;

#[derive(Default)]
pub struct Group {
    cats: Vec<Cat>,
}

impl Group {
    pub fn new() -> Group {
        Group::default()
    }

    /// A new animal with the next free id. Returns the id.
    pub fn add(&mut self, settings: Settings, desk: &Desk, memory: Option<&str>, now: f64) -> AnimalId {
        let id = (1..).find(|i| self.cats.iter().all(|c| c.id != *i)).unwrap_or(1);
        self.add_with_id(id, settings, desk, memory, now);
        id
    }

    /// A new animal with the id it had before (bonds in the others' memories name it). An
    /// animal already there with that id is replaced.
    pub fn add_with_id(&mut self, id: AnimalId, settings: Settings, desk: &Desk, memory: Option<&str>, now: f64) {
        let mut cat = Cat::new(settings, desk, memory, now);
        cat.id = id;
        self.cats.retain(|c| c.id != id);
        self.cats.push(cat);
    }

    pub fn remove(&mut self, id: AnimalId) -> Option<Cat> {
        let i = self.cats.iter().position(|c| c.id == id)?;
        Some(self.cats.remove(i))
    }

    pub fn len(&self) -> usize {
        self.cats.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cats.is_empty()
    }

    pub fn get(&self, id: AnimalId) -> Option<&Cat> {
        self.cats.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: AnimalId) -> Option<&mut Cat> {
        self.cats.iter_mut().find(|c| c.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Cat> {
        self.cats.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Cat> {
        self.cats.iter_mut()
    }

    /// The desktop changed (windows moved, opened, closed; monitors).
    pub fn set_desk(&mut self, desk: &Desk) {
        for c in &mut self.cats {
            c.set_desk(desk);
        }
    }

    /// Advance everybody by `dt` seconds.
    pub fn update(&mut self, dt: f32, input: &Input) {
        // Everybody sees the others as they were at the end of the last step, so the order
        // they are updated in makes no difference.
        let seen: Vec<Peer> = self.cats.iter().filter(|c| c.visible()).map(|c| c.peer()).collect();
        for cat in &mut self.cats {
            let id = cat.id;
            cat.set_peers(seen.iter().filter(|p| p.id != id).cloned().collect());
            cat.update(dt, input);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::Kind;
    use crate::math::*;
    use crate::sim::Event;
    use crate::world::{Monitor, Rect, Window};

    const NOW: f64 = 1_700_000_000.0;

    fn desk() -> Desk {
        Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![Window { id: 1, rect: Rect::new(200.0, 700.0, 900.0, 1040.0), foreground: false, caption: 31.0, still: 500.0 }],
        }
    }

    fn input(now: f64) -> Input {
        // Someone is at the computer, but not doing anything with the mouse.
        Input { now, hour: 15.0, day: 1, cursor: v2(1800.0, 60.0), keys: 1e4, idle: 5.0, ..Default::default() }
    }

    fn two(seed: u64, a_of_b: &str, b_of_a: &str) -> Group {
        let d = desk();
        let mut g = Group::new();
        g.add_with_id(1, Settings { seed, ..Settings::default() }, &d, Some(&format!("bindung_2={a_of_b}\n")), NOW);
        g.add_with_id(2, Settings { seed: seed + 100, coat: 3, ..Settings::default() }, &d, Some(&format!("bindung_1={b_of_a}\n")), NOW);
        g
    }

    /// Run for `seconds`, calling `watch` after every step.
    fn run(g: &mut Group, seconds: f32, dt: f32, mut watch: impl FnMut(&Group)) {
        let mut i = input(NOW);
        let steps = (seconds / dt) as usize;
        for _ in 0..steps {
            i.now += dt as f64;
            g.update(dt, &i);
            watch(g);
        }
    }

    #[test]
    fn animals_have_their_own_id_state_and_memory() {
        let d = desk();
        let mut g = Group::new();
        let a = g.add(Settings { seed: 1, ..Settings::default() }, &d, None, NOW);
        let b = g.add(Settings { seed: 2, ..Settings::default() }, &d, None, NOW);
        assert_ne!(a, b);
        assert_eq!(g.len(), 2);
        // A treat for one is nothing to the other.
        let i = input(NOW);
        g.get_mut(a).unwrap().event(Event::Treat, &i);
        assert_eq!(g.get(a).unwrap().mood.treats_today, 1);
        assert_eq!(g.get(b).unwrap().mood.treats_today, 0);
        assert_ne!(g.get(a).unwrap().me, g.get(b).unwrap().me, "own character each");
        assert_ne!(g.get(a).unwrap().memory(), g.get(b).unwrap().memory());
        // Ids are kept when one leaves and a new one comes.
        assert!(g.remove(a).is_some());
        assert!(g.get(a).is_none());
        assert_eq!(g.add(Settings::default(), &d, None, NOW), a);
    }

    #[test]
    fn each_sees_the_others_but_not_herself() {
        let mut g = two(5, "0,0,0", "0,0,0");
        run(&mut g, 1.0, 0.1, |_| {});
        for c in g.iter() {
            assert_eq!(c.peers().len(), 1);
            assert_ne!(c.peers()[0].id, c.id);
            let other = g.get(c.peers()[0].id).unwrap();
            // What she sees is where the other is (as of the last step).
            assert!((c.peers()[0].pos - other.pos()).len() < 60.0);
        }
        // A hidden animal is not seen.
        g.get_mut(2).unwrap().event(Event::Hide, &input(NOW));
        run(&mut g, 3.0, 0.1, |_| {});
        assert!(g.get(1).unwrap().peers().is_empty());
    }

    #[test]
    fn one_animal_in_a_group_is_the_same_as_alone() {
        let d = desk();
        let settings = Settings { seed: 9, ..Settings::default() };
        let mut alone = Cat::new(settings.clone(), &d, None, NOW);
        let mut g = Group::new();
        g.add_with_id(0, settings, &d, None, NOW);
        let mut i = input(NOW);
        for step in 0..6000 {
            i.now += 0.1;
            alone.update(0.1, &i);
            g.update(0.1, &i);
            let c = g.get(0).unwrap();
            assert_eq!((alone.pos(), alone.activity()), (c.pos(), c.activity()), "step {step}");
        }
    }

    #[test]
    fn she_watches_the_other_being_played_with_and_is_a_little_envious_but_not_often() {
        use crate::toys::ToyKind;
        let (mut envious, mut total_time) = (0, 0.0f32);
        for seed in 40..46 {
            let mut g = two(seed, "0.9,0.6,0", "0.9,0.6,0");
            let mut i = input(NOW);
            let mut last = Kind::Rest;
            let mut played = 0.0f32;
            // Someone plays with cat 2 every ten minutes for as long as the game lasts.
            for step in 0..(7200.0 / 0.1) as usize {
                i.now += 0.1;
                if step % 6000 == 5 {
                    g.get_mut(2).unwrap().event(Event::Play(ToyKind::Feather), &i);
                }
                g.update(0.1, &i);
                let (a, b) = (g.get(1).unwrap(), g.get(2).unwrap());
                if b.playing() {
                    played += 0.1;
                }
                if a.activity() == Kind::Envy && last != Kind::Envy {
                    envious += 1;
                }
                last = a.activity();
            }
            total_time += played;
        }
        assert!(total_time > 600.0, "the game was on for {total_time} s");
        // Over twelve hours of play: sometimes, never a habit.
        assert!(envious >= 1 && envious <= 12, "{envious}");
    }

    #[test]
    fn friends_greet_nose_to_nose_and_never_hiss() {
        let mut met = 0;
        for seed in [3, 4, 5] {
            let mut g = two(seed, "0.9,0.8,0", "0.9,0.8,0");
            let mut noses = 0;
            run(&mut g, 1800.0, 0.1, |g| {
                for c in g.iter() {
                    assert_ne!(c.activity(), Kind::Hiss);
                    if c.activity() == Kind::Nose {
                        noses += 1;
                    }
                }
            });
            if noses > 0 {
                met += 1;
            }
        }
        assert!(met >= 2, "friends greeted in {met} of 3 half hours");
    }

    #[test]
    fn someone_who_wants_peace_hisses_and_the_other_takes_the_hint() {
        // Cat 2 dislikes cat 1. Whenever cat 1 comes over, she is answered with a hiss, and
        // after it cat 1 likes cat 2 less and no longer pushes in.
        let mut hissed = 0;
        for seed in 20..28 {
            let mut g = two(seed, "0.2,0.0,0", "0.6,-0.9,0");
            let mut hiss_seen = false;
            let mut backed_off = false;
            run(&mut g, 1800.0, 0.1, |g| {
                let (a, b) = (g.get(1).unwrap(), g.get(2).unwrap());
                if b.activity() == Kind::Hiss {
                    hiss_seen = true;
                }
                if hiss_seen && a.activity() == Kind::Ignore {
                    backed_off = true;
                }
            });
            if hiss_seen {
                hissed += 1;
                assert!(backed_off, "seed {seed}: the hiss was not taken as a hint");
                assert!(g.get(1).unwrap().bonds().get(2).affinity < 0.0, "seed {seed}");
                assert!(g.get(2).unwrap().bonds().get(1).affinity <= -0.9 + 1e-3, "seed {seed}: she keeps her opinion");
            }
        }
        assert!(hissed >= 4, "only {hissed} of 8 pairs ever had a hissing match");
    }

    #[test]
    fn strangers_become_friends_over_time() {
        // Two strangers sharing a desktop for a working day: they notice each other, meet
        // (sometimes with a hiss, mostly well), and end up knowing each other.
        let mut g = two(31, "0,0,0", "0,0,0");
        let mut kinds = std::collections::HashSet::new();
        run(&mut g, 8.0 * 3600.0, 0.25, |g| {
            for c in g.iter() {
                kinds.insert(c.activity());
            }
        });
        for c in g.iter() {
            let b = c.bonds().get(3 - c.id);
            assert!(b.familiarity > 0.15, "cat {}: {b:?}", c.id);
            assert!(b.affinity > 0.0, "cat {}: {b:?}", c.id);
        }
        assert!(kinds.contains(&Kind::Notice) && kinds.contains(&Kind::Nose), "{kinds:?}");
    }

    #[test]
    fn meetings_vary_and_a_pair_does_not_repeat_itself() {
        // Different pairs (and the same pair on another day) do not play the same scene: at
        // least half of two dozen pairs meet in a way of their own.
        let mut scenes = std::collections::HashSet::new();
        for seed in 40..64 {
            let mut g = two(seed, "0,0,0", "0,0,0");
            let mut order = Vec::new();
            run(&mut g, 3.0 * 3600.0, 0.25, |g| {
                let k = g.get(1).unwrap().activity();
                if matches!(k, Kind::Notice | Kind::Approach | Kind::Nose | Kind::Ignore | Kind::Hiss) && order.last() != Some(&k) {
                    order.push(k);
                }
            });
            assert!(order.len() >= 4, "seed {seed}: {order:?}");
            scenes.insert(order.iter().take(12).map(|k| k.name()).collect::<Vec<_>>().join(","));
        }
        assert!(scenes.len() >= 12, "{scenes:?}");
    }

    #[test]
    fn bonds_are_kept_in_the_memory() {
        let mut g = two(7, "0,0,0", "0,0,0");
        run(&mut g, 2.0 * 3600.0, 0.25, |_| {});
        let a = g.get(1).unwrap();
        let text = a.memory();
        assert!(text.contains("bindung_2="), "{text}");
        let d = desk();
        let mut again = Cat::new(Settings { seed: 7, ..Settings::default() }, &d, Some(&text), NOW);
        again.id = 1;
        let (x, y) = (a.bonds().get(2), again.bonds().get(2));
        assert!((x.familiarity - y.familiarity).abs() < 1e-2 && (x.affinity - y.affinity).abs() < 1e-2, "{x:?} {y:?}");
        // The feelings about people are still there too.
        assert!((a.mood.affection - again.mood.affection).abs() < 0.1);
    }
}
