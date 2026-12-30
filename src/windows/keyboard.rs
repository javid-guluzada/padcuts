//! Listens to the numpad. Windows asks this program about every key press before anyone gets it.

use crate::{files, keys::{self, PAD}};
use std::{
    cell::RefCell,
    io,
    process::Command,
    sync::{OnceLock, atomic::{AtomicU32, Ordering::Relaxed}, mpsc::{Sender, channel}},
    thread,
    time::Duration,
};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::{GetCurrentProcess, GetCurrentThread, HIGH_PRIORITY_CLASS, SetPriorityClass, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL}},
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, VK_CONTROL, VK_DECIMAL, VK_LWIN, VK_MENU, VK_NUMLOCK, VK_NUMPAD0, VK_NUMPAD9, VK_RWIN, VK_SHIFT},
        WindowsAndMessaging::{CallNextHookEx, GetMessageW, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_UP, MSG, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_TIMER},
    },
};

enum Event { Files, Pressed(usize), Broken(String) }

static WANTED: AtomicU32 = AtomicU32::new(0); // the keys that are set, one bit for each in PAD
static EVENTS: OnceLock<Sender<Event>> = OnceLock::new();
thread_local! { static HELD: RefCell<Held> = RefCell::default(); }

/// Returns when the shortcuts are turned off. `report` gets what is wrong.
pub fn listen(report: impl Fn(&str)) -> io::Result<()> {
    let own = std::env::current_exe()?;
    let (send, events) = channel();
    let to_us = send.clone();
    let _watcher = files::watch(move || { let _ = to_us.send(Event::Files); }).map_err(io::Error::other)?;
    let _ = EVENTS.set(send);
    thread::spawn(hook);
    while files::is_on() {
        WANTED.store(keys::load().0.iter().enumerate().map(|(index, item)| (item.is_some() as u32) << index).sum(), Relaxed);
        match events.recv() {
            Ok(Event::Files) => thread::sleep(Duration::from_millis(30)), // one change can be reported several times
            Ok(Event::Pressed(index)) => { let _ = Command::new(&own).args(["run", PAD[index].name]).spawn(); }
            Ok(Event::Broken(why)) => report(&format!("Your shortcuts are off: {why}")),
            Err(_) => break,
        }
    }
    Ok(())
}

pub fn numlock() -> Option<bool> { Some(unsafe { GetKeyState(VK_NUMLOCK.0.into()) } & 1 == 1) }

/// Runs on a thread of its own that does nothing else, because Windows waits for its answer with every key.
fn hook() {
    let set = || unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), GetModuleHandleW(None).ok().map(Into::into), 0) };
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let mut current: Option<HHOOK> = set().inspect_err(|e| send(Event::Broken(e.message()))).ok();
        SetTimer(None, 0, 30_000, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            if message.message != WM_TIMER { continue; }
            // Windows silently stops asking if an answer once came too late. So this is done again now and then.
            if let Ok(new) = set() && let Some(old) = current.replace(new) { let _ = UnhookWindowsHookEx(old); }
        }
    }
}
fn send(event: Event) { if let Some(events) = EVENTS.get() { let _ = events.send(event); } }

unsafe extern "system" fn on_key(code: i32, message: WPARAM, about: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let key = unsafe { &*(about.0 as *const KBDLLHOOKSTRUCT) };
        if let Some(index) = on_numpad(key.scanCode, key.flags.contains(LLKHF_EXTENDED)) {
            let is_ours = || WANTED.load(Relaxed) >> index & 1 == 1 && is_free(key.vkCode);
            let (ours, first) = HELD.with_borrow_mut(|held| held.event(index, !key.flags.contains(LLKHF_UP), key.time, is_ours));
            if ours && first { send(Event::Pressed(index)); }
            if ours { return LRESULT(1); } // nobody else gets it
        }
    }
    unsafe { CallNextHookEx(None, code, message, about) }
}

/// Whether the numpad does nothing else now: NumLock is off, and Ctrl, Shift, Alt and the Windows keys are not held.
fn is_free(key: u32) -> bool {
    let types = (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&(key as u16)) || key == VK_DECIMAL.0.into();
    !types && numlock() == Some(false) && ![VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|k| unsafe { GetAsyncKeyState(k.0.into()) } < 0)
}

/// The place of a key in PAD. The codes belong to the keys themselves, so the keyboard layout does not matter. The keys
/// with arrows next to the numpad have the same codes, but are "extended".
fn on_numpad(code: u32, extended: bool) -> Option<usize> {
    let name = match (code, extended) {
        (0x35, true) => "divide", (0x37, false) => "multiply", (0x4a, false) => "minus", (0x4e, false) => "plus", (0x1c, true) => "enter",
        (0x47, false) => "7", (0x48, false) => "8", (0x49, false) => "9",
        (0x4b, false) => "4", (0x4c, false) => "5", (0x4d, false) => "6",
        (0x4f, false) => "1", (0x50, false) => "2", (0x51, false) => "3",
        (0x52, false) => "0", (0x53, false) => "dot",
        _ => return None,
    };
    PAD.iter().position(|k| k.name == name)
}

/// The keys that are down. One that went down for us stays ours until it is up, also if NumLock is pressed in between.
#[derive(Default)]
struct Held { ours: u32, others: u32, seen: [u32; 16] }

impl Held {
    /// Says whether the key is ours, and whether it was just pressed. It is not when it is held and repeats.
    fn event(&mut self, index: usize, down: bool, time: u32, is_ours: impl FnOnce() -> bool) -> (bool, bool) {
        let bit = 1 << index;
        // While another program with more rights is in front, we are not told that a key goes up.
        if time.wrapping_sub(self.seen[index]) > 2500 { self.ours &= !bit; self.others &= !bit; }
        self.seen[index] = time;
        let first = down && (self.ours | self.others) & bit == 0;
        if first { if is_ours() { self.ours |= bit; } else { self.others |= bit; } }
        let ours = self.ours & bit != 0;
        if !down { self.ours &= !bit; self.others &= !bit; }
        (ours, first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_keys_of_the_numpad_are_known() {
        let mut found: Vec<usize> = (0..256).flat_map(|code| [on_numpad(code, false), on_numpad(code, true)]).flatten().collect();
        found.sort();
        assert_eq!(found, (0..16).collect::<Vec<_>>());
    }

    #[test]
    fn a_key_stays_ours_until_it_is_up() {
        let mut held = Held::default();
        assert_eq!(held.event(3, true, 1000, || true), (true, true));
        assert_eq!(held.event(3, true, 1500, || false), (true, false)); // repeats, with NumLock on by now
        assert_eq!(held.event(4, true, 1510, || false), (false, true));
        assert_eq!(held.event(4, true, 2010, || true), (false, false));
        assert_eq!(held.event(3, false, 2020, || false), (true, false));
        assert_eq!(held.event(4, false, 2030, || true), (false, false));
        assert_eq!(held.event(4, true, 2040, || true), (true, true));
        assert_eq!(held.event(4, true, 9000, || true), (true, true)); // it went up without us
    }
}
