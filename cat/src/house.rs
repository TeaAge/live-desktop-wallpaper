//! The visits and friendships a cat remembers from the cat house.

pub const HOUSES: usize = 3;
pub const PACK_CATS: usize = 6;
pub const MEMORY_WORDS: usize = HOUSES + PACK_CATS;
const MEMORY_KEY: &str = "cat_house_history=";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HouseMemory {
    pub visits: [u16; HOUSES],
    pub greetings: [u16; PACK_CATS],
}

impl HouseMemory {
    pub fn from_values(values: [u16; MEMORY_WORDS]) -> Self {
        Self {
            visits: std::array::from_fn(|i| values[i]),
            greetings: std::array::from_fn(|i| values[i + HOUSES]),
        }
    }

    pub fn values(&self) -> [u16; MEMORY_WORDS] {
        std::array::from_fn(|i| if i < HOUSES { self.visits[i] } else { self.greetings[i - HOUSES] })
    }

    pub fn load(text: &str) -> Self {
        let Some(record) = text.lines().find_map(|line| line.strip_prefix(MEMORY_KEY)) else {
            return Self::default();
        };
        let mut values = [0; MEMORY_WORDS];
        let mut tokens = record.split_ascii_whitespace();
        for item in &mut values {
            let Some(number) = tokens.next().and_then(|token| token.parse::<u16>().ok()) else {
                return Self::default();
            };
            *item = number;
        }
        Self::from_values(values)
    }

    pub fn save(&self) -> String {
        let fields = self.values().map(|n| n.to_string());
        format!("{}{}\n", MEMORY_KEY, fields.join(" "))
    }

    /// Keep a newer cumulative snapshot even if a process retries or a message arrives late.
    pub fn learn_from(&mut self, snapshot: Self) {
        let old = self.values();
        let new = snapshot.values();
        *self = Self::from_values(std::array::from_fn(|i| old[i].max(new[i])));
    }

    pub fn visited(&mut self, house: usize) {
        if let Some(n) = self.visits.get_mut(house) {
            *n = n.saturating_add(1);
        }
    }

    pub fn greeted(&mut self, other: usize) {
        if let Some(n) = self.greetings.get_mut(other) {
            *n = n.saturating_add(1);
        }
    }

    pub fn favourite_house(&self, available: &[usize]) -> Option<usize> {
        self.favourite(&self.visits, available)
    }

    pub fn favourite_cat(&self, available: &[usize]) -> Option<usize> {
        self.favourite(&self.greetings, available)
    }

    fn favourite(&self, counts: &[u16], available: &[usize]) -> Option<usize> {
        available.iter().copied().filter(|&i| counts.get(i).is_some_and(|&n| n > 0)).max_by_key(|&i| counts[i])
    }
}

/// Whether the desktop cat may slip into an open cat house now. She goes when she is at a loose
/// end (resting, strolling, watching, sulking, a groom or a stretch), never out of a nap, a meal,
/// a game or someone's hands, and never in the middle of greeting or hunting something.
pub fn ready_to_move_in(activity: crate::brain::Kind, asleep: bool) -> bool {
    use crate::brain::Kind::*;
    !asleep && matches!(activity, Rest | Explore | Watch | Travel | Sulk | Groom | Stretch | Shake | Bask)
}

/// Milliseconds until she tries the house again after coming back to the desktop. When the user
/// called her out (or played with her, or hid and showed her) she stays a good while, 4 to 10
/// minutes; when the house simply went away (another wallpaper, a lost link) she looks again soon.
/// `roll` is a random number in 0..1, so the stay varies and is not a fixed loop.
pub fn move_in_delay_ms(called_out: bool, roll: f32) -> u32 {
    if called_out {
        let minutes = 4.0 + 6.0 * roll.clamp(0.0, 1.0);
        (minutes * 60_000.0) as u32
    } else {
        30_000
    }
}

/// Advance the foot point through a doorway without stepping past its end.
pub fn walk_to_edge(x: f32, edge: f32, speed: f32, dt: f32) -> (f32, bool) {
    let d = edge - x;
    let step = (speed * dt).max(0.0);
    if d.abs() <= step {
        (edge, true)
    } else {
        (x + d.signum() * step, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favourites_follow_successful_visits_and_meetings() {
        let mut learned = HouseMemory::default();
        assert_eq!(learned.favourite_house(&[0, 1, 2]), None);
        learned.visited(1);
        learned.visited(2);
        learned.visited(1);
        learned.greeted(4);
        assert_eq!(learned.favourite_house(&[0, 1, 2]), Some(1));
        assert_eq!(learned.favourite_house(&[0, 2]), Some(2));
        assert_eq!(learned.favourite_cat(&[0, 4, 5]), Some(4));
        assert_eq!(HouseMemory::load(&format!("affection=40\n{}", learned.save())), learned);
    }

    #[test]
    fn she_moves_in_only_at_a_loose_end_and_stays_out_after_a_call() {
        use crate::brain::Kind;
        assert!(ready_to_move_in(Kind::Rest, false));
        assert!(ready_to_move_in(Kind::Sulk, false));
        assert!(!ready_to_move_in(Kind::Rest, true), "a sleeping cat is not carried off");
        for busy in [Kind::Nap, Kind::Eat, Kind::Play, Kind::Held, Kind::Petted, Kind::Greet, Kind::Hunt, Kind::Zoomies, Kind::InBox] {
            assert!(!ready_to_move_in(busy, false), "{busy:?}");
        }
        assert_eq!(move_in_delay_ms(false, 0.7), 30_000);
        let short = move_in_delay_ms(true, 0.0);
        let long = move_in_delay_ms(true, 1.0);
        assert_eq!((short, long), (240_000, 600_000));
        assert!(move_in_delay_ms(true, 0.5) > short && move_in_delay_ms(true, 0.5) < long);
        assert_eq!(move_in_delay_ms(true, 7.0), long, "an odd roll is clamped");
    }

    #[test]
    fn doorway_motion_clamps_the_last_step_in_either_direction() {
        assert_eq!(walk_to_edge(10.0, 20.0, 14.0, 0.25), (13.5, false));
        assert_eq!(walk_to_edge(19.0, 20.0, 14.0, 0.25), (20.0, true));
        assert_eq!(walk_to_edge(11.0, 10.0, 42.0, 0.25), (10.0, true));
        assert_eq!(walk_to_edge(11.0, 10.0, 42.0, 0.0), (11.0, false));
    }

    #[test]
    fn old_or_malformed_memory_and_repeated_packets_are_safe() {
        assert_eq!(HouseMemory::load("affection=40"), HouseMemory::default());
        assert_eq!(HouseMemory::load("cat_house_history=1 2 ???"), HouseMemory::default());
        let mut memory = HouseMemory::default();
        memory.visited(0);
        let mut later = memory;
        later.visited(1);
        memory.learn_from(later);
        memory.learn_from(later);
        memory.learn_from(HouseMemory::default());
        assert_eq!(memory.visits, [1, 1, 0]);
    }
}
