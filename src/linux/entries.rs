//! The installed apps: the .desktop files that also fill the app menus.
//! https://specifications.freedesktop.org/desktop-entry-spec/latest/

use super::{desktops, program};
use crate::{apps::App, files::{from_env, home}};
use std::{cmp::Ordering, collections::{HashMap, HashSet}, ffi::CString, fs, path::{Path, PathBuf}};

/// What a .desktop file says.
#[derive(Clone, Debug, Default)]
pub struct Entry(HashMap<String, String>);

impl Entry {
    /// `languages` are those of the user, the best one first.
    fn parse(text: &str, languages: &[String]) -> Self {
        let mut all: HashMap<String, (usize, String)> = HashMap::new(); // with how good the language is
        let lines = text.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
        for (key, value) in lines.filter_map(|l| l.split_once('=')) {
            let (name, rank) = match key.trim().split_once('[') {
                None => (key.trim(), languages.len()),
                Some((name, language)) => match languages.iter().position(|l| *l == language.trim_end_matches(']')) { Some(rank) => (name, rank), None => continue },
            };
            if all.get(name).is_none_or(|old| rank < old.0) { all.insert(name.into(), (rank, unescape(value.trim()))); }
        }
        Self(all.into_iter().map(|(name, (_, value))| (name, value)).collect())
    }
    pub fn get(&self, name: &str) -> &str { self.0.get(name).map_or("", String::as_str) }
    pub fn yes(&self, name: &str) -> bool { self.get(name) == "true" }
    fn list(&self, name: &str) -> Vec<&str> { self.get(name).split(';').filter(|p| !p.is_empty()).collect() }

    /// Whether this app is for this desktop, and really there.
    fn is_here(&self) -> bool {
        let here = desktops();
        let has = |name| self.list(name).iter().any(|d| here.iter().any(|h| h == d));
        self.get("Type") == "Application" && !self.get("Name").is_empty() && !has("NotShowIn") && (self.get("OnlyShowIn").is_empty() || has("OnlyShowIn"))
            && (self.get("TryExec").is_empty() || program(self.get("TryExec")).is_some())
    }

    /// The command that starts it, without the places for files, because none are opened.
    pub fn command(&self) -> Vec<String> {
        let (mut words, mut word, mut quoted, mut started) = (vec![], String::new(), false, false);
        let mut letters = self.get("Exec").chars();
        while let Some(letter) = letters.next() {
            match letter {
                '"' => { quoted = !quoted; started = true; }
                '\\' if quoted => word.extend(letters.next()),
                ' ' | '\t' if !quoted => { if started || !word.is_empty() { words.push(std::mem::take(&mut word)); } started = false; }
                '%' => match letters.next() { Some('%') => word.push('%'), Some('c') => word.push_str(self.get("Name")), _ => {} },
                _ => word.push(letter),
            }
        }
        if started || !word.is_empty() { words.push(word); }
        words
    }
}

fn unescape(text: &str) -> String {
    let (mut out, mut letters) = (String::new(), text.chars());
    while let Some(letter) = letters.next() {
        if letter != '\\' { out.push(letter); continue; }
        match letters.next() { Some('s') => out.push(' '), Some('n') => out.push('\n'), Some('t') => out.push('\t'), Some('r') => out.push('\r'), Some('\\') => out.push('\\'), Some(other) => out.extend(['\\', other]), None => {} }
    }
    out
}

/// The user's languages as they are written in these files, for "az_AZ.UTF-8@latin": az_AZ@latin, az_AZ, az@latin, az.
fn languages() -> Vec<String> {
    let first = |names: &[&str]| names.iter().filter_map(|n| std::env::var(n).ok()).find(|v| !v.is_empty()).unwrap_or_default();
    let locale = first(&["LC_ALL", "LC_MESSAGES", "LANG"]);
    if ["", "C", "POSIX"].contains(&locale.split('.').next().unwrap_or("")) { return vec![]; }
    first(&["LANGUAGE"]).split(':').chain([locale.as_str()]).filter(|l| !l.is_empty()).flat_map(|locale| {
        let (rest, kind) = locale.split_once('@').unwrap_or((locale, ""));
        let place = rest.split('.').next().unwrap_or("");
        let language = place.split('_').next().unwrap_or("");
        [(place, kind), (place, ""), (language, kind), (language, "")].map(|(p, k)| if k.is_empty() { p.to_string() } else { format!("{p}@{k}") })
    }).collect()
}

/// The folders for shared files, the user's own first.
pub fn data_folders() -> Vec<PathBuf> {
    let mut all = vec![from_env("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"))];
    let shared = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    all.extend(std::env::split_paths(&shared));
    // Not every desktop knows about these.
    all.extend([home().join(".local/share/flatpak/exports/share"), "/var/lib/flatpak/exports/share".into(), "/var/lib/snapd/desktop".into()]);
    let mut seen = HashSet::new();
    all.into_iter().filter(|f| seen.insert(f.clone())).collect()
}

/// Goes through all .desktop files, with their IDs. A file in the user's folder takes the place of the system's.
fn visit(folder: &Path, before: &str, seen: &mut HashSet<String>, each: &mut impl FnMut(String, &Path)) {
    let Ok(files) = fs::read_dir(folder) else { return };
    for file in files.flatten() {
        let (path, name) = (file.path(), file.file_name().to_string_lossy().into_owned());
        if path.is_dir() { visit(&path, &format!("{before}{name}-"), seen, each); }
        else if let Some(id) = name.strip_suffix(".desktop") { let id = format!("{before}{id}"); if seen.insert(id.clone()) { each(id, &path); } }
    }
}
fn visit_all(mut each: impl FnMut(String, &Path)) {
    let mut seen = HashSet::new();
    for folder in data_folders() { visit(&folder.join("applications"), "", &mut seen, &mut each); }
}

pub fn find(id: &str) -> Option<Entry> {
    let mut found = None;
    let languages = languages();
    visit_all(|other, path| if other == id { found = fs::read_to_string(path).ok().map(|text| Entry::parse(&text, &languages)); });
    found.filter(|entry| !entry.yes("Hidden"))
}

pub fn apps() -> Vec<App> {
    super::icons::prepare();
    let (mut apps, languages) = (vec![], languages());
    visit_all(|id, path| {
        let Ok(text) = fs::read_to_string(path) else { return };
        let entry = Entry::parse(&text, &languages);
        if entry.yes("Hidden") || !entry.is_here() { return; }
        let (name, about) = (entry.get("Name").to_string(), entry.get("GenericName").to_string());
        apps.push(App { id, about: if about == name { String::new() } else { about }, name, words: entry.get("Keywords").replace(';', " ").to_lowercase(), icon: entry.get("Icon").into(), hidden: entry.yes("NoDisplay") });
    });
    unsafe { libc::setlocale(libc::LC_COLLATE, c"".as_ptr()) }; // the order of letters in the user's language
    apps.sort_by(|a, b| in_order(&a.name, &b.name));
    apps
}
fn in_order(a: &str, b: &str) -> Ordering {
    let [Ok(x), Ok(y)] = [a, b].map(|t| CString::new(t.to_lowercase())) else { return a.cmp(b) };
    unsafe { libc::strcoll(x.as_ptr(), y.as_ptr()) }.cmp(&0).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# a comment\n[Desktop Entry]\nType=Application\nName=Files\nName[az]=Fayllar\nName[az_AZ]=Fayllar AZ\nName[de]=Dateien\nKeywords=folder;manager;\nExec=files --new-window %U\n\n[Desktop Action new]\nName=New\nExec=other\n";

    #[test]
    fn the_best_language_is_used() {
        let name = |languages: &[&str]| Entry::parse(TEXT, &languages.iter().map(|l| l.to_string()).collect::<Vec<_>>()).get("Name").to_string();
        assert_eq!(name(&[]), "Files");
        assert_eq!(name(&["az_AZ", "az"]), "Fayllar AZ");
        assert_eq!(name(&["az_TR", "az"]), "Fayllar");
        assert_eq!(name(&["fr", "de"]), "Dateien");
        assert_eq!(Entry::parse(TEXT, &[]).command(), ["files", "--new-window"]);
    }

    #[test]
    fn commands_are_split_as_the_standard_says() {
        let command = |exec: &str| Entry::parse(&format!("[Desktop Entry]\nName=My App\nExec={exec}\n"), &[]).command();
        assert_eq!(command("env A=b /opt/x/run %F"), ["env", "A=b", "/opt/x/run"]);
        assert_eq!(command(r#""/opt/My App/run" --name "a \\"b\\" \\$c \\\\ d" %%x"#), ["/opt/My App/run", "--name", r#"a "b" $c \ d"#, "%x"]);
        assert_eq!(command(r#"sh -c "" --title=%c"#), ["sh", "-c", "", "--title=My App"]);
        assert_eq!(command("flatpak run --file-forwarding org.x.Y @@u %U @@"), ["flatpak", "run", "--file-forwarding", "org.x.Y", "@@u", "@@"]);
    }
}
