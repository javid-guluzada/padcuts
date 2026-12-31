//! The program's own files. In the settings folder: keys.tsv, "off" while the shortcuts are turned off, and "no-updates"
//! while the window does not look for updates. In the state folder, for as long as the PC is on: who is running, and why
//! the shortcuts do not work.

use crate::system;
use notify::{RecursiveMode, Watcher};
use std::{fs::{self, File, TryLockError}, io::{self, Write}, path::{Path, PathBuf}, sync::LazyLock};

pub fn home() -> PathBuf { std::env::home_dir().unwrap_or_default() }

/// This program. Asked for once, because on Linux the answer changes when an update replaces it.
pub fn own() -> &'static Path {
    static OWN: LazyLock<PathBuf> = LazyLock::new(|| std::env::current_exe().unwrap_or_default());
    &OWN
}

/// A folder from the environment, if that has it.
pub fn from_env(name: &str) -> Option<PathBuf> { std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute()) }

pub fn settings() -> PathBuf { system::settings_folder().join("padcuts") }
fn state() -> PathBuf { system::state_folder().join("padcuts") }

/// Replaces a file in one go, so that nobody ever sees half of it. If the file is a link, the file it points to changes.
pub fn save(path: &Path, text: &str) -> io::Result<()> {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    if fs::read_to_string(&path).is_ok_and(|old| old == text) { return Ok(()); }
    if let Some(folder) = path.parent() { fs::create_dir_all(folder)?; }
    let new = path.with_extension("new");
    let mut file = File::create(&new)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    if let Ok(old) = fs::metadata(&path) { let _ = fs::set_permissions(&new, old.permissions()); }
    fs::rename(&new, &path).inspect_err(|_| { let _ = fs::remove_file(&new); })
}

/// Whether the shortcuts are turned on. They are, until someone turns them off.
pub fn is_on() -> bool { !settings().join("off").exists() }
pub fn turn(on: bool) -> io::Result<()> { switch("off", on, "The shortcuts are turned off in the PadCuts window.\n") }

/// Something is off while its file is there.
fn switch(name: &str, on: bool, text: &str) -> io::Result<()> {
    if on { fs::remove_file(settings().join(name)).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) }) }
    else { save(&settings().join(name), text) }
}

/// Whether the window looks for updates. It does, until someone turns that off.
pub fn looks_for_updates() -> bool { !settings().join("no-updates").exists() }
pub fn look_for_updates(on: bool) -> io::Result<()> { switch("no-updates", on, "The window does not look for updates.\n") }

/// Says when something in the settings folder changes, for as long as the result is kept.
pub fn watch(changed: impl Fn() + Send + 'static) -> notify::Result<impl Watcher> {
    fs::create_dir_all(settings())?;
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| if event.is_ok_and(|e| !e.kind.is_access()) { changed(); })?;
    watcher.watch(&settings(), RecursiveMode::NonRecursive)?;
    #[cfg(target_os = "linux")]
    let _ = watcher.watch(own(), RecursiveMode::NonRecursive); // changes with an update
    // The file itself may be somewhere else, among someone's dotfiles.
    if let Some(folder) = fs::canonicalize(crate::keys::path()).ok().as_deref().and_then(Path::parent) { let _ = watcher.watch(folder, RecursiveMode::NonRecursive); }
    Ok(watcher)
}

/// The window shows the line for the desktop's config until it was copied once.
pub fn may_show_line() -> bool { !settings().join("line-copied").exists() }
pub fn do_not_show_line_again() { let _ = save(&settings().join("line-copied"), "The line for the config of the desktop was copied, so the window no longer shows it.\n"); }

/// Only one can have a lock. It is free again when that one ends, however it ends.
pub fn lock(name: &str) -> Option<File> {
    fs::create_dir_all(state()).ok()?;
    let file = File::options().create(true).truncate(false).write(true).open(state().join(format!("{name}.lock"))).ok()?;
    match file.try_lock() { Ok(()) => Some(file), Err(TryLockError::WouldBlock) => None, Err(TryLockError::Error(_)) => Some(file) }
}

/// How the background program is doing.
pub struct Status { pub problem: String, pub by_window: bool }
pub fn set_status(problem: &str, by_window: bool) { let _ = save(&state().join("status"), &format!("{by_window}\n{problem}")); }
/// Nothing if it does not run.
pub fn status() -> Option<Status> {
    if lock("background").is_some() { return None; }
    let text = fs::read_to_string(state().join("status")).unwrap_or_default();
    let (by, problem) = text.split_once('\n').unwrap_or_default();
    Some(Status { problem: problem.into(), by_window: by == "true" })
}

/// The window that was opened last. The others close.
pub fn set_newest_window(id: &str) { let _ = save(&state().join("window"), id); }
pub fn newest_window() -> Option<String> { fs::read_to_string(state().join("window")).ok() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_keeps_links_and_leaves_nothing_behind() {
        let folder = std::env::temp_dir().join(format!("padcuts-test-{}", std::process::id()));
        let file = folder.join("deep/keys.tsv");
        save(&file, "one").unwrap();
        save(&file, "two").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "two");
        #[cfg(unix)] {
            let link = folder.join("link.tsv");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            save(&link, "three").unwrap();
            assert!(link.is_symlink());
            assert_eq!(fs::read_to_string(&file).unwrap(), "three");
        }
        assert_eq!(fs::read_dir(folder.join("deep")).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
