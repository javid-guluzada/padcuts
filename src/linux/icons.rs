//! Finds the pictures of apps in the icon theme of the desktop.
//! https://specifications.freedesktop.org/icon-theme-spec/latest/

use super::{desktop::call, entries::data_folders, settings_folder};
use crate::{apps::App, files::home};
use std::{cell::RefCell, collections::HashMap, fs, path::{Path, PathBuf}, rc::Rc, sync::OnceLock};
use zbus::zvariant::OwnedValue;

const FALLBACK: &str = "application-x-executable";
/// The theme that the desktop uses.
static NAME: OnceLock<String> = OnceLock::new();
/// Does what takes a moment the first time, while the apps are looked up: asks for the theme, and reads its folders.
pub fn prepare() { folders(28); }

/// One folder of a theme, for icons of one size.
#[derive(Debug, PartialEq)]
struct Folder { path: String, away: i32, apps: bool } // how far its size is from the one we want, and whether it is for apps

/// Reads an index.theme file: the folders, the best first, and the themes that this one builds on.
fn parse(text: &str, size: i32) -> (Vec<Folder>, Vec<String>) {
    let (mut sections, mut name) = (HashMap::<&str, HashMap<&str, &str>>::new(), "");
    for line in text.lines().map(str::trim) {
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) { name = section; }
        else if let Some((key, value)) = line.split_once('=') { sections.entry(name).or_default().insert(key.trim(), value.trim()); }
    }
    let list = |key| sections.get("Icon Theme").and_then(|s| s.get(key)).map(|v| v.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect::<Vec<_>>()).unwrap_or_default();
    let mut folders: Vec<Folder> = list("Directories").into_iter().chain(list("ScaledDirectories")).filter_map(|path| {
        let about = sections.get(path.as_str())?;
        let number = |key: &str| about.get(key).and_then(|v| v.parse::<i32>().ok());
        let (own, scale) = (number("Size")?, number("Scale").unwrap_or(1));
        let (min, max) = match *about.get("Type").unwrap_or(&"Threshold") {
            "Fixed" => (own, own),
            "Scalable" => (number("MinSize").unwrap_or(own), number("MaxSize").unwrap_or(own)),
            _ => { let more = number("Threshold").unwrap_or(2); (own - more, own + more) }
        };
        // Making a picture smaller looks better than making it larger.
        let away = if size < min * scale { min * scale - size } else if size > max * scale { 1000 + size - max * scale } else { 0 };
        Some(Folder { away, apps: about.get("Context").is_some_and(|c| c.eq_ignore_ascii_case("Applications")), path })
    }).collect();
    folders.sort_by_key(|f| f.away);
    (folders, list("Inherits"))
}

fn name() -> String {
    let setting = |file: PathBuf, key: &str| fs::read_to_string(file).ok()?.lines().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().trim_matches('"').to_string())).filter(|v| !v.is_empty());
    let kde = || fs::read_to_string(settings_folder().join("kdeglobals")).ok()?.split_once("[Icons]")?.1.lines().skip(1).take_while(|l| !l.starts_with('[')).find_map(|l| l.strip_prefix("Theme=").map(String::from));
    let portal = || {
        let answer = call(false, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings", "ReadOne", &("org.gnome.desktop.interface", "icon-theme"))?;
        String::try_from(answer.body().deserialize::<OwnedValue>().ok()?).ok().filter(|n| !n.is_empty())
    };
    let gtk = || setting(settings_folder().join("gtk-4.0/settings.ini"), "gtk-icon-theme-name").or_else(|| setting(settings_folder().join("gtk-3.0/settings.ini"), "gtk-icon-theme-name"));
    let kde_first = super::desktops().iter().any(|d| d == "KDE");
    let found = if kde_first { kde().or_else(portal).or_else(gtk) } else { portal().or_else(gtk).or_else(kde) };
    found.unwrap_or_else(|| if kde_first { "breeze".into() } else { "Adwaita".into() })
}

/// All folders with icons, in the order in which to look: those for apps first, and then those that fit best. There are
/// hundreds, and themes name many more that do not exist.
fn folders(size: i32) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = data_folders().into_iter().map(|f| f.join("icons")).collect();
    places.insert(0, home().join(".icons"));
    let (mut names, mut next) = (vec![NAME.get_or_init(name).clone()], 0);
    let (mut apps, mut others) = (vec![], vec![]);
    while next < names.len() || !names.iter().any(|n| n == "hicolor") {
        if next == names.len() { names.push("hicolor".into()); } // every app may put its icon there
        let name = names[next].clone();
        next += 1;
        let own: Vec<PathBuf> = places.iter().map(|p| p.join(&name)).filter(|p| p.is_dir()).collect();
        let Some(text) = own.iter().find_map(|p| fs::read_to_string(p.join("index.theme")).ok()) else { continue };
        let (folders, parents) = parse(&text, size);
        for parent in parents { if !names.contains(&parent) { names.push(parent); } }
        for folder in folders { (if folder.apps { &mut apps } else { &mut others }).extend(own.iter().map(|p| p.join(&folder.path)).filter(|p| p.is_dir())); }
    }
    apps.append(&mut others);
    apps
}

fn find(name: &str, size: i32) -> Option<PathBuf> {
    thread_local! { static FOLDERS: RefCell<HashMap<i32, Rc<Vec<PathBuf>>>> = RefCell::default(); }
    if name.starts_with('/') { return Some(PathBuf::from(name)).filter(|p| p.is_file()); }
    if name.is_empty() { return None; }
    let name = name.strip_suffix(".png").or_else(|| name.strip_suffix(".svg")).unwrap_or(name); // some apps get this wrong
    let in_folder = |folder: &Path| ["svg", "png"].iter().map(|end| folder.join(format!("{name}.{end}"))).find(|p| p.is_file());
    let folders = FOLDERS.with_borrow_mut(|all| all.entry(size).or_insert_with(|| Rc::new(folders(size))).clone());
    folders.iter().find_map(|folder| in_folder(folder))
        .or_else(|| data_folders().iter().find_map(|f| in_folder(&f.join("pixmaps")).or_else(|| in_folder(&f.join("icons")))))
}

/// The picture of an app, or a general one. `size` is in pixels.
pub fn icon(app: &App, size: i32) -> slint::Image {
    let load = |name: &str| slint::Image::load_from_path(&find(name, size)?).ok();
    load(&app.icon).or_else(|| load(FALLBACK)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_with_the_right_size_is_first() {
        let text = "[Icon Theme]\nName=X\nInherits=breeze, hicolor\nDirectories=16/apps,22/apps,64/apps,scalable/apps,32@2/apps\n
            [16/apps]\nSize=16\nContext=Applications\nType=Fixed\n[22/apps]\nSize=22\n[64/apps]\nSize=64\nType=Fixed\n[scalable/apps]\nSize=48\nMinSize=24\nMaxSize=256\nType=Scalable\n[32@2/apps]\nSize=16\nScale=2\nType=Fixed\n";
        let (folders, parents) = parse(text, 28);
        assert_eq!(parents, ["breeze", "hicolor"]);
        assert_eq!(folders.iter().filter(|f| f.apps).map(|f| f.path.as_str()).collect::<Vec<_>>(), ["16/apps"]);
        assert_eq!(folders.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["scalable/apps", "32@2/apps", "64/apps", "22/apps", "16/apps"]);
    }
}
