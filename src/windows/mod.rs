//! What is different on Windows.

mod apps;
mod keyboard;
mod start;

pub use apps::{apps, icon};
pub use keyboard::{listen, numlock};
pub use start::{open_page, start};

use crate::files::{from_env, home, own};
use std::{io, path::{Path, PathBuf}, process::Command};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, POINT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
        System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW},
        UI::{HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI}, WindowsAndMessaging::{GetCursorPos, MB_ICONWARNING, MB_SETFOREGROUND, MessageBoxW}},
    },
    core::{HSTRING, w},
};

/// What the empty field for a script shows.
pub const EXAMPLE: &str = r"C:\Scripts\backup.ps1";

pub fn settings_folder() -> PathBuf { from_env("APPDATA").unwrap_or_else(|| home().join("AppData/Roaming")) }
pub fn state_folder() -> PathBuf { from_env("LOCALAPPDATA").unwrap_or_else(|| home().join("AppData/Local")) }

pub fn cache_folder() -> PathBuf { state_folder() }

/// Whether the installer put this program here. It leaves its own remover next to it.
pub fn can_install() -> bool { own().with_file_name("unins000.exe").exists() }
/// Starts the installer. It ends this program, and opens the window again when it is done.
pub fn install(file: &Path) -> Result<(), String> { Command::new(file).args(["/SILENT", "/window=yes"]).spawn().map(drop).map_err(|e| e.to_string()) }
/// Windows does not let anyone replace a program while it runs.
pub fn updated() -> bool { false }

/// Shows a message, and waits until it is closed.
pub fn tell(title: &str, text: &str) { unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_ICONWARNING | MB_SETFOREGROUND); } }

/// Where a window of this size is in the middle of the screen with the mouse. Windows itself may put a part of it outside.
pub fn middle(width: i32, height: i32) -> Option<(i32, i32)> {
    let (mut mouse, mut dpi) = (POINT::default(), 0);
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetCursorPos(&mut mouse);
        let monitor = MonitorFromPoint(mouse, MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut screen).ok().ok()?;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut 0).ok()?;
    }
    let start = |from: i32, to: i32, size: i32| from + (to - from - size * dpi as i32 / 96).max(0) / 2;
    let free = screen.rcWork; // without the taskbar
    Some((start(free.left, free.right, width), start(free.top, free.bottom, height)))
}

/// Starts the shortcuts at login, or no longer.
pub fn autostart(on: bool) -> io::Result<()> {
    let (key, name) = (w!(r"Software\Microsoft\Windows\CurrentVersion\Run"), w!("PadCuts"));
    let result = if on {
        let line: Vec<u16> = format!("\"{}\" background\0", own().display()).encode_utf16().collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(line.as_ptr().cast()), size_of_val(&line[..]) as u32) }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) }
    };
    if result == ERROR_SUCCESS || !on && result == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(io::Error::from_raw_os_error(result.0 as i32)) }
}

/// Only some desktops on Linux need these.
pub fn login_line() -> Option<(&'static str, String)> { None }
pub fn colours() -> Option<String> { None }
pub fn can_choose_file() -> bool { true }
