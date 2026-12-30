//! Talks to the desktop: over D-Bus, where every desktop answers, and in its own way where it does not.

use super::{desktops, program, settings_folder};
use crate::files::{self, from_env, home};
use std::{fs, io::{Read, Write}, os::unix::net::UnixStream, path::Path, sync::OnceLock, time::Duration};
use zbus::{Message, blocking::{Connection, connection::Builder}, zvariant::{DynamicType, OwnedValue, Value}};

/// Calls something on the system's or the user's bus. Nothing if it is not there or does not answer.
pub fn call<B: zbus::export::serde::Serialize + DynamicType>(system: bool, to: &str, path: &str, interface: &str, method: &str, body: &B) -> Option<Message> {
    static BUSES: [OnceLock<Option<Connection>>; 2] = [OnceLock::new(), OnceLock::new()];
    let connect = || (if system { Builder::system() } else { Builder::session() }).ok()?.method_timeout(Duration::from_secs(3)).build().ok();
    BUSES[system as usize].get_or_init(connect).as_ref()?.call_method(Some(to), path, Some(interface), method, body).ok()
}
fn is_true(answer: Option<Message>) -> bool {
    answer.is_some_and(|a| a.body().deserialize::<bool>().is_ok_and(|yes| yes) || a.body().deserialize::<OwnedValue>().is_ok_and(|v| bool::try_from(v) == Ok(true)))
}

/// Shows a notification.
pub fn tell(title: &str, text: &str) {
    let nothing = std::collections::HashMap::<&str, Value>::new();
    let shown = call(false, "org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify",
        &("PadCuts", 0u32, "padcuts", title, text, Vec::<&str>::new(), nothing, -1i32));
    if shown.is_none() { eprintln!("{title}: {text}"); }
}

fn hyprland(question: &str) -> Option<String> {
    let id = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let folder = from_env("XDG_RUNTIME_DIR").map(|f| f.join("hypr")).filter(|f| f.is_dir()).unwrap_or_else(|| "/tmp/hypr".into());
    let mut socket = UnixStream::connect(folder.join(id).join(".socket.sock")).ok()?;
    socket.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    socket.write_all(question.as_bytes()).ok()?;
    let mut answer = String::new();
    socket.read_to_string(&mut answer).ok()?;
    Some(answer)
}

/// Whether each keyboard has its own NumLock here or all share one, as padcuts-keys wants to know it.
pub fn numlocks() -> &'static str {
    let has = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let shares = ["GNOME", "KDE", "COSMIC", "niri", "X-Cinnamon", "Pantheon"];
    if has("HYPRLAND_INSTANCE_SIGNATURE") { "own-numlock" }
    else if has("DISPLAY") && !has("WAYLAND_DISPLAY") || desktops().iter().any(|d| shares.iter().any(|s| d.eq_ignore_ascii_case(s))) { "shared-numlock" }
    else { "" }
}

/// Whether the screen is locked, or another user or a text console has it. Then nothing may start.
pub fn is_locked() -> bool {
    let session = |property: &str| call(true, "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.DBus.Properties", "Get", &("org.freedesktop.login1.Session", property));
    if session("Active").is_some_and(|a| a.body().deserialize::<OwnedValue>().is_ok_and(|v| bool::try_from(v) == Ok(false))) || is_true(session("LockedHint")) { return true; }
    if let Some(answer) = hyprland("locked") { return answer.contains("true"); }
    if [("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver"), ("org.freedesktop.ScreenSaver", "/ScreenSaver"), ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"), ("org.cinnamon.ScreenSaver", "/org/cinnamon/ScreenSaver"), ("org.mate.ScreenSaver", "/org/mate/ScreenSaver"), ("org.xfce.ScreenSaver", "/org/xfce/ScreenSaver")]
        .iter().any(|(name, path)| has_owner(name) && is_true(call(false, name, path, name, "GetActive", &()))) { return true; }
    let lockers = ["swaylock", "waylock", "gtklock", "hyprlock", "i3lock", "xlock", "slock", "xsecurelock", "xtrlock"];
    fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|p| fs::read_to_string(p.path().join("comm")).ok()).any(|name| lockers.contains(&name.trim()))
}
/// Asking a program that does not run could start it.
fn has_owner(name: &str) -> bool { is_true(call(false, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner", &(name,))) }

/// Whether NumLock is on, as the lamps of the keyboards show it.
pub fn numlock() -> Option<bool> {
    let lamps = fs::read_dir("/sys/class/leds").ok()?.flatten().filter(|l| l.file_name().to_string_lossy().ends_with("::numlock"));
    let on: Vec<bool> = lamps.filter_map(|l| fs::read_to_string(l.path().join("brightness")).ok()).map(|b| b.trim() != "0").collect();
    if on.is_empty() { None } else { Some(on.iter().all(|on| *on)) }
}

/// Whether there is a window to choose files. Desktops bring one, but those that are put together by hand may have none.
pub fn can_choose_file() -> bool {
    program("zenity").is_some() || call(false, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.DBus.Properties", "Get", &("org.freedesktop.portal.FileChooser", "version")).is_some()
}

/// Starts the shortcuts at login, or no longer.
pub fn autostart(on: bool) -> std::io::Result<()> {
    let file = settings_folder().join("autostart/padcuts.desktop");
    if !on { return if file.exists() { fs::remove_file(file) } else { Ok(()) }; }
    let own = own_command();
    let quoted = own.replace('\\', r"\\\\").replace('"', r#"\\""#).replace('`', r"\\`").replace('$', r"\\$").replace('%', "%%");
    files::save(&file, &format!("[Desktop Entry]\nType=Application\nName=PadCuts\nComment=Listens to the numpad while NumLock is off\nExec=\"{quoted}\" background\nTryExec={own}\nIcon=padcuts\n"))
}
/// This program, as short as possible.
fn own_command() -> String {
    let own = std::env::current_exe().unwrap_or_default();
    if program("padcuts").and_then(|p| p.canonicalize().ok()) == own.canonicalize().ok() { "padcuts".into() } else { own.to_string_lossy().into_owned() }
}

/// Desktops that start nothing by themselves: their name, and the line that their config needs.
pub fn login_line() -> Option<(&'static str, String)> {
    let is = |name: &str| desktops().iter().any(|d| d.eq_ignore_ascii_case(name));
    let own = own_command();
    let quoted = if own.contains(|c: char| !(c.is_ascii_alphanumeric() || "/._-+".contains(c))) { format!("'{}'", own.replace('\'', r"'\''")) } else { own.clone() };
    let line = if is("Hyprland") {
        let text = format!("{quoted} background");
        let lua = settings_folder().join("hypr/hyprland.lua").exists();
        ("Hyprland", if lua { format!("hl.on(\"hyprland.start\", function () hl.exec_cmd({text:?}) end)") } else { format!("exec-once = {text}") })
    } else if is("sway") { ("Sway", format!("exec {quoted} background")) }
    else if is("i3") { ("i3", format!("exec --no-startup-id {quoted} background")) }
    else if is("niri") { ("niri", format!("spawn-at-startup {own:?} \"background\"")) }
    else { return None };
    // Some of them are started in a way that does it after all.
    let unit = call(false, "org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager", "GetUnit", &("xdg-desktop-autostart.target",));
    if unit.is_some_and(|u| u.body().deserialize::<zbus::zvariant::OwnedObjectPath>().is_ok_and(|path| {
        let state = call(false, "org.freedesktop.systemd1", path.as_str(), "org.freedesktop.DBus.Properties", "Get", &("org.freedesktop.systemd1.Unit", "ActiveState"));
        state.is_some_and(|s| s.body().deserialize::<OwnedValue>().is_ok_and(|v| String::try_from(v).is_ok_and(|s| s == "active")))
    })) { return None; }
    Some(line)
}

/// Moves this process and what it starts out of the group of the program that started it, as desktops do with each app.
/// Otherwise systemd ends all apps when the shortcuts are turned off.
pub fn own_group() {
    let (id, name) = (std::process::id(), format!("app-numpad\\x2dshortcuts-{}.scope", std::process::id()));
    let settings = vec![("PIDs", Value::from(vec![id])), ("Slice", Value::from("app.slice")), ("CollectMode", Value::from("inactive-or-failed"))];
    let more = Vec::<(&str, Vec<(&str, Value)>)>::new();
    if !Path::new("/run/systemd/system").exists() || call(false, "org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager", "StartTransientUnit", &(&name, "fail", settings, more)).is_none() { return; }
    for _ in 0..50 { // it is done a moment later
        if fs::read_to_string("/proc/self/cgroup").is_ok_and(|g| g.contains(&name)) { return; }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The colours of the caelestia shell, as it saved them, if this is its desktop.
pub fn colours() -> Option<String> {
    fs::read_to_string(from_env("XDG_STATE_HOME").unwrap_or_else(|| home().join(".local/state")).join("caelestia/scheme.json")).ok()
}
