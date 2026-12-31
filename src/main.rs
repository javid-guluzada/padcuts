//! PadCuts: while NumLock is off, the keys of the numpad open apps and run scripts.
//!
//! padcuts              opens the window where the keys are chosen
//! padcuts background   listens to the numpad; the window and the desktop start this
//! padcuts run KEY      starts what a key is set to
#![cfg_attr(windows, windows_subsystem = "windows")] // no console next to the window

mod apps;
mod files;
mod keys;
mod swipe;
mod update;
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod system;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod system;
mod window;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut words = std::env::args().skip(1);
    let result = match (words.next().as_deref(), words.next().as_deref()) {
        (None, _) => {
            // Without this, the window would just be gone.
            std::panic::set_hook(Box::new(|why| { let why = why.to_string(); let _ = std::thread::spawn(move || system::tell("PadCuts stopped working", &why)).join(); }));
            window::open().map_err(|e| e.to_string()).inspect_err(|why| system::tell("PadCuts did not start", why))
        }
        (Some("background"), by) => background(by == Some("window")),
        (Some("run"), Some(key)) => run(key),
        (Some("--version"), _) => { println!("padcuts {}", env!("CARGO_PKG_VERSION")); Ok(()) }
        _ => Err("Use: padcuts, or: padcuts background, or: padcuts run KEY".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => { eprintln!("{why}"); ExitCode::FAILURE }
    }
}

/// Listens to the numpad until the shortcuts are turned off.
fn background(by_window: bool) -> Result<(), String> {
    if !files::is_on() { return Ok(()); }
    let Some(_lock) = files::lock("background") else { return Ok(()) }; // it runs already
    files::set_status("", by_window);
    system::listen(|problem| files::set_status(problem, by_window)).map_err(|e| e.to_string())
}

fn run(name: &str) -> Result<(), String> {
    let index = keys::PAD.iter().position(|k| k.name == name).ok_or_else(|| format!("There is no key {name}."))?;
    let Some(item) = keys::load().0[index].take() else { return Ok(()) };
    system::start(&item).inspect_err(|why| system::tell(&format!("{} did not start", item.label), why))
}
