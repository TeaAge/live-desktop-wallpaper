//! Portable fixed-width packets for coordination between house processes.

use windmill_cat::coat::COATS;

pub const MAX_ROOMS: usize = 16;
pub const REQUEST_WORDS: usize = 8;
pub const REPORT_WORDS: usize = 4 + MAX_ROOMS * 5 + 7;
pub const TIMEOUT_MS: u32 = 1800;

const REQUEST_MAGIC: u32 = 0x4852_5101;
const REPORT_MAGIC: u32 = 0x4852_5001;
const COORDS: std::ops::RangeInclusive<i32> = -1_000_000..=1_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Intent {
    #[default]
    Offer = 0,
    Enter = 1,
    Leave = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Mood {
    #[default]
    Normal = 0,
    Sleepy = 1,
    Playful = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub tick: u32,
    pub ticket: u32,
    pub room: u32,
    pub intent: Intent,
    pub coat: usize,
    pub mood: Mood,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub id: u32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resident {
    pub ticket: u32,
    pub x: i32,
    pub y: i32,
    pub zoom: u32,
    pub inside: bool,
    pub asleep: bool,
    pub clicks: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub tick: u32,
    pub rooms: Vec<Room>,
    pub resident: Option<Resident>,
}

impl Request {
    pub fn encode(&self) -> [u32; REQUEST_WORDS] {
        [REQUEST_MAGIC, self.tick, self.ticket, self.room, self.intent as u32, self.coat as u32, self.mood as u32, 0]
    }

    pub fn decode(words: [u32; REQUEST_WORDS]) -> Option<Self> {
        let [magic, tick, ticket, room, intent, coat, mood, reserved] = words;
        if magic != REQUEST_MAGIC || reserved != 0 || coat as usize >= COATS.len() {
            return None;
        }
        let intent = match (intent, ticket, room) {
            (0, 0, 0) => Intent::Offer,
            (1, 1.., 1..) => Intent::Enter,
            (2, 1.., 1..) => Intent::Leave,
            _ => return None,
        };
        let mood = match mood {
            0 => Mood::Normal,
            1 => Mood::Sleepy,
            2 => Mood::Playful,
            _ => return None,
        };
        Some(Self { tick, ticket, room, intent, coat: coat as usize, mood })
    }

    pub fn fresh(&self, now: u32) -> bool {
        now.wrapping_sub(self.tick) < TIMEOUT_MS
    }
}

impl Report {
    pub fn encode(&self) -> [u32; REPORT_WORDS] {
        let mut words = [0; REPORT_WORDS];
        let count = self.rooms.len().min(MAX_ROOMS);
        words[..4].copy_from_slice(&[REPORT_MAGIC, self.tick, count as u32, u32::from(self.resident.is_some())]);
        let (rooms, resident) = words[4..].split_at_mut(MAX_ROOMS * 5);
        for (slot, room) in rooms.chunks_exact_mut(5).zip(&self.rooms) {
            slot.copy_from_slice(&[room.id, room.left as u32, room.top as u32, room.right as u32, room.bottom as u32]);
        }
        if let Some(p) = self.resident {
            resident.copy_from_slice(&[p.ticket, p.x as u32, p.y as u32, p.zoom, u32::from(p.inside), u32::from(p.asleep), p.clicks]);
        }
        words
    }

    pub fn decode(words: [u32; REPORT_WORDS]) -> Option<Self> {
        let count = words[2] as usize;
        if words[0] != REPORT_MAGIC || count > MAX_ROOMS || words[3] > 1 {
            return None;
        }
        let mut rooms = Vec::with_capacity(count);
        let (slots, tail) = words[4..].split_at(MAX_ROOMS * 5);
        for slot in slots.chunks_exact(5).take(count) {
            let room = Room { id: slot[0], left: slot[1] as i32, top: slot[2] as i32, right: slot[3] as i32, bottom: slot[4] as i32 };
            let valid_coords = [room.left, room.top, room.right, room.bottom].iter().all(|v| COORDS.contains(v));
            if room.id == 0 || !valid_coords || room.left >= room.right || room.top >= room.bottom || rooms.iter().any(|r: &Room| r.id == room.id) {
                return None;
            }
            rooms.push(room);
        }
        if slots[count * 5..].iter().any(|&v| v != 0) {
            return None;
        }
        let resident = if words[3] == 1 {
            let (x, y) = (tail[1] as i32, tail[2] as i32);
            if tail[0] == 0 || !COORDS.contains(&x) || !COORDS.contains(&y) || !(2..=128).contains(&tail[3]) || tail[4] > 1 || tail[5] > 1 {
                return None;
            }
            Some(Resident { ticket: tail[0], x, y, zoom: tail[3], inside: tail[4] != 0, asleep: tail[5] != 0, clicks: tail[6] })
        } else {
            if tail.iter().any(|&v| v != 0) {
                return None;
            }
            None
        };
        Some(Self { tick: words[1], rooms, resident })
    }

    pub fn fresh(&self, now: u32) -> bool {
        now.wrapping_sub(self.tick) < TIMEOUT_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_roundtrip_and_validation() {
        let r = Request { tick: u32::MAX - 4, ticket: 83, room: 20, intent: Intent::Enter, coat: COATS.len() - 1, mood: Mood::Playful };
        let words = r.encode();
        assert_eq!(Request::decode(words), Some(r));
        for (index, corrupt) in [(0, 0), (3, 0), (4, 0), (5, COATS.len() as u32), (6, 3), (7, 1)] {
            let mut bad = words;
            bad[index] = corrupt;
            assert_eq!(Request::decode(bad), None);
        }
    }

    #[test]
    fn report_roundtrip_and_malformed_rejection() {
        let r = Report {
            tick: 27,
            rooms: vec![Room { id: 5, left: -10, top: 2, right: 50, bottom: 70 }],
            resident: Some(Resident { ticket: 8, x: -3, y: 12, zoom: 4, inside: true, asleep: false, clicks: 9 }),
        };
        let words = r.encode();
        assert_eq!(Report::decode(words), Some(r));
        for (index, corrupt) in [(2, (MAX_ROOMS + 1) as u32), (4, 0), (9, 5), (REPORT_WORDS - 4, 0), (REPORT_WORDS - 3, 3)] {
            let mut bad = words;
            bad[index] = corrupt;
            assert_eq!(Report::decode(bad), None);
        }
        assert_eq!(Report::decode([0; REPORT_WORDS]), None);
    }

    #[test]
    fn heartbeat_uses_wrapping_time() {
        let request = Request { tick: u32::MAX - 3, ..Request::default() };
        assert!(request.fresh(2));
        assert!(!request.fresh(request.tick.wrapping_add(TIMEOUT_MS)));
        let report = Report { tick: 100, ..Report::default() };
        assert!(report.fresh(100 + TIMEOUT_MS - 1));
        assert!(!report.fresh(100 + TIMEOUT_MS));
    }
}
