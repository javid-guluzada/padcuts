//! The keys of the numpad and what they are set to.
//!
//! The choices are saved in keys.tsv. It has one line per key: its name below, app or script or terminal, what to start,
//! and a label, with tabs between them. It can be changed by hand too: the shortcuts and the window notice that.

use crate::files;
use std::{fs, io, path::PathBuf};

pub struct Key {
    pub name: &'static str,
    pub legend: &'static str, // what is printed on it
    pub usual: &'static str,  // its other job, with NumLock off
    pub place: (i32, i32),    // column and row
    pub size: (i32, i32),
}
const fn key(name: &'static str, legend: &'static str, usual: &'static str, place: (i32, i32), size: (i32, i32)) -> Key { Key { name, legend, usual, place, size } }

pub const PAD: [Key; 16] = [
    key("divide", "/", "", (1, 0), (1, 1)), key("multiply", "*", "", (2, 0), (1, 1)), key("minus", "−", "", (3, 0), (1, 1)),
    key("7", "7", "Home", (0, 1), (1, 1)), key("8", "8", "↑", (1, 1), (1, 1)), key("9", "9", "PgUp", (2, 1), (1, 1)), key("plus", "+", "", (3, 1), (1, 2)),
    key("4", "4", "←", (0, 2), (1, 1)), key("5", "5", "", (1, 2), (1, 1)), key("6", "6", "→", (2, 2), (1, 1)),
    key("1", "1", "End", (0, 3), (1, 1)), key("2", "2", "↓", (1, 3), (1, 1)), key("3", "3", "PgDn", (2, 3), (1, 1)), key("enter", "Enter", "", (3, 3), (1, 2)),
    key("0", "0", "Ins", (0, 4), (2, 1)), key("dot", ".", "Del", (2, 4), (1, 1)),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind { App, Script, Terminal } // Terminal is a script that is shown in one

#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub kind: Kind, pub value: String, pub label: String }

/// What each key of PAD is set to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys(pub [Option<Item>; 16]);

impl Keys {
    pub fn parse(text: &str) -> Self {
        let mut keys = Self::default();
        for line in text.lines() {
            let [name, kind, value, label] = line.split('\t').collect::<Vec<_>>()[..] else { continue };
            let kind = match kind { "app" => Kind::App, "script" => Kind::Script, "terminal" => Kind::Terminal, _ => continue };
            let Some(index) = PAD.iter().position(|k| k.name == name) else { continue };
            if !value.is_empty() && !label.is_empty() { keys.0[index] = Some(Item { kind, value: value.into(), label: label.into() }); }
        }
        keys
    }
    pub fn text(&self) -> String {
        let one_line = |text: &str| text.split(['\t', '\r', '\n', '\u{2028}', '\u{2029}']).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ");
        PAD.iter().zip(&self.0).filter_map(|(key, item)| item.as_ref().map(|i| {
            let kind = match i.kind { Kind::App => "app", Kind::Script => "script", Kind::Terminal => "terminal" };
            format!("{}\t{kind}\t{}\t{}\n", key.name, one_line(&i.value), one_line(&i.label))
        })).collect()
    }
    /// The names of the keys that are set.
    pub fn names(&self) -> Vec<&'static str> { PAD.iter().zip(&self.0).filter(|(_, item)| item.is_some()).map(|(key, _)| key.name).collect() }
}

pub fn path() -> PathBuf { files::settings().join("keys.tsv") }
pub fn load() -> Keys { Keys::parse(&fs::read_to_string(path()).unwrap_or_default()) }
pub fn save(keys: &Keys) -> io::Result<()> { files::save(&path(), &keys.text()) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_as_they_were_written() {
        let mut keys = Keys::default();
        keys.0[3] = Some(Item { kind: Kind::App, value: "firefox".into(), label: "Firefox".into() });
        keys.0[15] = Some(Item { kind: Kind::Terminal, value: "echo a\tb\nc".into(), label: "Say “ə”".into() });
        let text = keys.text();
        assert_eq!(text, "7\tapp\tfirefox\tFirefox\ndot\tterminal\techo a b c\tSay “ə”\n");
        assert_eq!(Keys::parse(&text).text(), text);
        assert_eq!(keys.names(), ["7", "dot"]);
    }

    #[test]
    fn lines_that_make_no_sense_are_skipped() {
        let keys = Keys::parse("7\tapp\tfirefox\tFirefox\r\n8\tapp\t\tEmpty\n9\tother\tx\tX\nesc\tapp\tx\tX\n\n4\tscript\t~/a.sh\n");
        assert_eq!(keys.names(), ["7"]);
        assert_eq!(keys.0[3].as_ref().unwrap().label, "Firefox");
    }

    #[test]
    fn the_keys_cover_the_numpad() {
        let mut free = [[true; 4]; 5];
        free[0][0] = false; // NumLock itself
        for key in &PAD { for x in 0..key.size.0 { for y in 0..key.size.1 {
            assert!(std::mem::take(&mut free[(key.place.1 + y) as usize][(key.place.0 + x) as usize]), "{}", key.name);
        } } }
        assert!(free.iter().flatten().all(|f| !f));
    }
}
