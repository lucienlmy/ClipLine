//! One rope: its window's geometry, what hangs on it right now, and whether
//! it is pinned. Everything that belongs to a single line window is in here,
//! so with "separate notes on each screen" every further monitor simply gets
//! another `Rope` (v1.23.0). What is shared by all ropes (the hover settings,
//! which rope serves which monitor) stays in `main.rs`.
//!
//! Pinned line, the states (all of them have `dropped == true`):
//!
//! * **at rest** — its own deck, on its own monitor, an ordinary window among
//!   the others (not topmost). Clicks between the cards go through.
//! * **raised** — the same, lifted above everything after the top edge was
//!   touched or a hotkey pressed; it goes back when the pointer leaves or
//!   another program is clicked.
//! * **visiting** — the one window is showing the *other* deck, or is on
//!   another monitor. It behaves like an unpinned line, only that instead of
//!   rolling up it goes back to its place.
//!
//! `stowed` = the user put the pinned line away (Esc, hotkey): it stays up
//! until it is summoned again; the pin itself is kept.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

use crate::zorder::{Z_BOTTOM, Z_TOP};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Deck {
    Clipboard,
    Notes,
}

pub struct LineState {
    pub dropped: bool,
    pub sticky: bool,
    pub deck: Deck,
    pub top: i32,
    pub left: i32,
    pub width: i32,
    pub clip_h: i32,
    pub notes_h: i32,
    pub mon: String, // device name of the monitor the line is laid out on
    pub mon_id: String, // …and its lasting id (`display::Mon::id`)

    // ---- pinning (see the module comment) ----
    pub pin: Option<Deck>,
    pub pin_mon: String,
    pub stowed: bool,
    pub raised: bool,
    /// Showing on a monitor other than the pinned one.
    pub away: bool,
    /// The line has had the keyboard focus since it was raised.
    pub focused: bool,
    /// Where it goes back to: `Z_TOP`, `Z_BOTTOM` or the window it lay under.
    pub z: isize,
    /// Cards, bar, bag… as `[x, y, w, h]`, physical pixels from the window's
    /// corner. `None` until the page has reported them.
    pub hits: Option<Vec<[i32; 4]>>,
    /// Clicks go through the window right now.
    pub pass: bool,
}

impl Default for LineState {
    fn default() -> Self {
        LineState {
            dropped: false,
            sticky: false,
            deck: Deck::Clipboard,
            top: 0,
            left: 0,
            width: 1920,
            clip_h: 262,
            notes_h: 392,
            mon: String::new(),
            mon_id: String::new(),
            pin: None,
            pin_mon: String::new(),
            stowed: false,
            raised: false,
            away: false,
            focused: false,
            z: Z_BOTTOM,
            hits: None,
            pass: false,
        }
    }
}

impl LineState {
    /// The pinned deck, unless the user has put it away for now.
    pub fn pinned(&self) -> Option<Deck> {
        if self.stowed {
            None
        } else {
            self.pin
        }
    }
    /// The pinned deck is down on its own monitor.
    pub fn home(&self) -> bool {
        self.dropped && !self.away && self.pinned() == Some(self.deck)
    }
    /// …and lies among the other windows.
    pub fn rest(&self) -> bool {
        self.home() && !self.raised
    }
    /// Height of the strip the deck takes up.
    pub fn height(&self) -> i32 {
        if self.deck == Deck::Notes {
            self.notes_h
        } else {
            self.clip_h
        }
    }
    /// The pointer (screen coordinates) is over a card, the bar, the bag…
    pub fn on_hit(&self, x: i32, y: i32) -> bool {
        let (x, y) = (x - self.left, y - self.top);
        self.hits
            .as_ref()
            .map_or(true, |v| v.iter().any(|r| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]))
    }

    /// A drop is about to happen: note where the line lies now if it was at
    /// rest, wake the pin if its own deck is asked for. `z_now` is only
    /// called when the place has to be read.
    pub fn before_drop(&mut self, deck: Deck, mon_is_home: bool, z_now: impl FnOnce() -> isize) {
        if self.pin == Some(deck) {
            self.stowed = false;
        }
        if self.rest() {
            self.z = z_now();
        }
        self.dropped = true;
        self.deck = deck;
        self.away = self.pinned().is_some() && !mon_is_home;
        self.raised = self.pinned().is_some();
        self.focused = false;
    }

    /// Back to the pinned place. `None` = nothing to do; otherwise whether
    /// the deck or the monitor changes with it.
    pub fn settle(&mut self) -> Option<bool> {
        let deck = self.pinned()?;
        if !self.dropped || self.rest() {
            return None;
        }
        let moved = self.away || self.deck != deck;
        self.deck = deck;
        self.away = false;
        self.raised = false;
        self.focused = false;
        self.sticky = false;
        Some(moved)
    }

    /// Pin what is showing, where it is showing: from now on an ordinary
    /// window, on top of the others until one of them is clicked.
    pub fn pin_here(&mut self, deck: Deck) {
        self.deck = deck;
        self.pin = Some(deck);
        self.pin_mon = self.mon_id.clone();
        self.stowed = false;
        self.away = false;
        self.raised = false;
        self.focused = false;
        self.sticky = false;
        self.z = Z_TOP;
        self.hits = None;
    }

    pub fn unpin(&mut self) {
        self.pin = None;
        self.stowed = false;
        self.away = false;
        self.raised = false;
        self.focused = false;
        self.sticky = false;
        self.pass = false;
        self.z = Z_BOTTOM;
    }
}

pub struct Rope {
    /// Label of its window.
    pub label: &'static str,
    /// Extra ropes only: id of the monitor whose notes hang on it, "" = not
    /// in use. The main rope serves the primary monitor (and the clipboard).
    pub home: Mutex<String>,
    /// Its page has loaded and listens.
    pub ready: AtomicBool,
    /// Its window handle (0 until the window exists).
    pub hwnd: AtomicIsize,
    pub st: Mutex<LineState>,
    /// While a menu / editor / preview / settings overlay is open, the line
    /// must not auto-roll-up even if the pointer leaves the panel to reach it.
    pub modal: AtomicBool,
    /// The window is stretched to the bottom of the work area while an
    /// editor / reading view / menu is open (`set_tall`).
    pub tall: AtomicBool,
    /// True while the line was dropped to catch a file drag (until rollup).
    pub catching: AtomicBool,
    /// Bumped on every drop and roll-up, so a delayed hide only acts if
    /// nothing happened to the line since.
    pub seq: AtomicU64,
    /// Its WebView is on the low memory target (mem.rs).
    pub low: AtomicBool,
    /// Up, waiting to be put on it.
    pub resting: AtomicBool,
}

impl Rope {
    pub fn new(label: &'static str) -> Self {
        Rope {
            label,
            home: Mutex::new(String::new()),
            ready: AtomicBool::new(false),
            hwnd: AtomicIsize::new(0),
            st: Mutex::new(LineState::default()),
            modal: AtomicBool::new(false),
            tall: AtomicBool::new(false),
            catching: AtomicBool::new(false),
            seq: AtomicU64::new(0),
            low: AtomicBool::new(false),
            resting: AtomicBool::new(false),
        }
    }
    pub fn hwnd(&self) -> isize {
        self.hwnd.load(Relaxed)
    }
    pub fn home_id(&self) -> String {
        self.home.lock().unwrap().clone()
    }
    /// Forget everything (its window is gone, or it gets another monitor).
    pub fn reset(&self) {
        self.home.lock().unwrap().clear();
        *self.st.lock().unwrap() = LineState::default();
        self.ready.store(false, Relaxed);
        self.hwnd.store(0, Relaxed);
        self.modal.store(false, Relaxed);
        self.tall.store(false, Relaxed);
        self.catching.store(false, Relaxed);
        self.low.store(false, Relaxed);
        self.seq.fetch_add(1, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pinned(deck: Deck) -> LineState {
        let mut s = LineState { dropped: true, mon: "A".into(), mon_id: "id-a".into(), ..Default::default() };
        s.pin_here(deck);
        s
    }

    #[test]
    fn unpinned_line_is_as_before() {
        let mut s = LineState::default();
        s.before_drop(Deck::Notes, true, || panic!("no place to read"));
        assert!(s.dropped && !s.raised && !s.home() && !s.rest());
        assert_eq!(s.settle(), None);
    }

    #[test]
    fn raise_and_go_back() {
        let mut s = pinned(Deck::Notes);
        assert!(s.rest() && s.pin_mon == "id-a");
        s.before_drop(Deck::Notes, true, || 77);
        assert!(s.home() && s.raised && !s.rest());
        assert_eq!(s.z, 77);
        // summoned again while raised: the place is not overwritten
        s.before_drop(Deck::Notes, true, || panic!("already raised"));
        assert_eq!(s.z, 77);
        assert_eq!(s.settle(), Some(false));
        assert!(s.rest());
        assert_eq!(s.settle(), None);
    }

    #[test]
    fn the_other_deck_only_visits() {
        let mut s = pinned(Deck::Notes);
        s.before_drop(Deck::Clipboard, true, || 5);
        assert!(!s.home() && s.raised);
        assert_eq!(s.settle(), Some(true));
        assert!(s.rest() && s.deck == Deck::Notes && s.z == 5);
    }

    #[test]
    fn another_monitor_is_a_visit_too() {
        let mut s = pinned(Deck::Notes);
        s.before_drop(Deck::Notes, false, || 5);
        assert!(s.away && !s.home());
        assert_eq!(s.settle(), Some(true));
        assert!(s.rest());
    }

    #[test]
    fn put_away_then_summoned() {
        let mut s = pinned(Deck::Notes);
        s.stowed = true;
        s.dropped = false;
        s.z = Z_BOTTOM;
        // the other deck is a plain line meanwhile
        s.before_drop(Deck::Clipboard, true, || panic!());
        assert!(!s.raised && s.settle().is_none());
        s.dropped = false;
        // its own deck wakes the pin; afterwards it lies at the back
        s.before_drop(Deck::Notes, true, || panic!());
        assert!(!s.stowed && s.raised && s.home());
        assert_eq!(s.settle(), Some(false));
        assert_eq!(s.z, Z_BOTTOM);
    }

    #[test]
    fn hits() {
        let mut s = pinned(Deck::Notes);
        s.left = -1920;
        s.top = 100;
        assert!(s.on_hit(-1900, 110)); // nothing reported yet: solid
        s.hits = Some(vec![[10, 20, 30, 40]]);
        assert!(s.on_hit(-1910, 120) && s.on_hit(-1881, 159));
        assert!(!s.on_hit(-1880, 120) && !s.on_hit(-1911, 120) && !s.on_hit(-1910, 160));
        s.hits = Some(vec![]);
        assert!(!s.on_hit(-1910, 120));
    }
}
