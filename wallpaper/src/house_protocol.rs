//! Portable fixed-width packets for coordination between house processes.

use windmill_cat::coat::COATS;
use windmill_cat::house::{HouseMemory, HOUSES, MEMORY_WORDS, PACK_CATS};

pub const MAX_ROOMS: usize = 16;
const PLATFORMS: usize = 2;
const MAP_WORDS: usize = (HOUSES + PLATFORMS) * 4 + 2 + PLATFORMS * 2 + PACK_CATS * 3;
const ROOM_WORDS: usize = 6 + MAP_WORDS;
const RESIDENT_WORDS: usize = 8 + MEMORY_WORDS;
pub const REQUEST_WORDS: usize = 8 + MEMORY_WORDS;
pub const REPORT_WORDS: usize = 4 + MAX_ROOMS * ROOM_WORDS + RESIDENT_WORDS;
pub const TIMEOUT_MS: u32 = 1800;

const REQUEST_MAGIC: u32 = 0x4852_5103;
const REPORT_MAGIC: u32 = 0x4852_5002;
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
    /// The cat's size setting (`groesse`) in hundredths, 100 = normal. 0 means "not said": the
    /// room then draws at the size of a normal cat. The room takes its pixel size from it, so the
    /// houses, doors and levels are always as big as the cat who lives there.
    pub size: u32,
    pub memory: HouseMemory,
}

/// The size packets may carry, in hundredths (0 = not said).
pub const SIZES: std::ops::RangeInclusive<u32> = 25..=400;

impl Request {
    /// The size setting as a factor; a normal cat if the request does not say.
    pub fn size_factor(&self) -> f32 {
        if self.size == 0 { 1.0 } else { self.size as f32 / 100.0 }
    }

    /// The packet value for a size factor.
    pub fn size_words(size: f32) -> u32 {
        ((size * 100.0).round() as u32).clamp(*SIZES.start(), *SIZES.end())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub id: u32,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub map: Option<RoomMap>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomMap {
    pub doors: [[i32; 4]; HOUSES],
    pub platforms: [[i32; 4]; PLATFORMS],
    pub post: [i32; 2],
    pub naps: [[i32; 2]; PLATFORMS],
    pub cats: [Option<[i32; 2]>; PACK_CATS],
}

impl RoomMap {
    fn encode(&self, words: &mut [u32]) {
        let (boxes, rest) = words.split_at_mut((HOUSES + PLATFORMS) * 4);
        for (slot, bounds) in boxes.chunks_exact_mut(4).zip(self.doors.iter().chain(&self.platforms)) {
            slot.copy_from_slice(&bounds.map(|n| n as u32));
        }
        let (points, cats) = rest.split_at_mut((1 + PLATFORMS) * 2);
        for (slot, point) in points.chunks_exact_mut(2).zip(std::iter::once(&self.post).chain(&self.naps)) {
            slot.copy_from_slice(&point.map(|n| n as u32));
        }
        for (slot, cat) in cats.chunks_exact_mut(3).zip(self.cats) {
            if let Some([x, y]) = cat {
                slot.copy_from_slice(&[1, x as u32, y as u32]);
            }
        }
    }

    fn decode(words: &[u32]) -> Option<Self> {
        if !words.iter().all(|n| COORDS.contains(&(*n as i32))) {
            return None;
        }
        let (boxes, rest) = words.split_at((HOUSES + PLATFORMS) * 4);
        let mut map = Self::default();
        for (slot, bounds) in boxes.chunks_exact(4).zip(map.doors.iter_mut().chain(&mut map.platforms)) {
            *bounds = [slot[0] as i32, slot[1] as i32, slot[2] as i32, slot[3] as i32];
            if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
                return None;
            }
        }
        let (points, cats) = rest.split_at((1 + PLATFORMS) * 2);
        for (slot, point) in points.chunks_exact(2).zip(std::iter::once(&mut map.post).chain(&mut map.naps)) {
            *point = [slot[0] as i32, slot[1] as i32];
        }
        for (slot, cat) in cats.chunks_exact(3).zip(&mut map.cats) {
            *cat = match slot {
                [0, 0, 0] => None,
                [1, x, y] => Some([*x as i32, *y as i32]),
                _ => return None,
            };
        }
        Some(map)
    }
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
    pub memory: HouseMemory,
    pub welcomed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub tick: u32,
    pub rooms: Vec<Room>,
    pub resident: Option<Resident>,
}

impl Request {
    pub fn encode(&self) -> [u32; REQUEST_WORDS] {
        let mut words = [0; REQUEST_WORDS];
        words[..8].copy_from_slice(&[REQUEST_MAGIC, self.tick, self.ticket, self.room, self.intent as u32, self.coat as u32, self.mood as u32, self.size]);
        words[8..].copy_from_slice(&self.memory.values().map(u32::from));
        words
    }

    pub fn decode(words: [u32; REQUEST_WORDS]) -> Option<Self> {
        let [magic, tick, ticket, room, intent, coat, mood, size, rest @ ..] = words;
        if magic != REQUEST_MAGIC || (size != 0 && !SIZES.contains(&size)) || coat as usize >= COATS.len() {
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
        Some(Self { tick, ticket, room, intent, coat: coat as usize, mood, size, memory: decode_memory(&rest)? })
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
        let (rooms, resident) = words[4..].split_at_mut(MAX_ROOMS * ROOM_WORDS);
        for (slot, room) in rooms.chunks_exact_mut(ROOM_WORDS).zip(&self.rooms) {
            slot[..6].copy_from_slice(&[room.id, room.left as u32, room.top as u32, room.right as u32, room.bottom as u32, u32::from(room.map.is_some())]);
            if let Some(map) = room.map {
                map.encode(&mut slot[6..]);
            }
        }
        if let Some(p) = self.resident {
            resident[..8].copy_from_slice(&[p.ticket, p.x as u32, p.y as u32, p.zoom, u32::from(p.inside), u32::from(p.asleep), p.clicks, u32::from(p.welcomed)]);
            resident[8..].copy_from_slice(&p.memory.values().map(u32::from));
        }
        words
    }

    pub fn decode(words: [u32; REPORT_WORDS]) -> Option<Self> {
        let count = words[2] as usize;
        if words[0] != REPORT_MAGIC || count > MAX_ROOMS || words[3] > 1 {
            return None;
        }
        let mut rooms = Vec::with_capacity(count);
        let (slots, tail) = words[4..].split_at(MAX_ROOMS * ROOM_WORDS);
        for slot in slots.chunks_exact(ROOM_WORDS).take(count) {
            let map = match slot[5] {
                0 if slot[6..].iter().all(|&n| n == 0) => None,
                1 => Some(RoomMap::decode(&slot[6..])?),
                _ => return None,
            };
            let room = Room { id: slot[0], left: slot[1] as i32, top: slot[2] as i32, right: slot[3] as i32, bottom: slot[4] as i32, map };
            let valid_coords = [room.left, room.top, room.right, room.bottom].iter().all(|v| COORDS.contains(v));
            if room.id == 0 || !valid_coords || room.left >= room.right || room.top >= room.bottom || rooms.iter().any(|r: &Room| r.id == room.id) {
                return None;
            }
            rooms.push(room);
        }
        if slots[count * ROOM_WORDS..].iter().any(|&v| v != 0) {
            return None;
        }
        let resident = if words[3] == 1 {
            let (x, y) = (tail[1] as i32, tail[2] as i32);
            if tail[0] == 0 || !COORDS.contains(&x) || !COORDS.contains(&y) || !(2..=128).contains(&tail[3]) || tail[4] > 1 || tail[5] > 1 || tail[7] > 1 {
                return None;
            }
            Some(Resident {
                ticket: tail[0], x, y, zoom: tail[3], inside: tail[4] != 0, asleep: tail[5] != 0, clicks: tail[6],
                welcomed: tail[7] != 0, memory: decode_memory(&tail[8..])?,
            })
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

fn decode_memory(words: &[u32]) -> Option<HouseMemory> {
    let mut values = [0; MEMORY_WORDS];
    for (value, &word) in values.iter_mut().zip(words) {
        *value = u16::try_from(word).ok()?;
    }
    Some(HouseMemory::from_values(values))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_roundtrip_and_validation() {
        let r = Request { tick: u32::MAX - 4, ticket: 83, room: 20, intent: Intent::Enter, coat: COATS.len() - 1, mood: Mood::Playful, ..Request::default() };
        let words = r.encode();
        assert_eq!(Request::decode(words), Some(r));
        for (index, corrupt) in [(0, 0), (3, 0), (4, 0), (5, COATS.len() as u32), (6, 3), (7, 1)] {
            let mut bad = words;
            bad[index] = corrupt;
            assert_eq!(Request::decode(bad), None);
        }
        for (size, factor) in [(0, 1.0), (75, 0.75), (180, 1.8)] {
            let sized = Request { size, ..r };
            assert_eq!(Request::decode(sized.encode()), Some(sized));
            assert_eq!(sized.size_factor(), factor);
        }
        assert_eq!(Request::size_words(1.35), 135);
        assert_eq!((Request::size_words(0.0), Request::size_words(99.0)), (25, 400));
        let mut bad = r.encode();
        bad[7] = 401;
        assert_eq!(Request::decode(bad), None);
    }

    #[test]
    fn report_roundtrip_and_malformed_rejection() {
        let r = Report {
            tick: 27,
            rooms: vec![Room {
                id: 5, left: -10, top: 2, right: 50, bottom: 70,
                map: Some(RoomMap {
                    doors: [[5, 6, 8, 10]; HOUSES], platforms: [[12, 9, 25, 10]; PLATFORMS], post: [20, 40],
                    naps: [[15, 9]; PLATFORMS], cats: [Some([-3, 10]); PACK_CATS],
                }),
            }],
            resident: Some(Resident { ticket: 8, x: -3, y: 12, zoom: 4, inside: true, asleep: false, clicks: 9, ..Resident::default() }),
        };
        let words = r.encode();
        assert_eq!(Report::decode(words), Some(r));
        let tail = 4 + MAX_ROOMS * ROOM_WORDS;
        for (index, corrupt) in [(2, (MAX_ROOMS + 1) as u32), (4, 0), (9, 5), (tail + 3, 0), (tail + 4, 3), (tail + 8, 65_536)] {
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
