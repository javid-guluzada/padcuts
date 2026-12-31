//! What is different on Linux.

mod background;
mod desktop;
mod entries;
mod icons;
mod start;

pub use background::listen;
pub use desktop::{autostart, can_choose_file, colours, login_line, numlock, tell};
pub use entries::apps;
pub use icons::icon;
pub use start::{open_page, start};

use crate::files::{from_env, home, own};
use std::{os::unix::fs::MetadataExt, path::{Path, PathBuf}, sync::OnceLock};

/// What the empty field for a script shows.
pub const EXAMPLE: &str = "~/scripts/backup.sh";

pub fn settings_folder() -> PathBuf { from_env("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config")) }
pub fn state_folder() -> PathBuf { from_env("XDG_RUNTIME_DIR").or_else(|| from_env("XDG_CACHE_HOME")).unwrap_or_else(|| home().join(".cache")) }

pub fn cache_folder() -> PathBuf { from_env("XDG_CACHE_HOME").unwrap_or_else(|| home().join(".cache")) }

/// Packages are installed with the tools of the system, not from the window.
pub fn can_install() -> bool { false }
pub fn install(_file: &Path) -> Result<(), String> { Err("this system installs packages".into()) }

/// Whether another program is in the place of this one since the first time that this was asked.
pub fn updated() -> bool {
    static FIRST: OnceLock<Option<(u64, u64)>> = OnceLock::new();
    let now = own().metadata().ok().map(|m| (m.dev(), m.ino()));
    now != *FIRST.get_or_init(|| now)
}

/// Where to put the window. The desktops here choose that well by themselves.
pub fn middle(_width: i32, _height: i32) -> Option<(i32, i32)> { None }

/// Finds a program the way a terminal does, also in ~/.local/bin.
fn program(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let runs = |p: &PathBuf| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    if name.contains('/') { return Some(PathBuf::from(name)).filter(runs); }
    std::env::split_paths(&search_path()).map(|folder| folder.join(name)).find(runs)
}
fn search_path() -> std::ffi::OsString {
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into());
    let own = home().join(".local/bin");
    if std::env::split_paths(&path).any(|p| p == own) { return path; }
    std::env::join_paths(std::iter::once(own).chain(std::env::split_paths(&path))).unwrap_or(path)
}

/// The desktops that this session says it is, such as "ubuntu" and "GNOME".
fn desktops() -> Vec<String> { std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').filter(|d| !d.is_empty()).map(String::from).collect() }
