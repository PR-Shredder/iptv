//! Neemt vooraf gekozen programma's op, ook als er iets anders speelt of het venster geminimaliseerd is.

use crate::db::{Db, PlanState, Planned, now};
use crate::vlc::{Saver, State, Vlc};
use crate::{platform, recording};
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Broadcasts rarely keep to the second, and more often run late than early.
const BEFORE: i64 = 60;
const AFTER: i64 = 180;
/// A stream that gives nothing for this long is started again.
const PATIENCE: Duration = Duration::from_secs(30);

struct Busy {
    id: i64,
    dir: PathBuf,
    saver: Option<Saver>,
    size: u64,
    /// When the file last grew, or the last attempt started.
    alive: Instant,
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.saver = None;
        // Only goes when nothing was recorded.
        let _ = std::fs::remove_dir(&self.dir);
    }
}

/// Runs as long as the app does. `changed` is called when a recording starts or ends.
pub fn start(db_path: PathBuf, changed: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let mut recorder = Recorder { root: platform::recordings_dir(), busy: vec![] };
        let mut db = None;
        loop {
            let result = match &db {
                Some(db) => recorder.step(db, now()),
                None => Db::open(&db_path).map(|opened| {
                    db = Some(opened);
                    false
                }),
            };
            match result {
                Ok(true) => changed(),
                Ok(false) => {}
                Err(error) => log::error!("schedule: {error:#}"),
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

struct Recorder {
    root: PathBuf,
    busy: Vec<Busy>,
}

impl Recorder {
    /// True when something changed that the interface shows.
    fn step(&mut self, db: &Db, at: i64) -> Result<bool> {
        let planned = db.planned()?;
        let was_busy = !self.busy.is_empty();
        let mut changed = false;
        // Cancelled, or over.
        self.busy.retain(|b| planned.iter().any(|p| p.id == b.id && at < p.end + AFTER));
        for p in planned.iter().filter(|p| p.state != PlanState::Missed) {
            if at >= p.end + AFTER {
                if p.state == PlanState::Waiting {
                    db.set_plan(p.id, PlanState::Missed, Path::new(""))?;
                } else {
                    db.cancel_plan(p.id)?;
                }
                changed = true;
            } else if at >= p.start - BEFORE {
                changed |= self.record(db, p)?;
            }
        }
        if was_busy != !self.busy.is_empty() {
            platform::keep_running(!was_busy);
            changed = true;
        }
        Ok(changed)
    }

    fn record(&mut self, db: &Db, p: &Planned) -> Result<bool> {
        if let Some(b) = self.busy.iter_mut().find(|b| b.id == p.id) {
            let size = std::fs::metadata(b.dir.join(FILE)).map_or(0, |m| m.len());
            let ended = b.saver.as_ref().is_none_or(|s| matches!(s.state(), State::Ended | State::Failed));
            if size > b.size {
                let first = b.size == 0;
                b.size = size;
                b.alive = Instant::now();
                if first {
                    db.set_plan(p.id, PlanState::Busy, &b.dir)?;
                }
                return Ok(first);
            }
            // A broken connection: what there is stays, and the rest becomes a recording of its own.
            if b.alive.elapsed() < if ended { PATIENCE / 2 } else { PATIENCE } {
                return Ok(false);
            }
            self.busy.retain(|b| b.id != p.id);
        }
        // The address may have changed since it was planned.
        let url = db.item(p.playlist, &p.key)?.map_or(p.url.clone(), |i| i.url);
        let dir = recording::new_dir(&self.root, &p.channel, Some(&p.title), chrono::Local::now().naive_local())?;
        let saver = Vlc::load(false).and_then(|vlc| vlc.save(&url, &dir.join(FILE))).inspect_err(|error| log::error!("schedule: {error:#}")).ok();
        self.busy.push(Busy { id: p.id, dir, saver, size: 0, alive: Instant::now() });
        Ok(false)
    }
}

const FILE: &str = "recording.ts";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Item, Program};

    fn plan(db: &Db, url: &str, start: i64, end: i64) {
        let channel = Item { key: format!("1|0|{start}"), name: "News 24".into(), url: url.into(), ..Default::default() };
        db.plan(1, &channel, &Program { tvg_id: "news".into(), start, end, title: "Late show".into(), description: String::new() }).unwrap();
    }

    fn scratch(name: &str) -> (PathBuf, Db) {
        let root = std::env::temp_dir().join(format!("pulsetv-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let db = Db::open(&root.join("test.db")).unwrap();
        (root, db)
    }

    #[test]
    fn tells_what_was_missed() {
        let (root, db) = scratch("missed");
        plan(&db, "http://127.0.0.1:9/a.m3u8", 1000, 2000);
        plan(&db, "http://127.0.0.1:9/b.m3u8", 9000, 9900);
        let mut recorder = Recorder { root: root.join("recordings"), busy: vec![] };
        assert!(!recorder.step(&db, 900).unwrap());
        assert!(recorder.step(&db, 2000 + AFTER).unwrap());
        assert_eq!(db.planned().unwrap().iter().map(|p| p.state).collect::<Vec<_>>(), [PlanState::Missed, PlanState::Waiting]);
        assert!(recorder.busy.is_empty());
        // Windows does not remove a file that is open.
        drop(db);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Needs VLC. PULSETV_STREAM=http://… records a real stream in place of the test film.
    #[test]
    #[ignore]
    fn records_by_itself() {
        let (root, db) = scratch("planned");
        let start = now();
        let film = || url::Url::from_file_path(std::path::absolute("tests/tracks.mp4").unwrap()).unwrap().into();
        plan(&db, &std::env::var("PULSETV_STREAM").unwrap_or_else(|_| film()), start, start + 600);
        let mut recorder = Recorder { root: root.join("it's, a \"test\""), busy: vec![] };
        let until = Instant::now() + Duration::from_secs(25);
        while Instant::now() < until && recorder.busy.first().is_none_or(|b| b.size < 100_000) {
            recorder.step(&db, now()).unwrap();
            std::thread::sleep(Duration::from_millis(500));
        }
        assert_eq!(db.planned().unwrap()[0].state, PlanState::Busy);
        let dir = recorder.busy[0].dir.clone();
        assert!(recording::list(&recorder.root, &[&dir]).is_empty());
        assert!(recorder.step(&db, start + 600 + AFTER).unwrap());
        assert!(db.planned().unwrap().is_empty() && recorder.busy.is_empty());
        let found = recording::list(&recorder.root, &[]);
        assert_eq!(found[0].item.name, "News 24, Late show");
        println!("{} bytes in {}", found[0].size, found[0].item.url);
        drop(db);
        if std::env::var_os("PULSETV_KEEP").is_none() {
            std::fs::remove_dir_all(&root).unwrap();
        }
    }
}
