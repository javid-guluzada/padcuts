//! Presses numpad keys as a keyboard would, and looks at what the program does. Only on Windows, because on Linux this
//! needs other rights: see catcher/tests and packaging/linux/test-keys.py.
#![cfg(windows)]

use std::{fs, path::Path, process::{Child, Command}, thread::sleep, time::{Duration, Instant}};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, SendInput, VK_HOME, VK_NUMLOCK, VK_NUMPAD7,
};

// Where the keys are on the keyboard, and whether they are the "extended" ones
const NUMLOCK: (u16, bool) = (0x45, false);
const CTRL: (u16, bool) = (0x1d, false);
const SEVEN: (u16, bool) = (0x47, false);
const HOME: (u16, bool) = (0x47, true); // next to the numpad
const ENTER: (u16, bool) = (0x1c, true);

fn send((code, extended): (u16, bool), up: bool) {
    let flags = KEYEVENTF_SCANCODE | if extended { KEYEVENTF_EXTENDEDKEY } else { Default::default() } | if up { KEYEVENTF_KEYUP } else { Default::default() };
    let input = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: code, dwFlags: flags, ..Default::default() } } };
    assert_eq!(unsafe { SendInput(&[input], size_of::<INPUT>() as i32) }, 1);
    sleep(Duration::from_millis(30));
}
fn tap(key: (u16, bool)) { send(key, false); send(key, true); }
fn numlock() -> bool { unsafe { GetKeyState(VK_NUMLOCK.0.into()) & 1 == 1 } }
fn is_down(key: i32) -> bool { unsafe { GetAsyncKeyState(key) < 0 } }

struct Program(Child);
impl Drop for Program { fn drop(&mut self) { let _ = self.0.kill(); } }

/// What was run so far.
fn marks(folder: &Path) -> String { fs::read_to_string(folder.join("marks.txt")).unwrap_or_default().replace("\r\n", " ") }
fn wait_for(folder: &Path, wanted: &str) {
    let start = Instant::now();
    while marks(folder) != wanted && start.elapsed() < Duration::from_secs(8) { sleep(Duration::from_millis(50)); }
    assert_eq!(marks(folder), wanted);
}

#[test]
fn numpad_keys_run_what_they_are_set_to() {
    let folder = std::env::temp_dir().join("padcuts-test");
    let _ = fs::remove_dir_all(&folder);
    let settings = folder.join("padcuts");
    fs::create_dir_all(&settings).unwrap();
    let line = |name: &str, says: &str| format!("{name}\tscript\techo {says}>>\"{}\"\t{says}\n", folder.join("marks.txt").display());
    fs::write(settings.join("keys.tsv"), line("7", "seven") + &line("enter", "enter")).unwrap();
    let mut program = Program(Command::new(env!("CARGO_BIN_EXE_padcuts")).arg("background").env("APPDATA", &folder).env("LOCALAPPDATA", &folder).spawn().unwrap());
    sleep(Duration::from_millis(1500));

    if numlock() { tap(NUMLOCK); }
    assert!(!numlock());
    send(SEVEN, false);
    assert!(!is_down(VK_HOME.0.into()) && !is_down(VK_NUMPAD7.0.into()), "other programs do not get the key");
    for _ in 0..5 { send(SEVEN, false); } // it repeats while it is held
    send(SEVEN, true);
    wait_for(&folder, "seven ");
    tap(ENTER);
    wait_for(&folder, "seven enter ");

    tap(HOME);
    send(CTRL, false); tap(SEVEN); send(CTRL, true);
    tap(NUMLOCK);
    assert!(numlock());
    send(SEVEN, false);
    assert!(is_down(VK_HOME.0.into()) || is_down(VK_NUMPAD7.0.into()), "with NumLock on, others get the key");
    send(SEVEN, true);
    tap(ENTER);
    sleep(Duration::from_millis(1500));
    wait_for(&folder, "seven enter "); // nothing more

    fs::write(settings.join("keys.tsv"), line("8", "eight")).unwrap();
    sleep(Duration::from_millis(500));
    tap(NUMLOCK);
    tap(SEVEN); tap((0x48, false));
    wait_for(&folder, "seven enter eight ");

    fs::write(settings.join("off"), "").unwrap();
    let start = Instant::now();
    while program.0.try_wait().unwrap().is_none() { assert!(start.elapsed() < Duration::from_secs(5), "it ends when it is turned off"); sleep(Duration::from_millis(50)); }
    let _ = fs::remove_dir_all(&folder);
}
