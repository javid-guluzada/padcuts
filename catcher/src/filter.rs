//! Decides for each key press whether the desktop gets it. Knows nothing about devices, so that it can be tested.

use std::collections::BTreeSet;

/// The numpad keys, with their names in keys.tsv and their codes in Linux. The codes belong to the keys themselves, so
/// the keyboard layout does not matter.
pub const NUMPAD: [(&str, u16); 16] = [
    ("divide", 98), ("multiply", 55), ("minus", 74),
    ("7", 71), ("8", 72), ("9", 73), ("plus", 78),
    ("4", 75), ("5", 76), ("6", 77),
    ("1", 79), ("2", 80), ("3", 81), ("enter", 96),
    ("0", 82), ("dot", 83),
];
/// Ctrl, Shift, Alt and Super, on the left and on the right.
pub const MODIFIERS: [u16; 8] = [29, 97, 42, 54, 56, 100, 125, 126];
pub const NUMLOCK: u16 = 69;

pub const EV_SYN: u16 = 0;
pub const EV_KEY: u16 = 1;
pub const EV_MSC: u16 = 4;
pub const EV_LED: u16 = 17;
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;
const MSC_SCAN: u16 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event { pub kind: u16, pub code: u16, pub value: i32 }

pub const END: Event = Event { kind: EV_SYN, code: SYN_REPORT, value: 0 };

pub fn key(code: u16, value: i32) -> Event { Event { kind: EV_KEY, code, value } }

/// What came out of an event.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Nothing,
    /// Give these events to the desktop.
    Pass(Vec<Event>),
    /// Events were lost. Call `resync` with the keys that are really down.
    Lost,
}

/// The state of one keyboard.
#[derive(Default)]
pub struct Filter {
    packet: Vec<Event>,      // events come in packets that end with SYN_REPORT
    down: BTreeSet<u16>,     // the keys that are down for the desktop
    taken: BTreeSet<u16>,    // the keys that are down, but not for the desktop
    pub pressed: Vec<u16>,   // the keys that were taken since this was last emptied
    lost: bool,
}

impl Filter {
    /// `take` says whether a key that goes down now is for us.
    pub fn event(&mut self, event: Event, take: impl FnOnce(u16) -> bool) -> Outcome {
        if self.lost { // what comes before the next SYN_REPORT is incomplete
            if event == END { self.lost = false; return Outcome::Lost; }
            return Outcome::Nothing;
        }
        match (event.kind, event.code) {
            (EV_SYN, SYN_DROPPED) => { self.packet.clear(); self.lost = true; }
            (EV_SYN, SYN_REPORT) => {
                if self.packet.is_empty() { return Outcome::Nothing; }
                self.packet.push(event);
                return Outcome::Pass(std::mem::take(&mut self.packet));
            }
            (EV_LED, _) => {} // the lamps go the other way
            (EV_KEY, code) if self.is_ours(code, event.value, take) => {
                // Its scan code, which comes just before it, is dropped with it.
                if self.packet.last().is_some_and(|e| e.kind == EV_MSC && e.code == MSC_SCAN) { self.packet.pop(); }
            }
            _ => self.packet.push(event),
        }
        Outcome::Nothing
    }

    fn is_ours(&mut self, code: u16, value: i32, take: impl FnOnce(u16) -> bool) -> bool {
        match value {
            0 if self.taken.remove(&code) => true,
            0 => { self.down.remove(&code); false }
            1 if !self.down.contains(&code) && take(code) => {
                if self.taken.insert(code) { self.pressed.push(code); }
                true
            }
            1 => { self.down.insert(code); false }
            _ => self.taken.contains(&code), // repeats while it is held
        }
    }

    pub fn is_down(&self, code: u16) -> bool { self.down.contains(&code) }

    /// After lost events: the keys that are up again must not stay down for the desktop.
    pub fn resync(&mut self, really_down: &BTreeSet<u16>) -> Vec<Event> {
        self.taken.retain(|code| really_down.contains(code));
        let up: Vec<u16> = self.down.difference(really_down).copied().collect();
        let new: Vec<u16> = really_down.iter().filter(|c| !self.down.contains(c) && !self.taken.contains(c)).copied().collect();
        let mut events: Vec<Event> = up.iter().map(|&c| key(c, 0)).chain(new.iter().map(|&c| key(c, 1))).collect();
        for code in up { self.down.remove(&code); }
        self.down.extend(new);
        if !events.is_empty() { events.push(END); }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEVEN: u16 = 71;
    const A: u16 = 30;
    fn scan(value: i32) -> Event { Event { kind: EV_MSC, code: MSC_SCAN, value } }

    /// Feeds events and gives what the desktop gets, and which keys were taken.
    fn feed(filter: &mut Filter, events: &[Event], take: &[u16]) -> (Vec<Event>, Vec<u16>) {
        let mut out = vec![];
        for &e in events { if let Outcome::Pass(p) = filter.event(e, |c| take.contains(&c)) { out.extend(p); } }
        (out, std::mem::take(&mut filter.pressed))
    }

    #[test]
    fn other_keys_pass_unchanged() {
        let events = [scan(4), key(A, 1), END, key(A, 2), END, scan(4), key(A, 0), END];
        assert_eq!(feed(&mut Filter::default(), &events, &[SEVEN]), (events.to_vec(), vec![]));
    }

    #[test]
    fn lamps_do_not_go_to_the_desktop() {
        let lamp = Event { kind: EV_LED, code: 0, value: 1 };
        assert_eq!(feed(&mut Filter::default(), &[lamp, END, key(A, 1), lamp, END], &[]).0, [key(A, 1), END]);
    }

    #[test]
    fn a_taken_key_leaves_no_trace_and_counts_once() {
        let events = [scan(71), key(SEVEN, 1), END, key(SEVEN, 2), END, key(SEVEN, 2), END, scan(71), key(SEVEN, 0), END];
        assert_eq!(feed(&mut Filter::default(), &events, &[SEVEN]), (vec![], vec![SEVEN]));
    }

    #[test]
    fn a_key_in_the_same_packet_still_passes() {
        let events = [scan(4), key(A, 1), scan(71), key(SEVEN, 1), END];
        assert_eq!(feed(&mut Filter::default(), &events, &[SEVEN]), (vec![scan(4), key(A, 1), END], vec![SEVEN]));
    }

    #[test]
    fn how_a_key_went_down_decides_how_it_goes_up() {
        // Pressed with NumLock on, released after it was turned off: the desktop must see the release.
        let mut filter = Filter::default();
        assert_eq!(feed(&mut filter, &[key(SEVEN, 1), END], &[]).0, [key(SEVEN, 1), END]);
        assert_eq!(feed(&mut filter, &[key(SEVEN, 2), END, key(SEVEN, 0), END], &[SEVEN]).0, [key(SEVEN, 2), END, key(SEVEN, 0), END]);
        // And the other way round: a release alone would confuse the desktop.
        assert_eq!(feed(&mut filter, &[key(SEVEN, 1), END], &[SEVEN]), (vec![], vec![SEVEN]));
        assert_eq!(feed(&mut filter, &[key(SEVEN, 0), END], &[]), (vec![], vec![]));
    }

    #[test]
    fn lost_events_leave_no_key_stuck() {
        let mut filter = Filter::default();
        feed(&mut filter, &[key(A, 1), END], &[]);
        assert_eq!(filter.event(Event { kind: EV_SYN, code: SYN_DROPPED, value: 0 }, |_| false), Outcome::Nothing);
        assert_eq!(filter.event(key(48, 1), |_| false), Outcome::Nothing);
        assert_eq!(filter.event(END, |_| false), Outcome::Lost);
        assert_eq!(filter.resync(&BTreeSet::from([31])), [key(A, 0), key(31, 1), END]);
        assert_eq!(filter.resync(&BTreeSet::from([31])), []);
    }
}
