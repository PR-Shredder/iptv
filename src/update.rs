//! Kijkt op GitHub of er een nieuwere versie is en zet die op zijn plaats.

use crate::import::fetch;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::io::Read;
use std::path::Path;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/PR-Shredder/iptv/releases/latest";
const DOWNLOADS: &str = "https://github.com/PR-Shredder/iptv/releases/download/";
/// Every release must hold these files; see "Een nieuwe versie uitbrengen" in README.md.
const FILE: &str = if cfg!(target_os = "android") {
    "mijn-iptv.apk"
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "MijnIPTV-macos-apple.zip"
} else if cfg!(target_os = "macos") {
    "MijnIPTV-macos-intel.zip"
} else {
    "mijn-iptv.exe"
};

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub url: String,
}

pub fn check() -> Result<Option<Update>> {
    let release = serde_json::from_reader(fetch(LATEST)?).context(t!("GitHub gave an unexpected answer.", "GitHub gaf een onverwacht antwoord."))?;
    Ok(newer(&release, VERSION, FILE))
}

/// The update in a GitHub release, when it is newer than `current` and has the file for this system.
fn newer(release: &Value, current: &str, file: &str) -> Option<Update> {
    let version = release["tag_name"].as_str()?.trim_start_matches('v');
    if parse(version)? <= parse(current)? {
        return None;
    }
    let asset = release["assets"].as_array()?.iter().find(|a| a["name"] == file)?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with(DOWNLOADS))?;
    Some(Update { version: version.to_owned(), url: url.to_owned() })
}

fn parse(version: &str) -> Option<[u32; 3]> {
    version.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<_>>>()?.try_into().ok()
}

/// Downloads the new program and starts it; the caller then closes this one.
// shortcut: replaces only the program, ship an installer once a release needs another libvlc
pub fn install(update: &Update) -> Result<()> {
    let exe = std::env::current_exe()?;
    replace(&exe, fetch(&update.url)?)?;
    std::process::Command::new(&exe).spawn().context(t!("The new version is ready. Restart the app yourself.", "De nieuwe versie staat klaar. Start de app zelf opnieuw."))?;
    Ok(())
}

/// Windows refuses to overwrite a running program, but does allow renaming it.
fn replace(exe: &Path, mut download: impl Read) -> Result<()> {
    let no_access = t!("The app can't replace itself in this folder. Move it to a folder you can write to.", "De app kan zichzelf in deze map niet vervangen. Zet hem in een map waarin je mag schrijven.");
    let (new, old) = (exe.with_extension("new"), exe.with_extension("old"));
    let mut file = std::fs::File::create(&new).context(no_access)?;
    std::io::copy(&mut download, &mut file).context(t!("The download failed. Try again later.", "Het downloaden is mislukt. Probeer het later opnieuw."))?;
    file.sync_all()?;
    drop(file);
    if !std::fs::read(&new)?.starts_with(b"MZ") {
        bail!(t!("The downloaded file is not a Windows program.", "Het gedownloade bestand is geen Windows-programma."));
    }
    std::fs::rename(exe, &old).context(no_access)?;
    if let Err(error) = std::fs::rename(&new, exe) {
        std::fs::rename(&old, exe)?;
        return Err(error).context(no_access);
    }
    Ok(())
}

/// Removes the previous version; it could not be deleted while it was still running.
pub fn clean_up() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_newer_releases_from_our_own_repository() {
        let release = |tag: &str, url: &str| serde_json::json!({"tag_name": tag, "assets": [{"name": "a.exe", "browser_download_url": url}]});
        let ours = format!("{DOWNLOADS}v0.10.0/a.exe");
        let found = newer(&release("v0.10.0", &ours), "0.9.1", "a.exe").unwrap();
        assert_eq!((found.version.as_str(), &found.url), ("0.10.0", &ours));
        assert_eq!(newer(&release("v0.10.0", &ours), "0.10.0", "a.exe"), None);
        assert_eq!(newer(&release("v0.9.0", &ours), "0.10.0", "a.exe"), None);
        assert_eq!(newer(&release("v0.10.0", &ours), "0.9.1", "b.apk"), None);
        assert_eq!(newer(&release("v0.10.0", "https://elders.test/a.exe"), "0.9.1", "a.exe"), None);
        assert_eq!(newer(&serde_json::json!({"message": "Not Found"}), "0.9.1", "a.exe"), None);
    }

    #[test]
    fn replaces_the_program_or_leaves_it_alone() {
        let dir = std::env::temp_dir().join(format!("mijn-iptv-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("app.exe");
        std::fs::write(&exe, "MZ oud").unwrap();
        assert!(replace(&exe, &b"<html>storing</html>"[..]).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ oud");
        replace(&exe, &b"MZ nieuw"[..]).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ nieuw");
        assert_eq!(std::fs::read(dir.join("app.old")).unwrap(), b"MZ oud");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
