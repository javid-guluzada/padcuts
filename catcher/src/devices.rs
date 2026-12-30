//! The calls to Linux that Rust's standard library does not have: reading keyboards (evdev) and making one (uinput).

use crate::filter::{END, EV_KEY, EV_LED, EV_MSC, Event, NUMLOCK};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::{self, Error},
    mem::{size_of, size_of_val, zeroed},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::Path,
};

const EV_REL: u16 = 2;
const EV_ABS: u16 = 3;
pub const LED_NUMLOCK: u16 = 0;
pub const LED_SCROLLLOCK: u16 = 2;
/// Marks the keyboards we make, so that we never take one of them.
const MARK: &str = "padcuts";

const WRITE: u32 = 1;
const READ: u32 = 2;

fn ioctl(file: &File, direction: u32, kind: u8, number: u32, size: usize, argument: usize) -> io::Result<i32> {
    let request = direction << 30 | (size as u32) << 16 | (kind as u32) << 8 | number;
    let result = unsafe { libc::ioctl(file.as_raw_fd(), request as _, argument) };
    if result < 0 { Err(Error::last_os_error()) } else { Ok(result) }
}

/// Asks a device for a set of numbers, for example of all its keys.
fn numbers(file: &File, question: u32) -> BTreeSet<u16> {
    let mut bits = [0u8; 96]; // the highest key code is 767
    if ioctl(file, READ, b'E', question, bits.len(), bits.as_mut_ptr() as usize).is_err() { return BTreeSet::new(); }
    (0..768).filter(|n| bits[*n as usize / 8] >> (n % 8) & 1 == 1).collect()
}
fn supported(file: &File, kind: u16) -> BTreeSet<u16> { numbers(file, 0x20 + kind as u32) }

pub fn keys_down(file: &File) -> BTreeSet<u16> { numbers(file, 0x18) }

/// The lamps that are on.
pub fn lamps(file: &File) -> BTreeSet<u16> { numbers(file, 0x19) }
/// Whether its NumLock lamp is on. Nothing if it has none.
pub fn numlock_lamp(file: &File) -> Option<bool> {
    supported(file, EV_LED).contains(&LED_NUMLOCK).then(|| lamps(file).contains(&LED_NUMLOCK))
}
/// Turns these lamps on and all others off. Lamps that it does not have are ignored.
pub fn set_lamps(file: &File, on: &BTreeSet<u16>) {
    let events: Vec<Event> = (0..16).map(|code| Event { kind: EV_LED, code, value: on.contains(&code) as i32 }).chain([END]).collect();
    write(file, &events);
}

pub fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(path)
}

pub enum Kind { Numpad, Keyboard, Other }

pub fn kind(file: &File) -> Kind {
    let mut place = [0u8; 64];
    let _ = ioctl(file, READ, b'E', 7, place.len(), place.as_mut_ptr() as usize);
    let keys = supported(file, EV_KEY);
    let (moves, touches) = (supported(file, EV_REL), supported(file, EV_ABS));
    // 0 and 1 are left-right and up-down. Mice and touchpads are left alone, also if they claim to have keys.
    let points = |axes: &BTreeSet<u16>| axes.contains(&0) && axes.contains(&1);
    if place.starts_with(MARK.as_bytes()) || points(&moves) || points(&touches) { Kind::Other }
    else if [NUMLOCK, 71, 76, 79].iter().all(|k| keys.contains(k)) { Kind::Numpad }
    else if keys.contains(&29) || keys.contains(&42) { Kind::Keyboard }
    else { Kind::Other }
}

/// While we have a keyboard, only we get its keys.
pub fn take(file: &File, yes: bool) -> io::Result<()> { ioctl(file, WRITE, b'E', 0x90, size_of::<i32>(), yes as usize).map(drop) }

/// Makes a keyboard like this one, in its place. What is written to it reaches the desktop, and the desktop's changes to
/// its lamps can be read from it.
pub fn copy(original: &File) -> io::Result<File> {
    let new = open(Path::new("/dev/uinput")).map_err(|e| Error::new(e.kind(), format!("/dev/uinput: {e}")))?;
    let set = |what: u32, number: u16| ioctl(&new, WRITE, b'U', what, size_of::<i32>(), number as usize).map(drop);
    for (kind, what) in [(EV_KEY, 101), (EV_REL, 102), (EV_MSC, 104), (EV_LED, 105)] {
        let mut all = supported(original, kind);
        if kind == EV_LED { all.extend([0, 1, 2]); } // the desktop tells us about NumLock through its lamp, so there must be one
        if all.is_empty() { continue; }
        set(100, kind)?;
        for number in all { set(what, number)?; }
    }
    for axis in supported(original, EV_ABS) { // a volume wheel, for example
        let mut setup: libc::uinput_abs_setup = unsafe { zeroed() };
        setup.code = axis;
        ioctl(original, READ, b'E', 0x40 + axis as u32, size_of_val(&setup.absinfo), &raw mut setup.absinfo as usize)?;
        ioctl(&new, WRITE, b'U', 4, size_of_val(&setup), &raw const setup as usize)?;
    }
    let mark = format!("{MARK}\0");
    ioctl(&new, WRITE, b'U', 108, size_of::<usize>(), mark.as_ptr() as usize)?;
    // The same name and numbers, so that settings for this keyboard still apply.
    let mut setup: libc::uinput_setup = unsafe { zeroed() };
    ioctl(original, READ, b'E', 2, size_of_val(&setup.id), &raw mut setup.id as usize)?;
    ioctl(original, READ, b'E', 6, setup.name.len() - 1, setup.name.as_mut_ptr() as usize)?;
    ioctl(&new, WRITE, b'U', 3, size_of_val(&setup), &raw const setup as usize)?;
    ioctl(&new, 0, b'U', 1, 0, 0)?;
    Ok(new)
}

/// All events that are waiting.
pub fn read(file: &File) -> io::Result<Vec<Event>> {
    let mut all = vec![];
    loop {
        let mut buffer: [libc::input_event; 64] = unsafe { zeroed() };
        let size = unsafe { libc::read(file.as_raw_fd(), buffer.as_mut_ptr().cast(), size_of_val(&buffer)) };
        if size < 0 {
            let error = Error::last_os_error();
            return if error.kind() == io::ErrorKind::WouldBlock { Ok(all) } else { Err(error) };
        }
        let count = size as usize / size_of::<libc::input_event>();
        all.extend(buffer[..count].iter().map(|e| Event { kind: e.type_, code: e.code, value: e.value }));
        if count < buffer.len() { return Ok(all); }
    }
}

pub fn write(file: &File, events: &[Event]) {
    let raw: Vec<libc::input_event> = events.iter().map(|e| {
        let mut event: libc::input_event = unsafe { zeroed() };
        (event.type_, event.code, event.value) = (e.kind, e.code, e.value);
        event
    }).collect();
    unsafe { libc::write(file.as_raw_fd(), raw.as_ptr().cast(), size_of_val(&raw[..])) };
}
