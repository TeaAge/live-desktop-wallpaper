//! Ownership of the cat's drawing during a handoff, independent of the window system.

use crate::house_protocol::{Intent, Report, Resident, TIMEOUT_MS};

pub struct Handoff {
    pub room: u32,
    pub ticket: u32,
    pub last_position: Option<Resident>,
    started: u32,
    last_host: u32,
    leaving: bool,
}

impl Handoff {
    pub fn new(room: u32, ticket: u32, now: u32, last_host: u32) -> Self {
        Self { room, ticket, last_position: None, started: now, last_host, leaving: false }
    }

    pub fn leave(&mut self) {
        self.leaving = true;
    }

    pub fn intent(&self) -> Intent {
        if self.leaving { Intent::Leave } else { Intent::Enter }
    }

    /// Keep the desktop window hidden until the room confirms removal or its lease runs out.
    /// A room can legitimately report no resident while waiting for the first frame to present.
    pub fn observe(&mut self, now: u32, report: Option<&Report>) -> bool {
        if let Some(report) = report.filter(|r| r.fresh(now)) {
            self.last_host = report.tick;
            if let Some(position) = report.resident.filter(|r| r.ticket == self.ticket) {
                self.last_position = Some(position);
                return true;
            }
            if self.last_position.is_some() || !report.rooms.iter().any(|r| r.id == self.room) {
                return false;
            }
            return now.wrapping_sub(self.started) < TIMEOUT_MS;
        }
        now.wrapping_sub(self.last_host) < TIMEOUT_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::house_protocol::Room;

    fn report(tick: u32, inside: bool) -> Report {
        Report { tick, rooms: vec![Room { id: 2, left: 0, top: 0, right: 800, bottom: 600, map: None }], resident: Some(Resident { ticket: 42, inside, ..Resident::default() }) }
    }

    #[test]
    fn call_keeps_the_desktop_hidden_until_the_room_is_clear() {
        let mut cat = Handoff::new(2, 42, 0, 0);
        assert!(cat.observe(1, Some(&report(1, true))));
        cat.leave();
        assert_eq!(cat.intent(), Intent::Leave);
        assert!(cat.observe(2, Some(&report(2, true))));
        assert!(cat.observe(3, Some(&report(3, false))));
        assert!(!cat.observe(4, Some(&Report { resident: None, ..report(4, false) })));
        assert!(!cat.last_position.unwrap().inside);
    }

    #[test]
    fn scene_change_and_timeout_release_the_desktop() {
        let mut cat = Handoff::new(2, 42, 0, 0);
        assert!(cat.observe(1, Some(&report(1, false))));
        assert!(!cat.observe(2, Some(&Report { tick: 2, ..Report::default() })));

        let mut cat = Handoff::new(2, 42, 0, 0);
        assert!(cat.observe(1, Some(&report(1, false))));
        assert!(cat.observe(TIMEOUT_MS, None));
        assert!(!cat.observe(1 + TIMEOUT_MS, None));
    }

    #[test]
    fn stale_offer_cannot_keep_an_unacknowledged_handoff() {
        let mut cat = Handoff::new(2, 42, 100, 99);
        let offer = |tick| Report { tick, resident: None, ..report(tick, false) };
        assert!(cat.observe(110, Some(&offer(110))));
        assert!(!cat.observe(100 + TIMEOUT_MS, Some(&offer(100 + TIMEOUT_MS))));
    }
}
