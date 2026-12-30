//! The installed apps, as the window shows them. Where they come from is different on each system.

#[derive(Clone, Debug, Default)]
pub struct App {
    pub id: String,
    pub name: String,
    pub about: String, // what kind of app it is
    pub words: String, // what else it can be found by, in lower case
    pub icon: String,
    pub hidden: bool,  // not in the list, but a key may be set to it
}

/// The apps that match a search: names first, and those that start with it before the others. Gives their places in `apps`.
pub fn search(apps: &[App], wanted: &str) -> Vec<usize> {
    let wanted = wanted.trim().to_lowercase();
    let rank = |app: &App| {
        let name = app.name.to_lowercase();
        if name.starts_with(&wanted) { 0 }
        else if name.contains(&format!(" {wanted}")) { 1 }
        else if name.contains(&wanted) { 2 }
        else if app.about.to_lowercase().contains(&wanted) || app.words.contains(&wanted) || app.id.to_lowercase().contains(&wanted) { 3 }
        else { 4 }
    };
    let mut found: Vec<(i32, usize)> = apps.iter().enumerate().filter(|(_, a)| !a.hidden).map(|(i, a)| (rank(a), i)).filter(|f| f.0 < 4).collect();
    found.sort(); // by rank, and then as they were
    found.into_iter().map(|f| f.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_matches_come_first() {
        let app = |name: &str, about: &str, words: &str, hidden| App { id: name.replace(' ', "."), name: name.into(), about: about.into(), words: words.into(), hidden, ..Default::default() };
        let apps = [app("Dolphin", "File Manager", "", false), app("Files", "", "", false), app("My Files", "", "", false), app("Profiles", "", "", false), app("Filezilla", "", "", true), app("Zed", "", "code files", false)];
        let names = |wanted| search(&apps, wanted).into_iter().map(|i| apps[i].name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(" FILE "), ["Files", "My Files", "Profiles", "Dolphin", "Zed"]);
        assert_eq!(names(""), ["Dolphin", "Files", "My Files", "Profiles", "Zed"]);
        assert!(names("xyz").is_empty());
    }
}
