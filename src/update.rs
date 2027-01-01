//! Kijkt op pulsetv.ondaylit.nl of er een nieuwere versie is en zet die op zijn plaats.

use crate::import::fetch;
use anyhow::{Context, Result, bail};
use std::io::Read;
use std::path::Path;

/// Set by site/test.sh to a version such as 0.8.1.2: a test version is an app of its own, next to the normal one.
const TEST_VERSION: Option<&str> = option_env!("PULSETV_TEST");
pub const TEST: bool = TEST_VERSION.is_some();
pub const NAME: &str = if TEST { "t.PulseTv" } else { "PulseTv" };
pub const VERSION: &str = match TEST_VERSION {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
const SITE: &str = if TEST { "https://pulsetv.ondaylit.nl/test/" } else { "https://pulsetv.ondaylit.nl/" };
/// The files of a test version start with this too.
const PREFIX: &str = if TEST { "t." } else { "" };
const FILE: &str = if cfg!(target_os = "android") {
    "PulseTv-android.apk"
} else if cfg!(target_os = "macos") {
    "PulseTv-macos.zip"
} else {
    "mijn-iptv.exe"
};

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub url: String,
}

pub fn check() -> Result<Option<Update>> {
    Ok(newer(&latest(fetch(&format!("{SITE}version.txt"))?)?, VERSION))
}

/// Only accepts a version number, because it ends up in the address of the download.
fn latest(answer: impl Read) -> Result<String> {
    let mut version = String::new();
    let read = answer.take(100).read_to_string(&mut version);
    let version = version.trim();
    if read.is_err() || parse(version).is_none() {
        bail!(t!("The update server gave an unexpected answer.", "De updateserver gaf een onverwacht antwoord."));
    }
    Ok(version.to_owned())
}

fn newer(version: &str, current: &str) -> Option<Update> {
    (parse(version)? > parse(current)?).then(|| Update { version: version.to_owned(), url: format!("{SITE}download/{version}/{PREFIX}{FILE}") })
}

fn parse(version: &str) -> Option<Vec<u32>> {
    let numbers = version.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<_>>>()?;
    (3..=4).contains(&numbers.len()).then_some(numbers)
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
    fn finds_only_newer_versions() {
        assert_eq!(latest(&b"0.10.0\n"[..]).unwrap(), "0.10.0");
        for wrong in ["", "<html>", "1.0", "1.0.0/../../x", "https://elders.test/1.0.0"] {
            assert!(latest(wrong.as_bytes()).is_err(), "{wrong}");
        }
        assert_eq!(newer("0.10.0", "0.9.1").unwrap().url, format!("{SITE}download/0.10.0/{PREFIX}{FILE}"));
        assert_eq!(newer("0.10.0", "0.10.0"), None);
        assert_eq!(newer("0.9.0", "0.10.0"), None);
        assert!(newer("0.8.1.10", "0.8.1.9").is_some() && newer("0.8.2", "0.8.1.9").is_some());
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

    /// Needs the internet.
    #[test]
    #[ignore]
    fn finds_the_version_on_the_site() {
        latest(fetch(&format!("{SITE}version.txt")).unwrap()).unwrap();
    }
}
