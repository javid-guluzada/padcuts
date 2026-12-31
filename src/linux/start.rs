//! Starts what a key is set to.

use super::{desktop::{call, own_group}, entries, program, search_path};
use crate::{files::home, keys::{Item, Kind}};
use std::{ffi::OsString, fs, io::{BufRead, BufReader, ErrorKind}, path::Path, process::{Command, Stdio}};
use zbus::zvariant::Value;

pub fn start(item: &Item) -> Result<(), String> {
    own_group();
    let _ = std::env::set_current_dir(home());
    if item.kind == Kind::App { return app(&item.value); }
    let mut words = script(&item.value);
    if item.kind == Kind::Terminal { words = in_terminal(hold(words))?; }
    run(&words, item.kind == Kind::Script)
}

fn app(id: &str) -> Result<(), String> {
    let entry = entries::find(id).ok_or("Is the app still installed?")?;
    if entry.yes("DBusActivatable") { // it wants to be started like this, so that it opens only once
        let nothing = std::collections::HashMap::<&str, Value>::new();
        if call(false, id, &format!("/{}", id.replace('.', "/").replace('-', "_")), "org.freedesktop.Application", "Activate", &(nothing,)).is_some() { return Ok(()); }
    }
    let mut words: Vec<OsString> = entry.command().into_iter().map(Into::into).collect();
    if words.is_empty() { return Err("Its menu entry has no command.".into()); }
    if entry.yes("Terminal") { words = in_terminal(words)?; }
    if !entry.get("Path").is_empty() { let _ = std::env::set_current_dir(entry.get("Path")); }
    run(&words, false)
}

/// Opens a page in the browser.
pub fn open_page(address: &str) -> Result<(), String> { run(&["xdg-open".into(), address.into()], false) }

/// The command for a script file or a command line.
fn script(value: &str) -> Vec<OsString> {
    use std::os::unix::fs::PermissionsExt;
    let shell = || OsString::from(if program("bash").is_some() { "bash" } else { "sh" });
    let file = value.strip_prefix("~/").map_or_else(|| value.into(), |rest| home().join(rest));
    let Ok(about) = fs::metadata(home().join(&file)) else { return vec![shell(), "-c".into(), value.into()] };
    if !about.is_file() { return vec![shell(), "-c".into(), value.into()]; }
    let file = home().join(file);
    let mut first = String::new();
    let _ = fs::File::open(&file).and_then(|f| BufReader::new(f).read_line(&mut first)); // fails for programs, which are not text
    let named: Vec<OsString> = first.strip_prefix("#!").unwrap_or("").split_whitespace().map(Into::into).collect();
    let is_text = !first.is_empty() && !first.starts_with('\x7f');
    let with = if about.permissions().mode() & 0o111 != 0 && (!named.is_empty() || !is_text) { vec![] } // can be started as it is
        else if !named.is_empty() { named }
        else if file.extension().is_some_and(|e| e == "py") { vec!["python3".into()] }
        else { vec![shell()] };
    with.into_iter().chain([file.into()]).collect()
}

/// Around a command in a terminal: the window stays until a key is pressed, also after Ctrl+C.
fn hold(words: Vec<OsString>) -> Vec<OsString> {
    const WAIT: &str = r#"trap : INT; "$@"; code=$?; [ $code = 0 ] && end="Finished." || end="Ended with error $code."
        printf '\n%s Press any key to close this window.' "$end"; stty -icanon -echo; dd bs=1 count=1 > /dev/null 2>&1"#;
    ["sh", "-c", WAIT, "sh"].map(OsString::from).into_iter().chain(words).collect()
}

fn in_terminal(words: Vec<OsString>) -> Result<Vec<OsString>, String> {
    let own = std::env::var("TERMINAL").unwrap_or_default();
    let known = ["xdg-terminal-exec", "kitty", "alacritty", "foot", "ghostty", "wezterm", "konsole", "ptyxis", "gnome-terminal", "kgx", "xfce4-terminal", "cosmic-term", "mate-terminal", "lxterminal", "qterminal", "terminator", "tilix", "deepin-terminal", "st", "urxvt", "x-terminal-emulator", "xterm"];
    let terminal = std::iter::once(own.as_str()).chain(known).find(|t| !t.is_empty() && program(t).is_some())
        .ok_or("No known terminal is installed. Set TERMINAL to the command of yours.")?;
    let how: &[&str] = match terminal.rsplit('/').next().unwrap_or("") {
        "kitty" | "foot" | "xdg-terminal-exec" => &[],
        "wezterm" => &["start", "--"],
        "gnome-terminal" | "ptyxis" | "kgx" | "cosmic-term" => &["--"],
        "xfce4-terminal" | "mate-terminal" | "terminator" => &["-x"],
        _ => &["-e"],
    };
    Ok(std::iter::once(terminal).chain(how.iter().copied()).map(OsString::from).chain(words).collect())
}

/// Starts a command. With `wait`, it stays until the command ends, to tell if something in it was not found.
fn run(words: &[OsString], wait: bool) -> Result<(), String> {
    let name = words[0].to_string_lossy();
    let mut command = Command::new(program(&name).ok_or_else(|| if Path::new(&*name).exists() { format!("{name} may not be run.") } else { format!("{name} was not found.") })?);
    command.args(&words[1..]).env("PATH", search_path()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(if wait { Stdio::piped() } else { Stdio::null() });
    let mut child = command.spawn().map_err(|error| match error.kind() { ErrorKind::PermissionDenied => format!("{name} may not be run."), ErrorKind::NotFound => format!("{name} was not found."), _ => format!("{name}: {error}") })?;
    let Some(errors) = child.stderr.take() else { return Ok(()) };
    let mut last = String::new();
    for line in BufReader::new(errors).split(b'\n').map_while(Result::ok) { if !line.is_empty() { last = String::from_utf8_lossy(&line[..line.len().min(500)]).into_owned(); } }
    match child.wait().ok().and_then(|end| end.code()) {
        Some(126 | 127) => Err(last), // could not be started, or was not found
        _ => Ok(()),
    }
}
