//! Looks for a newer version on GitHub when the window is opened, at most once a day. Nothing else in PadCuts goes online.

use crate::system;
use ring::digest::{SHA256, digest};
use std::{fs, path::PathBuf, sync::Arc, time::Duration};
use ureq::{Agent, tls::{RootCerts, TlsConfig}};

const RELEASES: &str = "https://github.com/javid-guluzada/padcuts/releases";

/// The page with the files of the newest version.
pub fn page() -> String { format!("{RELEASES}/latest") }

/// A version, and the checksum of its installer for Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Version { pub name: String, sum: String }

/// The newest version, if it is newer than this one. Nothing if GitHub cannot be reached: then the next window asks again.
pub fn newer() -> Option<Version> {
    if system::can_install() { let _ = fs::remove_file(place(env!("CARGO_PKG_VERSION"))); } // no longer needed
    let file = system::cache_folder().join("padcuts/newest");
    let is_from_today = fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age < Duration::from_secs(24 * 60 * 60)));
    let list = if is_from_today { fs::read_to_string(&file).ok()? } else {
        let list = String::from_utf8(fetch("latest/download/SHA256SUMS", 20).ok()?).ok()?;
        let _ = fs::create_dir_all(file.parent()?).and_then(|()| fs::write(&file, &list));
        list
    };
    find(&list).filter(|v| number(&v.name) > number(env!("CARGO_PKG_VERSION")))
}

/// Downloads the installer for Windows. The checksum shows whether all of it arrived.
pub fn installer(version: &Version) -> Result<PathBuf, String> {
    let bytes = fetch(&format!("download/v{0}/padcuts-{0}-setup.exe", version.name), 600)?;
    if sum(&bytes) != version.sum { return Err("the file was damaged on the way".into()); }
    let file = place(&version.name);
    fs::write(&file, bytes).map_err(|e| e.to_string())?;
    Ok(file)
}

fn place(version: &str) -> PathBuf { std::env::temp_dir().join(format!("padcuts-{version}-setup.exe")) }

fn sum(bytes: &[u8]) -> String { digest(&SHA256, bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect() }

/// Each release has a list of its files with their checksums. The installer's line has all that is needed.
fn find(list: &str) -> Option<Version> {
    list.lines().find_map(|line| {
        let (sum, file) = line.split_once("  ")?;
        let name = file.strip_prefix("padcuts-")?.strip_suffix("-setup.exe")?;
        number(name).map(|_| Version { name: name.into(), sum: sum.into() })
    })
}

fn number(version: &str) -> Option<[u32; 3]> {
    if !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') { return None; }
    version.split('.').map(|part| part.parse().ok()).collect::<Option<Vec<u32>>>()?.try_into().ok()
}

fn fetch(file: &str, seconds: u64) -> Result<Vec<u8>, String> {
    let other = std::env::var("PADCUTS_RELEASES").ok(); // for tests
    #[allow(deprecated)] // it does not know the newest kinds of encryption, but there is nothing secret here
    let tls = TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider())).root_certs(RootCerts::PlatformVerifier).build();
    let agent: Agent = Agent::config_builder().https_only(other.is_none()).timeout_global(Some(Duration::from_secs(seconds))).tls_config(tls).build().into();
    let answer = agent.get(format!("{}/{file}", other.as_deref().unwrap_or(RELEASES))).call().map_err(|e| e.to_string())?;
    answer.into_body().into_with_config().limit(100_000_000).read_to_vec().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_version_is_in_the_list_of_files() {
        let sum = "9293bc4c92a525b1da6666bd4a4ee9ef18e338f6c620ec429e314accc2d61d67";
        let list = format!("5b1c70b1  padcuts-1.0.10-linux-x86_64.tar.gz\n{sum}  padcuts-1.0.10-setup.exe\n9305d170  padcuts_1.0.10_amd64.deb\n");
        assert_eq!(find(&list), Some(Version { name: "1.0.10".into(), sum: sum.into() }));
        assert_eq!(find("<html>Not found</html>"), None);
        assert_eq!(find(&format!("{sum}  padcuts-1.0/../2-setup.exe\n")), None);
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(number("1.0.10") > number("1.0.9"));
        assert!(number("1.1.0") > number("1.0.10"));
        assert_eq!(number("1.0"), None);
        assert_eq!(number("+1.0.0"), None);
        assert!(number(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn the_checksum_is_written_as_in_the_list() {
        assert_eq!(sum(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
