//! The part of PadCuts that reads the numpad on Linux. It works below the desktop, so it works in every desktop.
//!
//! It is installed with the right to read keyboards (the group "input"), which nothing else in PadCuts has. So it
//! does as little as possible: it takes a key only if it was asked for, NumLock is off, and no Ctrl, Shift, Alt or Super is
//! held. All other keys go on to the desktop, and it tells nobody about them.
//!
//! In:  a line with the names of the keys to take, and again whenever they change. It ends when the input ends. The words
//!      "own-numlock" and "shared-numlock" tell about the desktop, see `Numlocks`.
//! Out: "key NAME" when one is pressed, "keyboards COUNT" when that changes, "error WHY" before it gives up.
#![cfg(target_os = "linux")]

mod devices;
mod filter;

use devices::{Kind, LED_NUMLOCK, LED_SCROLLLOCK};
use filter::{END, EV_KEY, EV_LED, Filter, MODIFIERS, NUMLOCK, NUMPAD, Outcome, key};
use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    mem,
    os::{fd::{AsRawFd, FromRawFd}, unix::fs::MetadataExt},
    path::Path,
    process::ExitCode,
    thread::sleep,
    time::{Duration, Instant},
};

const INPUT: &str = "/dev/input";
const SEATS: &str = "/run/systemd/seats";
/// How long the desktop gets to notice a new keyboard before the real one goes quiet, if it does not show that it did.
const HANDOVER: Duration = Duration::from_millis(2000);
/// The same while NumLock is on. Nearly all desktops show that on a new keyboard, so one that does not is still busy.
const PATIENCE: Duration = Duration::from_millis(10_000);
/// One keyboard can appear as several devices, one after the other.
const PLUGGED_IN: Duration = Duration::from_millis(300);
/// How long the desktop may take to turn the lamp on after NumLock was pressed.
const ANSWER: Duration = Duration::from_millis(300);
/// How long the next new keyboard waits for the desktop to notice the one before, which it hears about after 200 ms.
const NEXT: Duration = Duration::from_millis(700);

/// How many NumLocks the desktop has.
#[derive(Clone, Copy, Default, PartialEq)]
enum Numlocks {
    #[default]
    Unknown,
    /// One for all keyboards. A new one gets it too. (GNOME, KDE, everything on X11)
    Shared,
    /// One for each keyboard. (Hyprland)
    Own,
}

/// What is left to do after a look at what is plugged in.
enum Left { Nothing, More, Busy }

/// A keyboard that is plugged in, and the lamps that should be on.
///
/// The kernel puts its own idea on the lamps of all keyboards when one appears, and on those of one that is let go. That
/// has nothing to do with NumLock in the desktop, so it has to be undone every time.
struct Real { file: File, lamps: BTreeSet<u16> }

struct Keyboard {
    real: Real,
    copy: File,
    filter: Filter,
    lamps: BTreeSet<u16>,     // the lamps of the copy, as the desktop set them
    numlock: bool,
    answer_until: Instant,    // until then, a change of the NumLock lamp is about this keyboard
    take_at: Option<Instant>, // nothing once it is taken
    made: Instant,
    noticed: bool,            // whether the desktop has set the lamps of the copy
    cleared: bool,            // whether Hyprland has turned them all off, which it does before that
    before: Option<bool>,     // whether NumLock was on when it was taken
    numlocks: Numlocks,
}

impl Keyboard {
    fn new(real: Real, numlocks: Numlocks) -> io::Result<Self> {
        let (copy, now) = (devices::copy(&real.file)?, Instant::now());
        let mut new = Self { real, copy, filter: Filter::default(), lamps: BTreeSet::new(), numlock: false, answer_until: now, take_at: Some(now + HANDOVER), made: now, noticed: false, cleared: false, before: None, numlocks };
        // Right now, the kernel shows the same on all keyboards. If the copy does not, the desktop was quicker than us, which
        // 70-padcuts.rules makes rare. In Hyprland this says nothing: typing on the real keyboard changes its lamps there.
        new.lamps()?;
        new.noticed = numlocks != Numlocks::Own && devices::numlock_lamp(&new.real.file).is_some_and(|kernel| kernel != new.numlock);
        new.cleared = false; // that was the kernel
        if !new.noticed { new.mark(); }
        devices::set_lamps(&new.real.file, &new.real.lamps);
        Ok(new)
    }

    /// A desktop sets all lamps of a new keyboard at once. So when this one goes off, the desktop knows the copy.
    fn mark(&mut self) {
        (self.lamps, self.numlock, self.take_at) = (BTreeSet::from([LED_SCROLLLOCK]), false, Some(Instant::now() + HANDOVER));
        devices::set_lamps(&self.copy, &self.lamps);
    }

    fn put_lamps_back(&mut self) {
        let _ = devices::read(&self.copy); // what the kernel did
        devices::set_lamps(&self.copy, &self.lamps);
        devices::set_lamps(&self.real.file, &self.real.lamps);
    }

    /// Takes the keyboard over, but not while a key is held: the desktop would never see it go up.
    fn take(&mut self) -> io::Result<()> {
        let (file, lamps) = (&self.real.file, devices::lamps(&self.real.file));
        let quiet = || devices::keys_down(file).is_empty();
        let taken = quiet() && { devices::take(file, true)?; quiet() || { devices::take(file, false)?; devices::set_lamps(file, &lamps); false } };
        if !taken { self.take_at = Some(Instant::now() + Duration::from_millis(100)); return Ok(()); }
        devices::read(&self.real.file)?; // the desktop has these already
        self.lamps.remove(&LED_SCROLLLOCK);
        (self.take_at, self.answer_until) = (None, Instant::now());
        self.show();
        Ok(())
    }

    /// The real keyboard shows the lamps that the desktop set on the copy.
    fn show(&mut self) {
        if self.take_at.is_some() { return; }
        self.real.lamps = self.lamps.clone();
        if self.numlock { self.real.lamps.insert(LED_NUMLOCK); } else { self.real.lamps.remove(&LED_NUMLOCK); }
        devices::set_lamps(&self.real.file, &self.real.lamps);
    }

    /// The desktop turned lamps of the copy on or off.
    ///
    /// Hyprland remembers NumLock for each keyboard, but shows the one of the keyboard that was used last on the lamps of
    /// all. There, only a change right after NumLock was pressed on this keyboard says something about it, or the first one.
    /// Before that one, it turns all lamps of a new keyboard off.
    fn lamps(&mut self) -> io::Result<()> {
        for event in devices::read(&self.copy)?.into_iter().filter(|e| e.kind == EV_LED) {
            if !(if event.value != 0 { self.lamps.insert(event.code) } else { self.lamps.remove(&event.code) }) { continue; } // that was us
            let (on, waiting) = (self.lamps.contains(&LED_NUMLOCK), self.take_at.is_some());
            if self.numlocks == Numlocks::Own {
                if if waiting { self.noticed } else { Instant::now() >= self.answer_until } { continue; } // it may be another keyboard's
                if waiting && !on && !mem::replace(&mut self.cleared, true) { self.mark(); continue; }
            }
            (self.numlock, self.noticed) = (on, true);
            if let Some(at) = &mut self.take_at { *at = (*at).min(Instant::now() + Duration::from_millis(100)); }
        }
        self.show();
        Ok(())
    }

    /// NumLock is pressed on this keyboard. If the lamp is right after that, nothing will change, so what it shows now counts.
    fn numlock_pressed(&mut self) {
        (self.numlock, self.answer_until) = (self.lamps.contains(&LED_NUMLOCK), Instant::now() + ANSWER);
        self.show();
    }

    /// Passes on what was typed, except for the keys that are ours.
    fn keys(&mut self, wanted: &[u16], others: &[Real], elsewhere: bool) -> io::Result<()> {
        for event in devices::read(&self.real.file)? {
            if self.take_at.is_some() { continue; }
            if event.kind == EV_LED && self.numlocks == Numlocks::Own && (event.value != 0) != self.real.lamps.contains(&event.code) { self.show(); } // it did that here too
            if (event.kind, event.code) == (EV_KEY, NUMLOCK) { self.numlock_pressed(); }
            let held = elsewhere || self.modifier();
            let numlock = self.numlock;
            let ours = |code| wanted.contains(&code) && !numlock && !held
                && !others.iter().any(|k| { let down = devices::keys_down(&k.file); MODIFIERS.iter().any(|m| down.contains(m)) });
            match self.filter.event(event, ours) {
                Outcome::Nothing => {}
                Outcome::Pass(events) => devices::write(&self.copy, &events),
                Outcome::Lost => { let down = devices::keys_down(&self.real.file); devices::write(&self.copy, &self.filter.resync(&down)); }
            }
        }
        Ok(())
    }

    fn modifier(&self) -> bool { MODIFIERS.iter().any(|m| self.filter.is_down(*m)) }
    fn is_due(&self) -> bool { self.take_at.is_some_and(|t| t <= Instant::now()) }
}

fn press_numlock(file: &File) { for value in [1, 0] { devices::write(file, &[key(NUMLOCK, value), END]); } }

/// Everything that is plugged in.
#[derive(Default)]
struct Devices {
    known: HashMap<String, u64>, // the files that were looked at, with their numbers on the disk
    numpads: Vec<Keyboard>,
    waiting: Vec<(String, Real)>, // keyboards with a numpad that have no copy yet
    others: Vec<Real>, // keyboards without a numpad. Nothing is read from them; they are only asked whether Ctrl and so on are down.
    newest: u32,
    numlocks: Numlocks,
}

impl Devices {
    /// Looks for new keyboards and makes a copy of one. The kernel changes the lamps of all keyboards then, and if the desktop
    /// answers for one of them at that moment, that is lost. So the others wait until it has noticed the one before, and has
    /// shown that NumLock was pressed.
    fn look(&mut self) -> io::Result<Left> {
        let mut problem = None;
        for entry in fs::read_dir(INPUT).into_iter().flatten().flatten() { // the folder is not there while nothing is plugged in
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(number) = entry.metadata().map(|m| m.ino()) else { continue };
            if !name.starts_with("event") || self.known.get(&name) == Some(&number) { continue; }
            let file = match devices::open(&entry.path()) {
                Ok(file) => file,
                Err(error) => { problem = Some(error); continue; } // perhaps it is new and not ready yet
            };
            self.known.insert(name.clone(), number);
            let (kind, real) = (devices::kind(&file), Real { lamps: devices::lamps(&file), file });
            match kind { Kind::Numpad => self.waiting.push((name, real)), Kind::Keyboard => self.others.push(real), Kind::Other => {} }
        }
        if let Some(error) = problem && self.known.is_empty() { return Err(error); }
        if self.waiting.is_empty() { return Ok(Left::Nothing); }
        if self.numpads.iter().any(|k| !k.noticed && k.made.elapsed() < NEXT || Instant::now() < k.answer_until) { return Ok(Left::More); }
        let mut busy = false;
        let new = self.keep_lamps(|all| {
            while let Some((name, real)) = all.waiting.pop() {
                // A program like keyd has it, and makes its own keyboard. Or it is another one of us that is about to end.
                let free = devices::take(&real.file, true).and_then(|()| devices::take(&real.file, false));
                if free.is_err_and(|e| e.kind() == ErrorKind::ResourceBusy) { all.known.remove(&name); busy = true; continue; }
                if all.numpads.len() == 16 { break; } // another program does the same to our keyboards
                match Keyboard::new(real, all.numlocks) {
                    Err(error) if error.raw_os_error() == Some(libc::ENODEV) => {} // it was unplugged again
                    new => return new.map(Some),
                }
            }
            Ok(None)
        })?;
        self.numpads.extend(new);
        Ok(if !self.waiting.is_empty() { Left::More } else if busy { Left::Busy } else { Left::Nothing })
    }

    /// Does something after which the kernel changes the lamps of all keyboards.
    fn keep_lamps<T>(&mut self, act: impl FnOnce(&mut Self) -> T) -> T {
        let not_taken = self.numpads.iter_mut().filter(|k| k.take_at.is_some()).map(|k| &mut k.real);
        for real in not_taken.chain(&mut self.others).chain(self.waiting.iter_mut().map(|w| &mut w.1)) { real.lamps = devices::lamps(&real.file); }
        let result = act(self);
        for keyboard in &mut self.numpads { keyboard.put_lamps_back(); }
        for real in self.others.iter().chain(self.waiting.iter().map(|w| &w.1)) { devices::set_lamps(&real.file, &real.lamps); }
        self.newest = newest();
        result
    }

    /// Takes over the keyboards that are due.
    fn take(&mut self) {
        // What NumLock was before. If the lamps do not agree, there is no telling. Those that were switched just now do not count.
        let settled = self.numpads.iter().filter(|k| k.take_at.is_some() || k.answer_until <= Instant::now()).map(|k| &k.real);
        let lamps: BTreeSet<bool> = settled.chain(&self.others).chain(self.waiting.iter().map(|w| &w.1)).filter_map(|r| devices::numlock_lamp(&r.file)).collect();
        let before = if lamps.len() == 1 { lamps.first().copied() } else { None };
        for keyboard in self.numpads.iter_mut().filter(|k| k.is_due() && !k.noticed && before == Some(true) && k.made.elapsed() < PATIENCE) {
            keyboard.take_at = Some(Instant::now() + Duration::from_millis(100));
        }
        self.numpads.retain_mut(|k| !k.is_due() || k.take().is_ok());
        for keyboard in self.numpads.iter_mut().filter(|k| k.take_at.is_none() && k.before.is_none()) {
            let before = *keyboard.before.insert(before.unwrap_or(keyboard.numlock));
            if before == keyboard.numlock { continue; }
            if keyboard.numlocks != Numlocks::Shared { // it started the new keyboard with its own setting: switch it to what it was
                keyboard.numlock_pressed();
                press_numlock(&keyboard.copy);
            } else if !keyboard.noticed {
                keyboard.numlock = before;
                keyboard.lamps.insert(LED_NUMLOCK);
                keyboard.show();
                keyboard.put_lamps_back();
            }
        }
    }
}

impl Drop for Devices {
    /// Gives the keyboards back.
    fn drop(&mut self) {
        self.keep_lamps(|all| for keyboard in &all.numpads { let _ = devices::take(&keyboard.real.file, false); });
        // Hyprland still has the old NumLock for them.
        for keyboard in self.numpads.iter().filter(|k| self.numlocks == Numlocks::Own && k.before.is_some_and(|b| b != k.numlock)) {
            if at_the_pc() { press_numlock(&keyboard.real.file); }
        }
    }
}

/// The kernel numbers its input devices. A higher number than before means that something was plugged in.
fn newest() -> u32 {
    fs::read_dir("/sys/class/input").into_iter().flatten().flatten()
        .filter_map(|entry| entry.file_name().to_str()?.strip_prefix("input")?.parse().ok()).max().unwrap_or(0)
}

/// Is this the user who sits at the PC? Someone else who is logged in must not get the keyboard.
fn at_the_pc() -> bool {
    let Ok(seat) = fs::read_to_string(format!("{SEATS}/seat0")) else { return !Path::new(SEATS).exists() }; // no logind on this PC
    seat.lines().find_map(|line| line.strip_prefix("ACTIVE_UID=")) == Some(&unsafe { libc::getuid() }.to_string())
}

/// Tells when something is plugged in, or another user takes the seat.
fn watch() -> io::Result<File> {
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    if fd < 0 { return Err(io::Error::last_os_error()); }
    let file = unsafe { File::from_raw_fd(fd) };
    for (folder, events) in [(c"/dev/input", libc::IN_CREATE | libc::IN_ATTRIB), (c"/run/systemd/seats", libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE | libc::IN_DELETE)] {
        unsafe { libc::inotify_add_watch(fd, folder.as_ptr(), events) };
    }
    Ok(file)
}

fn say(text: &str) { let _ = io::stdout().write_all(format!("{text}\n").as_bytes()); }

fn run() -> io::Result<()> {
    // If the reader hangs, the keyboard must not hang with it.
    for fd in [0, 1] { unsafe { libc::fcntl(fd, libc::F_SETFL, libc::fcntl(fd, libc::F_GETFL) | libc::O_NONBLOCK) }; }
    let mut watch = watch()?;
    let (mut devices, mut wanted, mut numlocks, mut typed) = (Devices::default(), Vec::<u16>::new(), Numlocks::Unknown, Vec::<u8>::new());
    let (mut look_at, mut tries, mut count) = (None::<Instant>, 0, usize::MAX);
    loop {
        if look_at.is_some_and(|t| t <= Instant::now()) {
            look_at = None;
            if wanted.is_empty() || !at_the_pc() { devices = Devices::default(); }
            else {
                devices.numlocks = numlocks;
                match devices.look()? {
                    Left::More => look_at = Some(Instant::now() + Duration::from_millis(50)),
                    Left::Busy if tries < 5 => (tries, look_at) = (tries + 1, Some(Instant::now() + Duration::from_secs(1))),
                    _ => {}
                }
            }
        }
        if devices.numpads.iter().any(Keyboard::is_due) { devices.take(); }
        let waiting = devices.numpads.iter().filter(|k| k.take_at.is_some()).count();
        if waiting == 0 && (look_at.is_none() || tries > 0) && devices.numpads.len() != count && !wanted.is_empty() {
            count = devices.numpads.len();
            say(&format!("keyboards {count}"));
        }

        let mut files: Vec<libc::pollfd> = [0, watch.as_raw_fd()].into_iter()
            .chain(devices.numpads.iter().flat_map(|k| [k.real.file.as_raw_fd(), k.copy.as_raw_fd()]))
            .map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
        let next = devices.numpads.iter().filter_map(|k| k.take_at).chain(look_at).min();
        let wait = next.map_or(-1, |t| t.saturating_duration_since(Instant::now()).as_millis() as i32 + 1);
        if unsafe { libc::poll(files.as_mut_ptr(), files.len() as _, wait) } < 0 { continue; }
        let ready: Vec<bool> = files.iter().map(|f| f.revents != 0).collect();

        if ready[0] {
            let mut buffer = [0; 512];
            match io::stdin().read(&mut buffer) {
                Ok(0) => return Ok(()),
                Ok(size) => typed.extend(&buffer[..size]),
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                Err(error) => return Err(error),
            }
            while let Some(end) = typed.iter().position(|b| *b == b'\n') {
                let line = String::from_utf8_lossy(&typed[..end]).into_owned();
                typed.drain(..=end);
                let has = |wanted: &str| line.split_whitespace().any(|word| word == wanted);
                numlocks = if has("own-numlock") { Numlocks::Own } else if has("shared-numlock") { Numlocks::Shared } else { Numlocks::Unknown };
                wanted = line.split_whitespace().filter_map(|name| NUMPAD.iter().find(|k| k.0 == name)).map(|k| k.1).collect();
                (look_at, tries, count) = (Some(Instant::now()), 0, usize::MAX);
            }
        }
        if ready[1] {
            let mut buffer = [0; 4096];
            while watch.read(&mut buffer).is_ok_and(|size| size > 0) {}
            (look_at, tries) = (Some(Instant::now() + PLUGGED_IN), 0);
        }
        let lamps = ready[2..].iter().skip(1).step_by(2).any(|r| *r);
        if (lamps || ready[1]) && !devices.numpads.is_empty() && newest() > devices.newest {
            sleep(Duration::from_millis(60)); // the kernel is still busy with it: on a slow PC, its lamps take 40 ms
            devices.keep_lamps(|_| {});
        }

        let modifiers: Vec<bool> = devices.numpads.iter().map(Keyboard::modifier).collect();
        let mut gone = vec![];
        for (i, keyboard) in devices.numpads.iter_mut().enumerate() {
            let elsewhere = modifiers.iter().enumerate().any(|(j, down)| i != j && *down);
            let mut result = Ok(());
            if ready[2 * i + 3] { result = result.and(keyboard.lamps()); } // first, so that NumLock is right for the keys
            if ready[2 * i + 2] { result = result.and(keyboard.keys(&wanted, &devices.others, elsewhere)); }
            for code in mem::take(&mut keyboard.filter.pressed) {
                if let Some((name, _)) = NUMPAD.iter().find(|k| k.1 == code) { say(&format!("key {name}")); }
            }
            if result.is_err() { gone.push(i); } // it was unplugged
        }
        for i in gone.into_iter().rev() { devices.numpads.remove(i); }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => { say(&format!("error {error}")); ExitCode::FAILURE }
    }
}
