//! Starts what a key is set to.

use crate::{files::home, keys::{Item, Kind}};
use std::{os::windows::process::CommandExt, path::PathBuf, process::{Command, Stdio}};
use windows::{
    Win32::{
        Foundation::ERROR_CANCELLED,
        System::{Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx}, Environment::ExpandEnvironmentStringsW, Threading::CREATE_NO_WINDOW},
        UI::{Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput}, Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW}, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, PCWSTR},
};

pub fn start(item: &Item) -> Result<(), String> {
    let _ = std::env::set_current_dir(home());
    match item.kind {
        Kind::App => open(&format!(r"shell:AppsFolder\{}", item.value), "").map_err(|_| "Is the app still installed?".into()),
        Kind::Terminal => open("cmd.exe", &format!("/D /S /C \"{}& echo.& pause\"", script(&item.value))),
        Kind::Script => hidden(&script(&item.value)),
    }
}

/// Opens a page in the browser.
pub fn open_page(address: &str) -> Result<(), String> { open(address, "") }

/// Opens something as a double click would.
fn open(file: &str, words: &str) -> Result<(), String> {
    let (file, words) = (HSTRING::from(file), HSTRING::from(words));
    let mut about = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()), lpParameters: PCWSTR(words.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default()
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        // Only the program that the last input came from may bring a window to the front. This is a mouse that does nothing.
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
        ShellExecuteExW(&mut about).or_else(|error| if error.code() == ERROR_CANCELLED.to_hresult() { Ok(()) } else { Err(error.message()) })
    }
}

/// The command for a script file or a command line, for cmd.
fn script(value: &str) -> String {
    let path = value.trim_matches('"');
    let file = match path.strip_prefix("~/").or(path.strip_prefix(r"~\")) { Some(rest) => home().join(rest), None => home().join(expand(path)) };
    if !file.is_file() { return value.into(); }
    let by = if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("ps1")) { "powershell -NoLogo -ExecutionPolicy Bypass -File " } else { "" };
    format!("{by}\"{}\"", file.display())
}
/// Puts in the values of names like %USERPROFILE%.
fn expand(path: &str) -> PathBuf {
    let mut text = vec![0; 32768];
    let length = unsafe { ExpandEnvironmentStringsW(&HSTRING::from(path), Some(&mut text)) } as usize;
    if length == 0 || length > text.len() { return path.into(); }
    String::from_utf16_lossy(&text[..length - 1]).into()
}

/// Runs a command without a window. Stays until it ends, to tell if it was not found.
fn hidden(line: &str) -> Result<(), String> {
    // The ^ keeps cmd from putting in the number before the command has run.
    let end = Command::new("cmd.exe").raw_arg(format!("/D /S /C \"{line}& call exit %^errorlevel%\"")).creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|e| e.to_string())?;
    if end.code() == Some(9009) { Err(format!("{} was not found.", line.split_whitespace().next().unwrap_or(line))) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_and_commands() {
        let folder = std::env::temp_dir().join("padcuts & test");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let marks = folder.join("marks.txt");
        let (file, batch) = (folder.join("a.ps1"), folder.join("b.cmd"));
        std::fs::write(&file, "").unwrap();
        std::fs::write(&batch, "@echo batch>>\"%~dp0marks.txt\"\r\n@exit /b 5\r\n").unwrap();
        assert_eq!(script(&file.to_string_lossy()), format!("powershell -NoLogo -ExecutionPolicy Bypass -File \"{}\"", file.display()));
        assert_eq!(script("dir /b"), "dir /b");
        assert_eq!(hidden(&script(&format!("\"{}\"", batch.display()))), Ok(()));
        assert_eq!(hidden(&format!("echo command>>\"{}\"", marks.display())), Ok(()));
        assert_eq!(std::fs::read_to_string(&marks).unwrap().replace('\r', ""), "batch\ncommand\n");
        assert_eq!(hidden("this-is-no-command hello"), Err("this-is-no-command was not found.".into()));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
