//! Runs the catcher with real devices: the keyboards are made up, and this test takes the place of the desktop.
//! The catcher takes every keyboard of the PC, so this only runs where it is allowed to, such as in a virtual machine:
//!     NUMPAD_TEST_DEVICES=1 cargo test -p padcuts-keys --test keyboards      (as root)
#![cfg(target_os = "linux")]
#![allow(dead_code)]

#[path = "../src/devices.rs"]
mod devices;
#[path = "../src/filter.rs"]
mod filter;

use devices::Kind;
use filter::{EV_KEY, EV_LED, END, key};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Mutex, mpsc::{self, Receiver, TryRecvError}},
    thread::sleep,
    time::{Duration, Instant},
};

const A: u16 = 30;
const CTRL: u16 = 29;
const SHIFT: u16 = 42;
const NUMLOCK: u16 = 69;
const SEVEN: u16 = 71;
const EIGHT: u16 = 72;
const PLUS: u16 = 78;

fn ms(n: u64) -> Duration { Duration::from_millis(n) }

/// Waits until something is true.
fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(found) = check() { return found; }
        assert!(start.elapsed() < ms(4000), "waited too long: {what}");
        sleep(ms(2));
    }
}

/// Runs a test with NumLock off and with NumLock on in the kernel, which puts that on the lamps of all keyboards when one
/// appears or is let go.
fn with_devices(test: fn()) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    if std::env::var_os("NUMPAD_TEST_DEVICES").is_none() { return eprintln!("skipped: it would take this PC's keyboards"); }
    let _wait = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    for numlock in [false, true] {
        eprintln!("  with NumLock {} in the kernel", if numlock { "on" } else { "off" });
        kernel(if numlock { 0x22 } else { 0 });
        test();
    }
}
/// Sets NumLock and CapsLock in the kernel. In a graphical session, it does not listen to the keyboard itself.
fn kernel(locks: i32) {
    let console = File::open("/dev/tty0").unwrap();
    for (request, value) in [(0x4b45, 4), (0x4b65, locks)] { assert_eq!(unsafe { libc::ioctl(console.as_raw_fd(), request, value) }, 0); }
    sleep(ms(50));
}

fn files() -> Vec<File> { fs::read_dir("/dev/input").unwrap().flatten().filter_map(|e| devices::open(&e.path()).ok()).collect() }
/// Keyboards that were here before are taken too.
fn count(new: usize) -> usize {
    static HERE: Mutex<Option<usize>> = Mutex::new(None);
    let here = *HERE.lock().unwrap().get_or_insert_with(|| {
        let ours = |f: &File| { let mut name = [0u8; 5]; unsafe { libc::ioctl(f.as_raw_fd(), 0x8005_4506, name.as_mut_ptr()) }; &name == b"Test " };
        files().iter().filter(|f| matches!(devices::kind(f), Kind::Numpad) && !ours(f)).count()
    });
    here + new
}
fn keyboards(new: usize) -> String { format!("keyboards {}", count(new)) }

/// A made-up keyboard.
struct Board { file: File, name: String }
impl Board {
    fn new(name: &str, numpad: bool, lamps: bool) -> Self {
        let file = devices::open(Path::new("/dev/uinput")).expect("/dev/uinput");
        let set = |request: u64, n: u64| assert!(unsafe { libc::ioctl(file.as_raw_fd(), request as _, n) } >= 0, "{request:x} {n}");
        set(0x4004_5564, EV_KEY as u64);
        let keys: Vec<u64> = if numpad { (1..=88).chain(96..=111).chain([125]).collect() } else { (1..=68).collect() };
        for k in keys { set(0x4004_5565, k); }
        if lamps { set(0x4004_5564, EV_LED as u64); for l in 0..3 { set(0x4004_5569, l); } }
        let mut setup: libc::uinput_setup = unsafe { std::mem::zeroed() };
        (setup.id.bustype, setup.id.vendor, setup.id.product) = (3, 0x1234, 0x5678);
        for (to, from) in setup.name.iter_mut().zip(name.bytes()) { *to = from as _; }
        set(0x405c_5503, &raw const setup as u64);
        set(0x5501, 0);
        let board = Self { file, name: name.into() };
        until("the test keyboard", || board.find(false));
        board
    }
    fn full() -> Self { Self::new("Test keyboard", true, true) }
    /// The file of this keyboard, or of the catcher's copy of it.
    fn find(&self, copy: bool) -> Option<PathBuf> {
        fs::read_dir("/sys/class/input").ok()?.flatten().find_map(|entry| {
            let about = |what: &str| fs::read_to_string(entry.path().join("device").join(what)).unwrap_or_default();
            let file = Path::new("/dev/input").join(entry.file_name());
            (about("name").trim() == self.name && (about("phys").trim() == "padcuts") == copy && file.exists()).then_some(file)
        })
    }
    fn send(&self, code: u16, value: i32) { devices::write(&self.file, &[key(code, value), END]); sleep(ms(15)); }
    fn tap(&self, code: u16) { self.send(code, 1); self.send(code, 0); }
    fn lamp(&self) -> bool { devices::numlock_lamp(&devices::open(&self.find(false).unwrap()).unwrap()).unwrap() }
    fn direct(&self) -> Desktop { Desktop::open(self.find(false).unwrap()) }
    fn copy(&self) -> Desktop {
        let file = until("the copy of the keyboard", || self.find(true));
        hear_about(&file);
        Desktop::open(file)
    }
}

/// What the desktop does with a keyboard: read its keys, set its lamps.
struct Desktop(File);
impl Desktop {
    fn open(path: PathBuf) -> Self { Self(until("a keyboard to open", || devices::open(&path).ok())) }
    fn keys(&self) -> Vec<(u16, i32)> {
        sleep(ms(30));
        devices::read(&self.0).unwrap().into_iter().filter(|e| e.kind == EV_KEY).map(|e| (e.code, e.value)).collect()
    }
    fn numlock(&self, on: bool) { set(&self.0, on); sleep(ms(40)); }
}
/// A desktop hears about a copy from udev, which waits until its lamps are ready: see 70-padcuts.rules.
fn hear_about(path: &Path) {
    let age = fs::metadata(path).and_then(|m| m.created()).ok().and_then(|made| made.elapsed().ok()).unwrap_or_default();
    sleep(ms(200).saturating_sub(age));
}
fn set(file: &File, numlock: bool) { devices::set_lamps(file, &if numlock { BTreeSet::from([0]) } else { BTreeSet::new() }); }
/// A desktop with one NumLock for all keyboards shows it on all of them.
fn numlock_everywhere(on: bool) { for file in files() { set(&file, on); } sleep(ms(40)); }
/// A desktop sets the lamps of each new keyboard, which are the copies. It needs some time for each.
fn numlock_on_copies(on: bool, count: usize, time: Duration) { on_copies(count, |copy| { sleep(time); set(copy, on); }); }
/// Hyprland turns them all off, and shows NumLock a moment later. If someone types, it then shows the one of that keyboard.
fn hyprland_on_copies(new: bool, before: bool, typing: bool, count: usize) {
    on_copies(count, |copy| {
        for (time, on) in [(10, false), (15, new)] { sleep(ms(time)); set(copy, on); }
        if typing { set(copy, before); }
        if new == before { return; }
        numlock_is_pressed(copy);
        for on in [new, before] { set(copy, on); } // after a key, it shows what was before it first
    });
}
fn numlock_is_pressed(copy: &File) {
    until("NumLock to be pressed", || devices::read(copy).unwrap().iter().any(|e| (e.code, e.value) == (NUMLOCK, 0)).then_some(()));
}
fn on_copies(mut count: usize, answer: impl Fn(&File)) {
    let mut seen = BTreeSet::new();
    until("the copies", || {
        for path in fs::read_dir("/dev/input").unwrap().flatten().map(|e| e.path()) {
            let Some(file) = Some(&path).filter(|p| !seen.contains(*p)).and_then(|p| devices::open(p).ok()) else { continue };
            let mut place = [0u8; 16];
            unsafe { libc::ioctl(file.as_raw_fd(), 0x8010_4507, place.as_mut_ptr()) };
            if place.starts_with(b"padcuts") { hear_about(&path); answer(&file); count -= 1; }
            seen.insert(path);
        }
        (count == 0).then_some(())
    });
}

const TAP_A: [(u16, i32); 2] = [(A, 1), (A, 0)];
const TAP_7: [(u16, i32); 2] = [(SEVEN, 1), (SEVEN, 0)];
const TAP_8: [(u16, i32); 2] = [(EIGHT, 1), (EIGHT, 0)];
const TAP_NUMLOCK: [(u16, i32); 2] = [(NUMLOCK, 1), (NUMLOCK, 0)];

struct Catcher { child: Child, to: Option<ChildStdin>, from: Receiver<String> }
impl Catcher {
    fn start(keys: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_padcuts-keys")).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (to, (send, from)) = (child.stdin.take(), mpsc::channel());
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        std::thread::spawn(move || lines.map_while(Result::ok).for_each(|line| { let _ = send.send(line); }));
        let mut catcher = Self { child, to, from };
        catcher.want(keys);
        catcher
    }
    fn want(&mut self, keys: &str) { writeln!(self.to.as_mut().unwrap(), "{keys}").unwrap(); }
    fn expect(&self, line: &str) { assert_eq!(self.from.recv_timeout(ms(5000)).as_deref(), Ok(line)); }
    fn silent(&self) { assert_eq!(self.from.recv_timeout(ms(60)).ok(), None); }
    fn end(mut self) { drop(self.to.take()); assert!(self.child.wait().unwrap().success()); }
}
impl Drop for Catcher { fn drop(&mut self) { drop(self.to.take()); let _ = self.child.wait(); } }

/// Starts the catcher and answers for the desktop, which has NumLock off.
fn start(keys: &str, board: &Board, count: usize) -> (Catcher, Desktop) {
    numlock_everywhere(false);
    let catcher = Catcher::start(keys);
    let desktop = board.copy();
    numlock_everywhere(false);
    catcher.expect(&keyboards(count));
    assert_eq!(desktop.keys(), [], "nothing was pressed by itself");
    (catcher, desktop)
}

#[test]
fn keys_that_are_set_are_taken() {
    with_devices(|| {
        let (board, without_numpad) = (Board::full(), Board::new("Test keyboard without numpad", false, true));
        let direct = board.direct();
        let mut catcher = Catcher::start("");
        catcher.silent();
        assert!(board.find(true).is_none(), "nothing is taken while no key is set");

        catcher.want("7 plus");
        let desktop = board.copy();
        board.tap(A);
        assert_eq!(direct.keys(), TAP_A, "the real keyboard still works during the handover");
        numlock_everywhere(false);
        catcher.expect(&keyboards(1));
        assert_eq!(desktop.keys(), [], "nothing was typed twice");
        assert!(without_numpad.find(true).is_none(), "a keyboard without a numpad is left alone");

        board.tap(A);
        board.tap(EIGHT);
        assert_eq!(desktop.keys(), [TAP_A, TAP_8].concat(), "keys that are not set pass");
        assert_eq!(direct.keys(), [], "and arrive only once");
        board.send(SEVEN, 1);
        board.send(SEVEN, 2);
        board.send(SEVEN, 0);
        catcher.expect("key 7");
        catcher.silent();
        board.tap(PLUS);
        catcher.expect("key plus");
        assert_eq!(desktop.keys(), [], "the desktop does not see the keys that are set");

        // Other keys are chosen in the window.
        catcher.want("8");
        catcher.expect(&keyboards(1));
        board.tap(SEVEN);
        board.tap(EIGHT);
        catcher.expect("key 8");
        assert_eq!(desktop.keys(), TAP_7);
    });
}

#[test]
fn numlock_and_ctrl_leave_the_numpad_alone() {
    with_devices(|| {
        let (board, without_numpad) = (Board::full(), Board::new("Test keyboard without numpad", false, true));
        let (catcher, desktop) = start("7", &board, 1);
        desktop.numlock(true);
        assert!(board.lamp(), "the lamp of the real keyboard follows the desktop");
        board.tap(SEVEN);
        catcher.silent();
        assert_eq!(desktop.keys(), TAP_7, "with NumLock on, the numpad types");
        desktop.numlock(false);
        assert!(!board.lamp());

        board.send(CTRL, 1);
        board.tap(SEVEN);
        board.send(CTRL, 0);
        assert_eq!(desktop.keys(), [(CTRL, 1), (SEVEN, 1), (SEVEN, 0), (CTRL, 0)], "Ctrl with a numpad key passes");
        without_numpad.send(SHIFT, 1);
        board.tap(SEVEN);
        without_numpad.send(SHIFT, 0);
        assert_eq!(desktop.keys(), TAP_7, "Shift on another keyboard counts too");
        catcher.silent();
        board.tap(SEVEN);
        catcher.expect("key 7");
    });
}

#[test]
fn plugging_in_does_not_change_numlock() {
    with_devices(|| {
        let board = Board::full();
        let (catcher, desktop) = start("7", &board, 1);
        for numlock in [true, false] {
            desktop.numlock(numlock);
            let other = Board::new("Test keyboard without numpad", false, true);
            sleep(ms(200));
            assert_eq!(board.lamp(), numlock, "the lamp is as before");
            board.tap(SEVEN);
            if numlock { assert_eq!(desktop.keys(), TAP_7); } else { catcher.expect("key 7"); }
            catcher.silent();
            drop(other);
        }

        // A second numpad, without lamps, that is unplugged again.
        desktop.numlock(true);
        let second = Board::new("Test numpad", true, false);
        let desktop2 = second.copy();
        desktop2.numlock(true);
        catcher.expect(&keyboards(2));
        second.tap(SEVEN);
        assert_eq!(desktop2.keys(), TAP_7, "NumLock is on there too, and was not pressed");
        board.tap(SEVEN);
        assert_eq!(desktop.keys(), TAP_7, "and still on here");
        desktop2.numlock(false);
        second.tap(SEVEN);
        catcher.expect("key 7");
        drop(second);
        catcher.expect(&keyboards(1));
        assert_eq!(desktop.keys(), []);
    });
}

/// Some desktops start each new keyboard with their own setting for NumLock.
#[test]
fn numlock_stays_as_it_was() {
    with_devices(|| {
        let board = Board::full();
        for (before, new) in [(true, false), (false, true), (true, true), (false, false)] {
            numlock_everywhere(before);
            let catcher = Catcher::start("7");
            let desktop = board.copy();
            numlock_on_copies(new, count(1), ms(30));
            catcher.expect(&keyboards(1));
            assert_eq!(desktop.keys(), if before == new { vec![] } else { TAP_NUMLOCK.to_vec() }, "was {before}, starts as {new}");
            desktop.numlock(before);
            assert_eq!(board.lamp(), before);
            catcher.end();
            assert_eq!(board.lamp(), before, "and after it ends");
        }
        // If the lamps say different things, the desktop is right.
        let _other = Board::new("Test keyboard without numpad", false, true);
        numlock_everywhere(false);
        set(&board.direct().0, true);
        let catcher = Catcher::start("7");
        let desktop = board.copy();
        numlock_on_copies(false, count(1), ms(30));
        catcher.expect(&keyboards(1));
        assert_eq!(desktop.keys(), []);
    });
}

/// Hyprland has a NumLock for each keyboard, but shows the one of the keyboard that was used last on the lamps of all.
#[test]
fn numlock_in_hyprland() {
    with_devices(|| {
        let (first, second) = (Board::full(), Board::new("Test numpad", true, true));
        let direct = first.direct();
        let (catcher, desktop) = start("own-numlock 7", &first, 2);
        let desktop2 = second.copy();
        first.tap(NUMLOCK);
        numlock_everywhere(true); // the first keyboard's
        sleep(ms(400));
        second.tap(SHIFT);
        numlock_everywhere(false); // the second keyboard's
        assert!(first.lamp() && !second.lamp(), "each keyboard shows its own");
        desktop.keys();
        first.tap(SEVEN);
        assert_eq!(desktop.keys(), TAP_7);
        catcher.silent();
        second.tap(SEVEN);
        catcher.expect("key 7");
        assert_eq!(desktop2.keys(), [(SHIFT, 1), (SHIFT, 0)]);

        // NumLock is pressed while the lamp is right already.
        numlock_everywhere(true);
        second.tap(NUMLOCK);
        assert!(second.lamp());
        second.tap(SEVEN);
        catcher.silent();

        // The desktop missed that NumLock was switched on, because this happened on the copy.
        direct.keys();
        catcher.end();
        assert_eq!(direct.keys(), TAP_NUMLOCK);
    });
}

/// Its first answer for a new keyboard is the one that counts, also if someone types at that moment.
#[test]
fn typing_while_it_starts_in_hyprland() {
    with_devices(|| {
        let board = Board::full();
        for (before, new) in [(false, true), (true, false), (true, true), (false, false), (false, true)] {
            for typing in [false, true] {
                let what = format!("was {before}, starts as {new}, typing {typing}");
                numlock_everywhere(before);
                let (direct, all, (done, wait)) = (board.direct(), count(1), mpsc::channel::<()>());
                let hyprland = std::thread::spawn(move || hyprland_on_copies(new, before, typing, all));
                let typist = std::thread::spawn(move || while typing && wait.try_recv() == Err(TryRecvError::Empty) { set(&direct.0, before); });
                let catcher = Catcher::start("own-numlock 7");
                let desktop = board.copy();
                catcher.expect(&keyboards(1));
                drop(done);
                for thread in [hyprland, typist] { thread.join().unwrap(); }
                assert_eq!(desktop.keys(), if before == new { vec![] } else { TAP_NUMLOCK.to_vec() }, "{what}");
                assert_eq!(board.lamp(), before, "{what}");
                board.tap(SEVEN);
                if before { assert_eq!(desktop.keys(), TAP_7, "{what}"); } else { catcher.expect("key 7"); }
                catcher.end();
            }
            if (before, new) == (false, false) { kernel(0x44); } // the last round is with CapsLock on in the kernel
        }
    });
}

/// The desktop shows a moment later that NumLock was pressed. If the next copy is made just then, that gets lost.
#[test]
fn a_desktop_that_answers_late() {
    with_devices(|| {
        let boards = ["Test one", "Test two"].map(|name| Board::new(name, true, true));
        for (before, new) in [(false, true), (true, false)] {
            numlock_everywhere(before);
            let catcher = Catcher::start("7");
            on_copies(count(2), |copy| {
                set(copy, new);
                numlock_is_pressed(copy);
                let devices = || fs::read_dir("/sys/class/input").unwrap().count();
                let (here, start) = (devices(), Instant::now());
                while devices() == here && start.elapsed() < ms(200) { sleep(ms(1)); }
                set(copy, before);
            });
            catcher.expect(&keyboards(2));
            for board in &boards {
                assert_eq!(board.lamp(), before);
                let desktop = Desktop::open(board.find(true).unwrap());
                board.tap(SEVEN);
                if before { assert_eq!(desktop.keys(), TAP_7); } else { catcher.expect("key 7"); }
            }
            catcher.silent();
            catcher.end();
        }
    });
}

#[test]
fn a_key_that_is_held_does_not_get_stuck() {
    with_devices(|| {
        let board = Board::full();
        let direct = board.direct();
        numlock_everywhere(false);
        board.send(A, 1);
        let catcher = Catcher::start("7");
        let desktop = board.copy();
        numlock_everywhere(false);
        sleep(ms(500));
        catcher.silent();
        board.send(A, 0);
        catcher.expect(&keyboards(1));
        assert_eq!(direct.keys(), TAP_A);
        assert_eq!(desktop.keys(), []);
        catcher.end();
        board.tap(SEVEN);
        assert_eq!(direct.keys(), TAP_7, "after it ends, the keyboard is as before");
    });
}

/// Desktops based on wlroots do not touch the lamps of a new keyboard if they should be off.
#[test]
fn a_desktop_that_does_not_set_the_lamps() {
    with_devices(|| {
        let board = Board::full();
        numlock_everywhere(false);
        let catcher = Catcher::start("7");
        let desktop = board.copy();
        catcher.expect(&keyboards(1));
        board.tap(SEVEN);
        catcher.expect("key 7");
        assert_eq!(desktop.keys(), []);
        assert!(devices::lamps(&board.direct().0).is_empty());
    });
}

/// It sets the lamps of a new keyboard at once, while the next one may still be on its way. No answer may get lost.
#[test]
fn a_desktop_that_is_quick() {
    with_devices(|| {
        let boards = ["Test one", "Test two", "Test three", "Test four"].map(|name| Board::new(name, true, true));
        numlock_everywhere(true);
        let catcher = Catcher::start("own-numlock 7");
        numlock_on_copies(true, count(4), ms(5));
        catcher.expect(&keyboards(4));
        for board in &boards {
            let desktop = Desktop::open(board.find(true).unwrap());
            board.tap(SEVEN);
            assert_eq!(desktop.keys(), TAP_7, "NumLock is on, and was not pressed");
        }
        catcher.silent();
    });
}

/// Right after a login, a desktop can be busy. Until it answers, the real keyboard has to work, and NumLock is left alone.
#[test]
fn a_desktop_that_is_slow() {
    with_devices(|| {
        let board = Board::full();
        let direct = board.direct();
        numlock_everywhere(true);
        let catcher = Catcher::start("7");
        let desktop = board.copy();
        sleep(ms(3000));
        catcher.silent();
        direct.keys();
        board.tap(SEVEN);
        assert_eq!(direct.keys(), TAP_7);
        numlock_on_copies(true, count(1), ms(30));
        catcher.expect(&keyboards(1));
        assert_eq!(desktop.keys(), []);
        assert!(board.lamp());
        board.tap(SEVEN);
        assert_eq!(desktop.keys(), TAP_7);
        catcher.silent();
    });
}

/// It never answers, but is known to have only one NumLock.
#[test]
fn a_desktop_that_shares_numlock() {
    with_devices(|| {
        let board = Board::full();
        numlock_everywhere(true);
        let catcher = Catcher::start("shared-numlock 7");
        let desktop = board.copy();
        sleep(ms(8000));
        catcher.expect(&keyboards(1));
        assert_eq!(desktop.keys(), []);
        assert!(board.lamp() && devices::numlock_lamp(&desktop.0) == Some(true));
        board.tap(SEVEN);
        assert_eq!(desktop.keys(), TAP_7);
        catcher.silent();
        desktop.numlock(false);
        board.tap(SEVEN);
        catcher.expect("key 7");
        assert_eq!(desktop.keys(), []);
    });
}

/// Another program has the keyboard at first.
#[test]
fn a_keyboard_that_is_free_later() {
    with_devices(|| {
        let board = Board::full();
        numlock_everywhere(false);
        let other = board.direct();
        devices::take(&other.0, true).unwrap();
        let catcher = Catcher::start("7");
        sleep(ms(300));
        assert!(board.find(true).is_none());
        drop(other);
        let desktop = board.copy();
        numlock_everywhere(false);
        while catcher.from.recv_timeout(ms(5000)).unwrap() != keyboards(1) {}
        board.tap(SEVEN);
        catcher.expect("key 7");
        assert_eq!(desktop.keys(), []);
    });
}
