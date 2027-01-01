//! Kijkt op GitHub of er een nieuwere versie is en zet die op zijn plaats.

use crate::import::{fetch, redirect};
use anyhow::{Context, Result, bail};
use std::io::Read;
use std::path::Path;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Redirects to the newest release. GitHub's API would work too, but refuses everyone on a connection after 60 questions an hour.
const LATEST: &str = "https://github.com/PR-Shredder/iptv/releases/latest";
const RELEASE: &str = "https://github.com/PR-Shredder/iptv/releases/tag/v";
const DOWNLOADS: &str = "https://github.com/PR-Shredder/iptv/releases/download/";
/// Every release must hold these files; see "Een nieuwe versie uitbrengen" in README.md.
const FILE: &str = if cfg!(target_os = "android") {
    "mijn-iptv.apk"
} else if cfg!(target_os = "macos") {
    "MijnIPTV-macos.zip"
} else {
    "mijn-iptv.exe"
};

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub url: String,
}

pub fn check() -> Result<Option<Update>> {
    let version = release_version(&redirect(LATEST)?).context(t!("GitHub gave an unexpected answer.", "GitHub gaf een onverwacht antwoord."))?;
    Ok(newer(&version, VERSION))
}

/// Only accepts a release of our own repository.
fn release_version(address: &str) -> Option<String> {
    address.strip_prefix(RELEASE).filter(|version| parse(version).is_some()).map(str::to_owned)
}

fn newer(version: &str, current: &str) -> Option<Update> {
    (parse(version)? > parse(current)?).then(|| Update { version: version.to_owned(), url: format!("{DOWNLOADS}v{version}/{FILE}") })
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
        assert_eq!(release_version(&format!("{RELEASE}0.10.0")).as_deref(), Some("0.10.0"));
        assert_eq!(release_version("https://elders.test/releases/tag/v0.10.0"), None);
        assert_eq!(release_version("https://github.com/PR-Shredder/iptv/releases"), None);
        assert_eq!(release_version(&format!("{RELEASE}1.0.0/../../x")), None);
        assert_eq!(newer("0.10.0", "0.9.1").unwrap().url, format!("{DOWNLOADS}v0.10.0/{FILE}"));
        assert_eq!(newer("0.10.0", "0.10.0"), None);
        assert_eq!(newer("0.9.0", "0.10.0"), None);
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

    /// Needs the internet. Not through the API of GitHub, because that refuses busy connections (403).
    #[test]
    #[ignore]
    fn finds_the_release_on_github() {
        let found = release_version(&redirect(LATEST).unwrap());
        assert!(found.is_some_and(|version| parse(&version) >= Some([0, 5, 1])));
    }
}
