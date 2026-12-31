//! Listens to the numpad. Reading the keyboard is left to padcuts-keys (the folder catcher), which is installed
//! with the right to do that. This part tells it which keys to take and starts things when they are pressed.

use super::{desktop::{is_locked, numlocks}, updated};
use crate::{files, keys};
use std::{
    io::{self, BufRead, BufReader, Write},
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{Sender, channel},
    thread,
    time::{Duration, Instant},
};

enum Event { Files, Said(u32, String), Ended(u32) }

/// Returns when the shortcuts are turned off. `report` gets what is wrong, or nothing.
pub fn listen(report: impl Fn(&str)) -> io::Result<()> {
    let (send, events) = channel();
    let to_us = send.clone();
    let _watcher = files::watch(move || { let _ = to_us.send(Event::Files); }).map_err(io::Error::other)?;
    let (mut catcher, mut number, mut asked) = (None::<Child>, 0, String::new());
    let (mut pause, mut again) = (1, None::<Instant>); // seconds until it is started again after it ended
    let (mut update, mut stays) = (None::<Instant>, false); // since when there is another program in the place of this one
    updated();
    while files::is_on() {
        let names = keys::load().names();
        let line = if names.is_empty() { String::new() } else { format!("{} {}\n", numlocks(), names.join(" ")) };
        if line.is_empty() { stop(&mut catcher); asked.clear(); again = None; report(""); }
        else if catcher.is_none() && again.is_none_or(|t| t <= Instant::now()) {
            number += 1;
            match start(number, send.clone()) {
                Ok(child) => { (catcher, again) = (Some(child), None); asked.clear(); }
                Err(problem) => { report(&problem); (again, pause) = (Some(Instant::now() + Duration::from_secs(pause)), (pause * 2).min(60)); }
            }
        }
        if asked != line && let Some(to) = catcher.as_mut().and_then(|c| c.stdin.as_mut()) && to.write_all(line.as_bytes()).is_ok() { asked = line; }

        if !stays && updated() {
            let since = update.get_or_insert_with(Instant::now).elapsed().as_secs();
            // The files come first and the right to read keyboards comes last.
            if since >= if may_read_keyboards() { 2 } else { 60 } {
                stop(&mut catcher);
                let error = Command::new(files::own()).args(std::env::args_os().skip(1)).exec(); // the new version goes on from here
                eprintln!("The new version did not start: {error}");
                (stays, update) = (true, None);
                continue;
            }
        } else { update = None; }

        let next = [again, update.map(|_| Instant::now() + Duration::from_secs(1))].into_iter().flatten().min();
        let event = match next { Some(t) => events.recv_timeout(t.saturating_duration_since(Instant::now())).ok(), None => events.recv().ok() };
        match event {
            Some(Event::Files) => { thread::sleep(Duration::from_millis(30)); (again, pause) = (None, 1); } // one change can be reported several times
            Some(Event::Said(from, said)) if from == number => match said.split_once(' ') {
                Some(("key", name)) => if !is_locked() && let Ok(mut child) = Command::new(files::own()).args(["run", name]).stdin(Stdio::null()).spawn() { thread::spawn(move || child.wait()); },
                Some(("keyboards", count)) => { pause = 1; report(if count == "0" { "Your shortcuts are off: no keyboard with a numpad is plugged in." } else { "" }); }
                Some(("error", why)) => report(&explain(why)),
                _ => {}
            },
            Some(Event::Ended(from)) if from == number => { stop(&mut catcher); (again, pause) = (Some(Instant::now() + Duration::from_secs(pause)), (pause * 2).min(60)); }
            _ => {}
        }
    }
    stop(&mut catcher);
    Ok(())
}

/// It ends when its input does, and gives the keyboards back.
fn stop(catcher: &mut Option<Child>) { if let Some(mut child) = catcher.take() { drop(child.stdin.take()); let _ = child.wait(); } }

fn start(number: u32, send: Sender<Event>) -> Result<Child, String> {
    let file = place().ok_or("Your shortcuts are off: a part of the program is missing. Install it again.")?;
    let mut child = Command::new(file).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| explain(&e.to_string()))?;
    let said = BufReader::new(child.stdout.take().unwrap());
    thread::spawn(move || {
        for line in said.lines().map_while(Result::ok) { if send.send(Event::Said(number, line)).is_err() { return; } }
        let _ = send.send(Event::Ended(number));
    });
    Ok(child)
}

/// Next to this program, or where packages put it.
fn place() -> Option<PathBuf> {
    const NAME: &str = "padcuts-keys";
    let folder = files::own().parent()?.canonicalize().ok()?;
    let places = [std::env::var_os("PADCUTS_KEYS").map(PathBuf::from), Some(folder.join("../lib/padcuts").join(NAME)), Some(folder.join(NAME))];
    places.into_iter().flatten().find(|p| p.is_file())
}

/// After an update, the package gives it that right again.
fn may_read_keyboards() -> bool { place().and_then(|p| p.metadata().ok()).is_some_and(|m| m.permissions().mode() & 0o2000 != 0) }

fn explain(why: &str) -> String {
    if why.contains("ermission denied") { "Your shortcuts are off: this program may not read the keyboard. Install it again.".into() }
    else if why.contains("/dev/uinput") { "Your shortcuts are off: a part of Linux is missing (uinput). Restart the PC after an update.".into() }
    else { format!("Your shortcuts are off: {why}") }
}
