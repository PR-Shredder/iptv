//! Opnames van live-tv: elke opname is een eigen map, zodat VLC zelf het bestand en het formaat kiest.

use crate::db::{Item, Kind};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

pub struct Recording {
    pub item: Item,
    pub dir: PathBuf,
    pub size: u64,
}

/// A new folder in `root`, such as "NPO 1, NOS Journaal - 2027-01-01 13.54.07".
pub fn new_dir(root: &Path, channel: &str, programme: Option<&str>, at: chrono::NaiveDateTime) -> Result<PathBuf> {
    let title = programme.map_or(channel.to_owned(), |p| format!("{channel}, {p}"));
    // Not allowed in file names on Windows; the length leaves room for the rest of the path.
    let title: String = title.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { ' ' } else { c }).take(80).collect();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let dir = root.join(format!("{title} - {}", at.format("%Y-%m-%d %H.%M.%S")));
    std::fs::create_dir_all(&dir).with_context(|| tf!("Can't save recordings in {}.", "Kan geen opnames bewaren in {}.", root.display()))?;
    Ok(dir)
}

/// Newest first. Those in `busy` are still being made and stay out of it.
pub fn list(root: &Path, busy: &[&Path]) -> Vec<Recording> {
    let Ok(dirs) = std::fs::read_dir(root) else { return vec![] };
    let mut found: Vec<_> = dirs.flatten().map(|d| d.path()).filter(|d| !busy.contains(&d.as_path())).filter_map(read).collect();
    found.sort_by(|a, b| b.item.group.cmp(&a.item.group));
    found
}

fn read(dir: PathBuf) -> Option<Recording> {
    let name = dir.file_name()?.to_str()?.to_owned();
    let (title, at) = name.rsplit_once(" - ")?;
    chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%d %H.%M.%S").ok()?;
    let (size, file) = std::fs::read_dir(&dir).ok()?.flatten().filter_map(|f| Some((f.metadata().ok().filter(|m| m.is_file())?.len(), f.path()))).max()?;
    let url = url::Url::from_file_path(file).ok().filter(|_| size > 0)?.into();
    let item = Item { key: format!("recording:{name}"), kind: Kind::Movie, name: title.to_owned(), group: at.to_owned(), url, ..Default::default() };
    Some(Recording { item, dir, size })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_it_recorded() {
        let root = std::env::temp_dir().join(format!("pulsetv-recordings-{}", std::process::id()));
        let at = |day| chrono::NaiveDate::from_ymd_opt(2027, 1, day).unwrap().and_hms_opt(13, 54, 7).unwrap();
        let first = new_dir(&root, "NL | NPO 1", Some("LIVE: NOS Journaal?"), at(1)).unwrap();
        assert_eq!(first.file_name().unwrap(), "NL NPO 1, LIVE NOS Journaal - 2027-01-01 13.54.07");
        let second = new_dir(&root, "A - B", None, at(2)).unwrap();
        for dir in [&first, &second] {
            std::fs::write(dir.join("vlc-record.ts"), "video").unwrap();
        }
        // A recording that never started, and a folder that is not ours.
        new_dir(&root, "Empty", None, at(3)).unwrap();
        std::fs::create_dir(root.join("Holiday")).unwrap();
        std::fs::write(root.join("Holiday/film.mp4"), "video").unwrap();
        let names = |busy: &[&Path]| list(&root, busy).into_iter().map(|r| r.item.name).collect::<Vec<_>>();
        assert_eq!(names(&[]), ["A - B", "NL NPO 1, LIVE NOS Journaal"]);
        assert_eq!(names(&[&second]), ["NL NPO 1, LIVE NOS Journaal"]);
        assert!(list(&root, &[])[0].item.url.ends_with("vlc-record.ts"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
