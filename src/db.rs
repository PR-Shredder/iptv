//! Datamodel en SQLite-opslag.

use crate::{intro, language};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params, params_from_iter, types::Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Kind {
    #[default]
    Live,
    Movie,
    Series,
    Episode,
}

/// A live channel, film, series or episode.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    /// Survives a playlist refresh; favorites and progress refer to it.
    pub key: String,
    pub kind: Kind,
    pub name: String,
    pub group: String,
    pub logo: Option<String>,
    /// Empty for an Xtream series: its episodes are fetched when it is opened.
    pub url: String,
    pub tvg_id: Option<String>,
    pub remote_id: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    /// 0 until stored.
    pub id: i64,
    pub name: String,
    pub is_xtream: bool,
    /// M3U: http(s) URL or local file path. Xtream: server address.
    pub source: String,
    pub username: String,
    // shortcut: plain text in app-private storage, use the OS keystore if the database is ever synced or exported
    pub password: String,
    pub epg_url: Option<String>,
    pub refreshed: i64,
    pub epg_refreshed: i64,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub id: i64,
    pub name: String,
}

/// Times are Unix seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    /// Lower-case XMLTV channel id.
    pub tvg_id: String,
    pub start: i64,
    pub end: i64,
    pub title: String,
    pub description: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlanState {
    Waiting,
    Busy,
    /// The app was closed, or the channel gave nothing.
    Missed,
}

/// A programme to record.
#[derive(Clone, Debug)]
pub struct Planned {
    pub id: i64,
    pub playlist: i64,
    /// Of the channel, like `url`.
    pub key: String,
    pub channel: String,
    pub url: String,
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub state: PlanState,
    /// While busy: the folder it is written to.
    pub dir: std::path::PathBuf,
}

impl Program {
    /// How much of it is over, from 0 to 1.
    pub fn part(&self, at: i64) -> f32 {
        ((at - self.start) as f32 / (self.end - self.start).max(1) as f32).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Filter {
    #[default]
    All,
    Favorites,
    Recent,
}

/// The order of favorites.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Order {
    /// What is watched most and most recently comes first; it learns that by itself.
    #[default]
    Liked,
    Latest,
    Name,
}

/// How far something was watched, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Watched {
    pub position: i64,
    pub length: i64,
    pub at: i64,
}

impl Watched {
    /// The last 5% counts as finished.
    pub fn is_finished(&self) -> bool {
        self.position * 100 >= self.length * 95
    }

    pub fn part(&self) -> f32 {
        if self.is_finished() { 1.0 } else { self.position as f32 / self.length.max(1) as f32 }
    }
}

fn from_bytes(bytes: &[u8]) -> Vec<u64> {
    bytes.as_chunks().0.iter().map(|look| u64::from_le_bytes(*look)).collect()
}

pub struct Query<'a> {
    pub playlist: i64,
    pub profile: i64,
    pub kind: Kind,
    pub search: &'a str,
    pub group: Option<&'a str>,
    /// A code from the language module.
    pub language: Option<&'a str>,
    pub filter: Filter,
    pub order: Order,
}

pub struct Db(Connection);

/// In seconds.
const HALF_LIFE: f64 = 14.0 * 86_400.0;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS profile (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS playlist (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, is_xtream INTEGER NOT NULL,
  source TEXT NOT NULL, username TEXT NOT NULL, password TEXT NOT NULL, epg_url TEXT, refreshed INTEGER NOT NULL, epg_refreshed INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS item (id INTEGER PRIMARY KEY, playlist INTEGER NOT NULL, kind INTEGER NOT NULL, key TEXT NOT NULL, name TEXT NOT NULL,
  search_name TEXT NOT NULL, grp TEXT NOT NULL, logo TEXT, url TEXT NOT NULL, tvg_id TEXT, remote_id TEXT, description TEXT, lang TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS item_name ON item (playlist, kind, search_name);
CREATE INDEX IF NOT EXISTS item_group ON item (playlist, kind, grp);
CREATE INDEX IF NOT EXISTS item_key ON item (key);
CREATE TABLE IF NOT EXISTS program (playlist INTEGER NOT NULL, tvg_id TEXT NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL,
  title TEXT NOT NULL, description TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS program_time ON program (playlist, tvg_id, start);
CREATE TABLE IF NOT EXISTS favorite (profile INTEGER NOT NULL, key TEXT NOT NULL, PRIMARY KEY (profile, key)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS progress (profile INTEGER NOT NULL, key TEXT NOT NULL, position INTEGER NOT NULL, duration INTEGER NOT NULL,
  watched INTEGER NOT NULL, PRIMARY KEY (profile, key)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS liking (profile INTEGER NOT NULL, key TEXT NOT NULL, score REAL NOT NULL, PRIMARY KEY (profile, key)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS setting (name TEXT PRIMARY KEY, value INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS look (key TEXT NOT NULL, episode TEXT NOT NULL, looks BLOB NOT NULL, PRIMARY KEY (key, episode));
CREATE TABLE IF NOT EXISTS planned (id INTEGER PRIMARY KEY AUTOINCREMENT, playlist INTEGER NOT NULL, key TEXT NOT NULL, channel TEXT NOT NULL,
  url TEXT NOT NULL, title TEXT NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL, state INTEGER NOT NULL DEFAULT 0, dir TEXT NOT NULL DEFAULT '',
  UNIQUE (key, start));
INSERT INTO profile (name) SELECT 'Me' WHERE NOT EXISTS (SELECT 1 FROM profile);
";

const ITEM_COLUMNS: &str = "i.key, i.kind, i.name, i.grp, i.logo, i.url, i.tvg_id, i.remote_id, i.description";

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Lower case without accents, so "cafe" finds "Café".
pub fn normalize(text: &str) -> String {
    text.trim().nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

pub fn make_key(playlist: i64, item: &Item) -> String {
    format!("{playlist}|{}|{}", item.kind as i64, item.remote_id.as_deref().unwrap_or(&item.url))
}

fn read_item(row: &Row) -> rusqlite::Result<Item> {
    Ok(Item {
        key: row.get(0)?,
        kind: match row.get(1)? {
            0 => Kind::Live,
            1 => Kind::Movie,
            2 => Kind::Series,
            _ => Kind::Episode,
        },
        name: row.get(2)?,
        group: row.get(3)?,
        logo: row.get(4)?,
        url: row.get(5)?,
        tvg_id: row.get(6)?,
        remote_id: row.get(7)?,
        description: row.get(8)?,
    })
}

fn read_program(row: &Row) -> rusqlite::Result<Program> {
    Ok(Program { tvg_id: row.get(0)?, start: row.get(1)?, end: row.get(2)?, title: row.get(3)?, description: row.get(4)? })
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        // The interface reads while an import thread writes through its own connection.
        db.busy_timeout(Duration::from_secs(30))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.execute_batch(SCHEMA)?;
        let mut db = Self(db);
        db.add_languages()?;
        Ok(db)
    }

    /// Lists stored before 0.3.1 have no language yet.
    fn add_languages(&mut self) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let known: bool = tx.query_row("SELECT count(*) FROM pragma_table_info('item') WHERE name='lang'", [], |r| r.get(0))?;
        if !known {
            tx.execute("ALTER TABLE item ADD COLUMN lang TEXT NOT NULL DEFAULT ''", [])?;
            let mut read = tx.prepare("SELECT id, name, grp FROM item")?;
            let mut write = tx.prepare("UPDATE item SET lang=? WHERE id=?")?;
            let items: Vec<(i64, String, String)> = read.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
            for (id, name, group) in items {
                let lang = language::detect(&name, &group);
                if !lang.is_empty() {
                    write.execute(params![lang, id])?;
                }
            }
        }
        tx.execute("CREATE INDEX IF NOT EXISTS item_lang ON item (playlist, kind, lang)", [])?;
        Ok(tx.commit()?)
    }

    fn list<T>(&self, sql: &str, args: impl rusqlite::Params, read: fn(&Row) -> rusqlite::Result<T>) -> Result<Vec<T>> {
        Ok(self.0.prepare_cached(sql)?.query_map(args, read)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn setting(&self, name: &str) -> Result<i64> {
        Ok(self.0.query_row("SELECT value FROM setting WHERE name=?", [name], |r| r.get(0)).optional()?.unwrap_or(0))
    }

    /// Empty until stored.
    pub fn text_setting(&self, name: &str) -> Result<String> {
        Ok(self.0.query_row("SELECT CAST(value AS TEXT) FROM setting WHERE name=?", [name], |r| r.get(0)).optional()?.unwrap_or_default())
    }

    pub fn set_setting(&self, name: &str, value: impl rusqlite::ToSql) -> Result<()> {
        self.0.execute("INSERT OR REPLACE INTO setting VALUES (?,?)", params![name, value])?;
        Ok(())
    }

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        self.list("SELECT id, name FROM profile ORDER BY id", [], |r| Ok(Profile { id: r.get(0)?, name: r.get(1)? }))
    }

    pub fn add_profile(&self, name: &str) -> Result<()> {
        self.0.execute("INSERT INTO profile (name) VALUES (?)", [name])?;
        Ok(())
    }

    pub fn delete_profile(&mut self, id: i64) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM favorite WHERE profile=?", [id])?;
        tx.execute("DELETE FROM progress WHERE profile=?", [id])?;
        tx.execute("DELETE FROM liking WHERE profile=?", [id])?;
        tx.execute("DELETE FROM profile WHERE id=?", [id])?;
        Ok(tx.commit()?)
    }

    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        self.list(
            "SELECT id, name, is_xtream, source, username, password, epg_url, refreshed, epg_refreshed FROM playlist ORDER BY id",
            [],
            |r| {
                Ok(Playlist {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    is_xtream: r.get(2)?,
                    source: r.get(3)?,
                    username: r.get(4)?,
                    password: r.get(5)?,
                    epg_url: r.get(6)?,
                    refreshed: r.get(7)?,
                    epg_refreshed: r.get(8)?,
                })
            },
        )
    }

    /// Stores the playlist and replaces all its items, or changes nothing at all.
    pub fn save_playlist(&mut self, p: &mut Playlist, items: &[Item]) -> Result<()> {
        let tx = self.0.transaction()?;
        let id = (p.id != 0).then_some(p.id);
        tx.execute(
            "INSERT INTO playlist (id, name, is_xtream, source, username, password, epg_url, refreshed, epg_refreshed) VALUES (?,?,?,?,?,?,?,?,?)
             ON CONFLICT (id) DO UPDATE SET epg_url=excluded.epg_url, refreshed=excluded.refreshed",
            params![id, p.name, p.is_xtream, p.source, p.username, p.password, p.epg_url, p.refreshed, p.epg_refreshed],
        )?;
        let id = id.unwrap_or_else(|| tx.last_insert_rowid());
        tx.execute("DELETE FROM item WHERE playlist=?", [id])?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO item (playlist, kind, key, name, search_name, grp, logo, url, tvg_id, remote_id, description, lang) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            )?;
            for i in items {
                insert.execute(params![
                    id, i.kind as i64, make_key(id, i), i.name, normalize(&i.name), i.group, i.logo, i.url, i.tvg_id, i.remote_id, i.description,
                    language::detect(&i.name, &i.group)
                ])?;
            }
        }
        tx.commit()?;
        p.id = id;
        Ok(())
    }

    pub fn delete_playlist(&mut self, id: i64) -> Result<()> {
        // Ids are never reused (AUTOINCREMENT), and every key starts with one.
        let prefix = format!("{id}|");
        let tx = self.0.transaction()?;
        for table in ["favorite", "progress", "liking", "look"] {
            tx.execute(&format!("DELETE FROM {table} WHERE substr(key, 1, ?)=?"), params![prefix.len() as i64, prefix])?;
        }
        for table in ["program", "item", "planned"] {
            tx.execute(&format!("DELETE FROM {table} WHERE playlist=?"), [id])?;
        }
        tx.execute("DELETE FROM playlist WHERE id=?", [id])?;
        Ok(tx.commit()?)
    }

    pub fn find(&self, q: &Query, offset: usize, limit: usize) -> Result<Vec<Item>> {
        let mut sql = format!("SELECT {ITEM_COLUMNS} FROM item i ");
        let mut args: Vec<Value> = vec![];
        if q.filter != Filter::All {
            let table = if q.filter == Filter::Favorites { "favorite" } else { "progress" };
            sql += &format!("JOIN {table} x ON x.key=i.key AND x.profile=? ");
            args.push(q.profile.into());
            if q.filter == Filter::Favorites {
                sql += "LEFT JOIN liking l ON l.key=i.key AND l.profile=x.profile LEFT JOIN progress p ON p.key=i.key AND p.profile=x.profile ";
            }
        }
        sql += "WHERE i.playlist=? AND i.kind=? ";
        args.extend([q.playlist.into(), (q.kind as i64).into()]);
        if let Some(group) = q.group {
            sql += "AND i.grp=? ";
            args.push(group.to_owned().into());
        }
        if let Some(language) = q.language {
            sql += "AND i.lang=? ";
            args.push(language.to_owned().into());
        }
        let search = normalize(q.search);
        if !search.is_empty() {
            sql += "AND instr(i.search_name, ?)>0 ";
            args.push(search.clone().into());
        }
        // Without a search the provider's own order is kept.
        sql += match (q.filter, search.is_empty()) {
            (Filter::Recent, _) => "ORDER BY x.watched DESC, i.id ",
            (Filter::Favorites, _) => match q.order {
                Order::Liked => "ORDER BY l.score IS NULL, l.score DESC, p.watched IS NULL, p.watched DESC, i.search_name, i.id ",
                Order::Latest => "ORDER BY p.watched IS NULL, p.watched DESC, i.search_name, i.id ",
                Order::Name => "ORDER BY i.search_name, i.id ",
            },
            (_, false) => "ORDER BY i.search_name, i.id ",
            _ => "ORDER BY i.id ",
        };
        sql += "LIMIT ? OFFSET ?";
        args.extend([(limit as i64).into(), (offset as i64).into()]);
        self.list(&sql, params_from_iter(args), read_item)
    }

    /// The categories, with a language only those that have something in it.
    pub fn groups(&self, playlist: i64, kind: Kind, language: Option<&str>) -> Result<Vec<String>> {
        self.list(
            "SELECT DISTINCT grp FROM item WHERE playlist=?1 AND kind=?2 AND grp<>'' AND (?3 IS NULL OR lang=?3) ORDER BY grp",
            params![playlist, kind as i64, language],
            |r| r.get(0),
        )
    }

    /// The groups that the favorites come from.
    pub fn favorite_groups(&self, playlist: i64, profile: i64, kind: Kind) -> Result<Vec<String>> {
        self.list(
            "SELECT DISTINCT i.grp FROM item i JOIN favorite x ON x.key=i.key AND x.profile=? WHERE i.playlist=? AND i.kind=? AND i.grp<>'' ORDER BY i.grp",
            params![profile, playlist, kind as i64],
            |r| r.get(0),
        )
    }

    /// Something was watched for this many minutes, at this time in seconds. Every two weeks it counts for half as much.
    pub fn watched_for(&self, profile: i64, key: &str, minutes: f64, at: i64) -> Result<()> {
        // Kept as the logarithm of the sum, seen from a fixed moment: then the order stays right while time passes.
        let moment = at as f64 / HALF_LIFE;
        let old: Option<f64> = self.0.query_row("SELECT score FROM liking WHERE profile=? AND key=?", params![profile, key], |r| r.get(0)).optional()?;
        let score = moment + ((minutes / 30.0).clamp(0.1, 4.0) + old.map_or(0.0, |old| (old - moment).exp2())).log2();
        self.0.execute("INSERT OR REPLACE INTO liking VALUES (?,?,?)", params![profile, key, score])?;
        Ok(())
    }

    /// The codes of the languages in this list, the most common first.
    pub fn languages(&self, playlist: i64, kind: Kind) -> Result<Vec<String>> {
        self.list(
            "SELECT lang FROM item WHERE playlist=? AND kind=? AND lang<>'' GROUP BY lang ORDER BY count(*) DESC, lang",
            params![playlist, kind as i64],
            |r| r.get(0),
        )
    }

    /// Live channels that have at least one programme in the guide.
    pub fn with_guide(&self, playlist: i64) -> Result<Vec<Item>> {
        self.list(
            &format!(
                "SELECT {ITEM_COLUMNS} FROM item i WHERE i.playlist=?1 AND i.kind=0
                 AND lower(i.tvg_id) IN (SELECT DISTINCT tvg_id FROM program WHERE playlist=?1) ORDER BY i.id"
            ),
            [playlist],
            read_item,
        )
    }

    pub fn wanted_ids(&self, playlist: i64) -> Result<HashSet<String>> {
        let ids: Vec<String> =
            self.list("SELECT DISTINCT tvg_id FROM item WHERE playlist=? AND kind=0 AND tvg_id<>''", [playlist], |r| r.get(0))?;
        Ok(ids.iter().map(|id| id.to_ascii_lowercase()).collect())
    }

    pub fn replace_guide(&mut self, playlist: i64, programs: &[Program]) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM program WHERE playlist=?", [playlist])?;
        {
            let mut insert = tx.prepare("INSERT INTO program VALUES (?,?,?,?,?,?)")?;
            for p in programs {
                insert.execute(params![playlist, p.tvg_id, p.start, p.end, p.title, p.description])?;
            }
        }
        tx.execute("UPDATE playlist SET epg_refreshed=? WHERE id=?", params![now(), playlist])?;
        Ok(tx.commit()?)
    }

    /// Title of the current programme per channel id.
    pub fn on_now(&self, playlist: i64, at: i64) -> Result<HashMap<String, Program>> {
        let rows = self.list(
            "SELECT tvg_id, start, end, title, description FROM program WHERE playlist=?1 AND start<=?2 AND end>?2",
            params![playlist, at],
            read_program,
        )?;
        Ok(rows.into_iter().map(|p| (p.tvg_id.clone(), p)).collect())
    }

    pub fn programs(&self, playlist: i64, tvg_id: &str, from: i64, to: i64) -> Result<Vec<Program>> {
        self.list(
            "SELECT tvg_id, start, end, title, description FROM program WHERE playlist=? AND tvg_id=? AND start<? AND end>? ORDER BY start",
            params![playlist, tvg_id.to_ascii_lowercase(), to, from],
            read_program,
        )
    }

    /// What is on now or later with this in its title, soonest first, each with the first channel that has it.
    // shortcut: accented capitals only match as typed, add a search column like item has if that is missed
    pub fn find_programs(&self, playlist: i64, search: &str, at: i64) -> Result<Vec<(Item, Program)>> {
        let programs = self.list(
            "SELECT tvg_id, start, end, title, description FROM program WHERE playlist=?1 AND end>?2 AND instr(lower(title), lower(?3))>0 ORDER BY start LIMIT 200",
            params![playlist, at, search.trim()],
            read_program,
        )?;
        let ids: HashSet<&str> = programs.iter().map(|p| p.tvg_id.as_str()).collect();
        let channels = self.list(
            &format!(
                "SELECT {ITEM_COLUMNS} FROM item i WHERE i.playlist=? AND i.kind=0
                 AND lower(i.tvg_id) IN (SELECT value FROM json_each(?)) ORDER BY i.id DESC"
            ),
            params![playlist, serde_json::to_string(&ids)?],
            read_item,
        )?;
        // The first channel is read last, so it stays.
        let channels: HashMap<String, Item> = channels.into_iter().filter_map(|c| Some((c.tvg_id.as_ref()?.to_ascii_lowercase(), c))).collect();
        Ok(programs.into_iter().filter_map(|p| Some((channels.get(&p.tvg_id)?.clone(), p))).collect())
    }

    /// Planning something that was missed or already planned starts afresh.
    pub fn plan(&self, playlist: i64, channel: &Item, p: &Program) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO planned (playlist, key, channel, url, title, start, end) VALUES (?,?,?,?,?,?,?)",
            params![playlist, channel.key, channel.name, channel.url, p.title, p.start, p.end],
        )?;
        Ok(())
    }

    pub fn planned(&self) -> Result<Vec<Planned>> {
        self.list("SELECT id, playlist, key, channel, url, title, start, end, state, dir FROM planned ORDER BY start, id", [], |r| {
            Ok(Planned {
                id: r.get(0)?,
                playlist: r.get(1)?,
                key: r.get(2)?,
                channel: r.get(3)?,
                url: r.get(4)?,
                title: r.get(5)?,
                start: r.get(6)?,
                end: r.get(7)?,
                state: match r.get(8)? {
                    0 => PlanState::Waiting,
                    1 => PlanState::Busy,
                    _ => PlanState::Missed,
                },
                dir: r.get::<_, String>(9)?.into(),
            })
        })
    }

    pub fn set_plan(&self, id: i64, state: PlanState, dir: &Path) -> Result<()> {
        self.0.execute("UPDATE planned SET state=?, dir=? WHERE id=?", params![state as i64, dir.to_string_lossy(), id])?;
        Ok(())
    }

    pub fn cancel_plan(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM planned WHERE id=?", [id])?;
        Ok(())
    }

    pub fn favorites(&self, profile: i64) -> Result<HashSet<String>> {
        Ok(self.list("SELECT key FROM favorite WHERE profile=?", [profile], |r| r.get(0))?.into_iter().collect())
    }

    pub fn set_favorite(&self, profile: i64, key: &str, on: bool) -> Result<()> {
        let sql = if on { "INSERT OR IGNORE INTO favorite VALUES (?,?)" } else { "DELETE FROM favorite WHERE profile=? AND key=?" };
        self.0.execute(sql, params![profile, key])?;
        Ok(())
    }

    /// Where to resume, in milliseconds. The last 5% counts as finished, so it starts over.
    pub fn resume_position(&self, profile: i64, key: &str) -> Result<i64> {
        let found: Option<(i64, i64)> = self
            .0
            .query_row("SELECT position, duration FROM progress WHERE profile=? AND key=?", params![profile, key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        Ok(found.filter(|(position, duration)| position * 100 < duration * 95).map_or(0, |(position, _)| position))
    }

    /// Everything this profile has started, by key.
    pub fn watched(&self, profile: i64) -> Result<HashMap<String, Watched>> {
        let rows = self.list("SELECT key, position, duration, watched FROM progress WHERE profile=? AND duration>0", [profile], |r| {
            Ok((r.get(0)?, Watched { position: r.get(1)?, length: r.get(2)?, at: r.get(3)? }))
        })?;
        Ok(rows.into_iter().collect())
    }

    /// A title of this playlist, by its key.
    pub fn item(&self, playlist: i64, key: &str) -> Result<Option<Item>> {
        Ok(self.0.query_row(&format!("SELECT {ITEM_COLUMNS} FROM item i WHERE i.playlist=? AND i.key=? LIMIT 1"), params![playlist, key], read_item).optional()?)
    }

    /// The film or series watched last.
    pub fn last_title(&self, playlist: i64, profile: i64) -> Result<Option<Item>> {
        let sql = format!("SELECT {ITEM_COLUMNS} FROM item i JOIN progress x ON x.key=i.key AND x.profile=? WHERE i.playlist=? AND i.kind IN (?,?) ORDER BY x.watched DESC LIMIT 1");
        Ok(self.0.query_row(&sql, params![profile, playlist, Kind::Movie as i64, Kind::Series as i64], read_item).optional()?)
    }

    /// The intro of a season, as looks; empty when it is not known.
    pub fn intro(&self, season: &str) -> Result<Vec<u64>> {
        let looks: Option<Vec<u8>> = self.0.query_row("SELECT looks FROM look WHERE key=? AND episode=''", [season], |r| r.get(0)).optional()?;
        Ok(from_bytes(&looks.unwrap_or_default()))
    }

    /// Compares an episode with earlier ones, and keeps it for later ones while they have nothing in common.
    pub fn learn_intro(&self, season: &str, episode: &str, looks: &[u64]) -> Result<()> {
        let earlier = self.list("SELECT looks FROM look WHERE key=? AND episode NOT IN ('', ?) ORDER BY rowid DESC LIMIT 3", [season, episode], |r| r.get::<_, Vec<u8>>(0))?;
        let found = earlier.iter().find_map(|other| intro::shared(looks, &from_bytes(other)));
        let (name, looks) = found.as_ref().map_or((episode, looks), |intro| ("", intro));
        let bytes: Vec<u8> = looks.iter().flat_map(|look| look.to_le_bytes()).collect();
        self.0.execute("INSERT OR REPLACE INTO look VALUES (?,?,?)", params![season, name, bytes])?;
        // Once the intro is known, the episodes are no longer needed.
        let keep = if found.is_some() { 0 } else { 3 };
        self.0.execute("DELETE FROM look WHERE key=?1 AND episode<>'' AND rowid NOT IN (SELECT rowid FROM look WHERE key=?1 AND episode<>'' ORDER BY rowid DESC LIMIT ?2)", params![season, keep])?;
        Ok(())
    }

    pub fn save_progress(&self, profile: i64, key: &str, position: i64, duration: i64) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO progress VALUES (?,?,?,?,?)",
            params![profile, key, position, duration, chrono::Utc::now().timestamp_millis()],
        )?;
        Ok(())
    }
}
