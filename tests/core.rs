use flate2::{Compression, write::GzEncoder};
use mijn_iptv::db::{Db, Filter, Item, Kind, Order, Playlist, Query, now};
use mijn_iptv::{import, m3u, xtream};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const M3U: &str = "\u{feff}#EXTM3U x-tvg-url=\"BASE/gids.xml.gz,http://epg.test/b.xml\"\r
#EXTINF:-1 tvg-id=\"een.nl\" tvg-logo=\"http://img.test/1.png\" group-title=\"Nieuws, sport\",Café Eén, extra\r
#EXTVLCOPT:network-caching=1000\r
http://tv.test/live/1.m3u8\r
#EXTINF:-1 tvg-logo=\"file:///etc/passwd\",Camera\r
#EXTGRP:Buiten\r
rtsp://cam.test/stream\r
#EXTINF:-1,Kwaad\r
file:///etc/passwd\r
#EXTINF:5400,Film Zonder Naam\r
http://tv.test/movie/a/b/9.mkv\r
#EXTINF:0,Serie S01 E02\r
http://tv.test/x/10.mp4\r
";

type Pages = Arc<Mutex<HashMap<String, Vec<u8>>>>;

/// A tiny web server; unknown paths give 404.
fn serve() -> (String, Pages) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let pages = Pages::default();
    let shared = pages.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let path = lines.next().unwrap().unwrap().split(' ').nth(1).unwrap().to_owned();
            while !lines.next().unwrap().unwrap().is_empty() {}
            let body = shared.lock().unwrap().get(&path).cloned();
            let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
            let body = body.unwrap_or_default();
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    (base, pages)
}

fn open(name: &str) -> Db {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(dir.join(format!("{name}.db{suffix}")));
    }
    Db::open(&dir.join(format!("{name}.db"))).unwrap()
}

fn import_m3u(db: &mut Db) -> (Playlist, String, Pages) {
    let (base, pages) = serve();
    pages.lock().unwrap().insert("/lijst.m3u".into(), M3U.replace("BASE", &base).into_bytes());
    let mut playlist = Playlist { name: "test".into(), source: format!("{base}/lijst.m3u"), ..Default::default() };
    assert_eq!(import::import_playlist(db, &mut playlist).unwrap(), 4);
    (playlist, base, pages)
}

fn live(playlist: &Playlist) -> Query<'static> {
    Query { playlist: playlist.id, profile: 1, kind: Kind::Live, search: "", group: None, language: None, filter: Filter::All, order: Order::Liked }
}

fn names(items: &[Item]) -> Vec<&str> {
    items.iter().map(|i| i.name.as_str()).collect()
}

#[test]
fn parses_m3u() {
    let (items, epg) = m3u::parse(M3U.replace("BASE", "http://epg.test").as_bytes()).unwrap();
    assert_eq!(epg.as_deref(), Some("http://epg.test/gids.xml.gz"));
    assert_eq!(names(&items), ["Café Eén, extra", "Camera", "Film Zonder Naam", "Serie S01 E02"]);
    assert_eq!(items.iter().map(|i| i.kind).collect::<Vec<_>>(), [Kind::Live, Kind::Live, Kind::Movie, Kind::Series]);
    assert_eq!(items.iter().map(|i| i.group.as_str()).collect::<Vec<_>>(), ["Nieuws, sport", "Buiten", "", ""]);
    assert_eq!(items[0].tvg_id.as_deref(), Some("een.nl"));
    assert_eq!(items[1].logo, None);
}

#[test]
fn rejects_a_single_hls_stream() {
    assert!(m3u::parse(&b"#EXTM3U\n#EXT-X-VERSION:3\nseg.ts"[..]).is_err());
}

#[test]
fn checks_typed_addresses() {
    assert_eq!(import::normalize_url(" server.nl:8080/ ").unwrap(), "http://server.nl:8080");
    assert!(import::normalize_url("file:///etc/passwd").is_err());
    assert!(import::normalize_url("").is_err());
}

#[test]
fn searches_and_keeps_favorites_after_refresh() {
    let mut db = open("favorites");
    let (mut playlist, ..) = import_m3u(&mut db);
    let found = db.find(&Query { search: "CAFE een", ..live(&playlist) }, 0, 10).unwrap();
    assert_eq!(names(&found), ["Café Eén, extra"]);
    assert_eq!(names(&db.find(&Query { group: Some("Buiten"), ..live(&playlist) }, 0, 10).unwrap()), ["Camera"]);
    assert_eq!(db.groups(playlist.id, Kind::Live, None).unwrap(), ["Buiten", "Nieuws, sport"]);

    db.set_favorite(1, &found[0].key, true).unwrap();
    db.set_favorite(1, &found[0].key, true).unwrap();
    import::import_playlist(&mut db, &mut playlist).unwrap();
    let favorites = |profile| db.find(&Query { filter: Filter::Favorites, profile, ..live(&playlist) }, 0, 10).unwrap();
    assert_eq!(names(&favorites(1)), ["Café Eén, extra"]);
    assert!(favorites(2).is_empty());

    db.delete_playlist(playlist.id).unwrap();
    assert!(db.favorites(1).unwrap().is_empty());
    assert!(db.find(&live(&playlist), 0, 10).unwrap().is_empty());
}

#[test]
fn failed_refresh_keeps_channels() {
    let mut db = open("failed");
    let (mut playlist, _, pages) = import_m3u(&mut db);
    pages.lock().unwrap().insert("/lijst.m3u".into(), b"<html>storing</html>".to_vec());
    assert!(import::import_playlist(&mut db, &mut playlist).is_err());
    pages.lock().unwrap().clear();
    let error = import::import_playlist(&mut db, &mut playlist).unwrap_err();
    assert_eq!(error.to_string(), "The server returned an error (404).");
    assert_eq!(db.find(&live(&playlist), 0, 10).unwrap().len(), 2);
}

#[test]
fn favorites_learn_what_is_watched() {
    let mut db = open("liking");
    let (mut playlist, _, pages) = import_m3u(&mut db);
    let list = "#EXTM3U\n#EXTINF:-1 group-title=\"A\",Anna\nhttp://x/1\n#EXTINF:-1 group-title=\"B\",Bert\nhttp://x/2\n#EXTINF:-1 group-title=\"A\",Carla\nhttp://x/3\n#EXTINF:-1 group-title=\"C\",Dirk\nhttp://x/4\n";
    pages.lock().unwrap().insert("/lijst.m3u".into(), list.as_bytes().to_vec());
    import::import_playlist(&mut db, &mut playlist).unwrap();
    let items = db.find(&live(&playlist), 0, 10).unwrap();
    let key = |name: &str| items.iter().find(|i| i.name == name).unwrap().key.clone();
    for name in ["Anna", "Bert", "Carla"] {
        db.set_favorite(1, &key(name), true).unwrap();
    }
    let order = |db: &Db, order| names(&db.find(&Query { filter: Filter::Favorites, order, ..live(&playlist) }, 0, 10).unwrap()).into_iter().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(order(&db, Order::Liked), ["Anna", "Bert", "Carla"], "nothing known yet");
    let (day, now) = (86_400, 1_800_000_000);
    // Carla a lot, a month ago; Bert once, today; what is no favorite does not show up.
    (0..6).for_each(|i| db.watched_for(1, &key("Carla"), 60.0, now - (30 + i) * day).unwrap());
    db.watched_for(1, &key("Bert"), 30.0, now).unwrap();
    db.watched_for(1, &key("Dirk"), 120.0, now).unwrap();
    assert_eq!(order(&db, Order::Liked), ["Carla", "Bert", "Anna"]);
    // Two more evenings with Bert, and he is first.
    (0..2).for_each(|_| db.watched_for(1, &key("Bert"), 60.0, now).unwrap());
    assert_eq!(order(&db, Order::Liked), ["Bert", "Carla", "Anna"]);
    db.save_progress(1, &key("Anna"), 0, 0).unwrap();
    assert_eq!(order(&db, Order::Latest), ["Anna", "Bert", "Carla"]);
    assert_eq!(order(&db, Order::Name), ["Anna", "Bert", "Carla"]);
    assert_eq!(db.favorite_groups(playlist.id, 1, Kind::Live).unwrap(), ["A", "B"]);
}

#[test]
fn imports_gzipped_guide() {
    let mut db = open("guide");
    let (playlist, _, pages) = import_m3u(&mut db);
    let at = |hours: i64| chrono::DateTime::from_timestamp(now() + hours * 3600, 0).unwrap().format("%Y%m%d%H%M%S +0000").to_string();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE tv SYSTEM "xmltv.dtd">
        <tv><channel id="EEN.nl"><display-name>Een</display-name></channel>
        <programme start="{}" stop="{}" channel="EEN.nl"><title lang="nl">Journaal &amp; weer</title><sub-title>x</sub-title><desc>Uitleg</desc><credits><actor>A</actor></credits></programme>
        <programme start="{}" stop="{}" channel="EEN.nl"><title>Straks</title></programme>
        <programme start="{}" stop="{}" channel="onbekend"><title>Nee</title></programme>
        <programme start="{}" stop="{}" channel="EEN.nl"><title>Te ver</title></programme></tv>"#,
        at(-1), at(1), at(1), at(2), at(-1), at(1), at(500), at(501)
    );
    let mut gzip = GzEncoder::new(vec![], Compression::fast());
    gzip.write_all(xml.as_bytes()).unwrap();
    pages.lock().unwrap().insert("/gids.xml.gz".into(), gzip.finish().unwrap());

    assert_eq!(import::import_guide(&mut db, &playlist).unwrap(), 2);
    assert_eq!(db.on_now(playlist.id, now()).unwrap()["een.nl"].title, "Journaal & weer");
    let programs = db.programs(playlist.id, "een.NL", now() - 86_400, now() + 86_400).unwrap();
    assert_eq!(programs.iter().map(|p| (p.title.as_str(), p.description.as_str())).collect::<Vec<_>>(), [("Journaal & weer", "Uitleg"), ("Straks", "")]);
    assert_eq!(names(&db.with_guide(playlist.id).unwrap()), ["Café Eén, extra"]);

    let found = db.find_programs(playlist.id, "STRAKS", now()).unwrap();
    assert_eq!(found.iter().map(|(c, p)| (c.name.as_str(), p.title.as_str())).collect::<Vec<_>>(), [("Café Eén, extra", "Straks")]);
    assert!(db.find_programs(playlist.id, "straks", now() + 86_400).unwrap().is_empty());
    for _ in 0..2 {
        db.plan(playlist.id, &found[0].0, &found[0].1).unwrap();
    }
    let planned = db.planned().unwrap();
    assert_eq!(planned.iter().map(|p| (p.key.as_str(), p.title.as_str())).collect::<Vec<_>>(), [(found[0].0.key.as_str(), "Straks")]);
    db.cancel_plan(planned[0].id).unwrap();
    assert!(db.planned().unwrap().is_empty());
}

#[test]
fn xtream_login_channels_and_episodes() {
    let (base, pages) = serve();
    let page = |action: &str, json: &str| {
        pages.lock().unwrap().insert(format!("/player_api.php?username=jan&password=p%26w{action}"), json.as_bytes().to_vec());
    };
    page("", r#"{"user_info":{"auth":1,"status":"Active"}}"#);
    page("&action=get_live_categories", r#"[{"category_id":"3","category_name":"Sport"}]"#);
    page("&action=get_live_streams", r#"[{"stream_id":7,"name":"Sport 1","category_id":3,"epg_channel_id":null}]"#);
    page("&action=get_vod_categories", "[]");
    page("&action=get_vod_streams", r#"[{"stream_id":"8","name":"Film","container_extension":"mkv"}]"#);
    page("&action=get_series_categories", "{}");
    page("&action=get_series", r#"[{"series_id":9,"name":"Serie","plot":"Verhaal"}]"#);
    page(
        "&action=get_series_info&series_id=9",
        r#"{"info":{"plot":"Lang verhaal","releaseDate":"2021-03-04","genre":"Drama","rating":"7.84","backdrop_path":["http://t/breed.jpg"]},"episodes":{"10":[{"id":"91","title":"Slot","season":10}],"2":[{"id":"90","title":"Begin","season":2,"container_extension":"mp4","info":[]}]}}"#,
    );
    let mut db = open("xtream");
    let mut playlist =
        Playlist { is_xtream: true, source: base.clone(), username: "jan".into(), password: "p&w".into(), ..Default::default() };

    assert_eq!(import::import_playlist(&mut db, &mut playlist).unwrap(), 3);
    let channel = &db.find(&live(&playlist), 0, 10).unwrap()[0];
    assert_eq!((channel.group.as_str(), channel.url.as_str()), ("Sport", &*format!("{base}/live/jan/p%26w/7.m3u8")));
    let series = &db.find(&Query { kind: Kind::Series, ..live(&playlist) }, 0, 10).unwrap()[0];
    let info = xtream::info(&playlist, series).unwrap();
    assert_eq!((info.description.as_deref(), info.backdrop.as_deref()), (Some("Lang verhaal"), Some("http://t/breed.jpg")));
    assert_eq!((info.facts.join(" "), info.rating.as_deref()), ("2021 Drama".into(), Some("7.8")));
    let episodes = info.episodes;
    assert_eq!(names(&episodes), ["Begin", "Slot"]);
    assert_eq!((episodes[0].group.as_str(), episodes[0].url.as_str()), ("Season 2", &*format!("{base}/series/jan/p%26w/90.mp4")));

    page("", r#"{"user_info":{"auth":0}}"#);
    assert!(import::import_playlist(&mut db, &mut playlist).is_err());
}

#[test]
fn xtream_works_without_a_login() {
    let (base, pages) = serve();
    let page = |action: &str, json: &str| pages.lock().unwrap().insert(format!("/player_api.php?username=&password={action}"), json.as_bytes().to_vec());
    page("", r#"{"user_info":{"auth":1}}"#);
    page("&action=get_live_streams", r#"[{"stream_id":7,"name":"Sport 1"}]"#);
    for action in ["live_categories", "vod_categories", "vod_streams", "series_categories", "series"] {
        page(&format!("&action=get_{action}"), "[]");
    }
    let mut db = open("no-login");
    let mut playlist = Playlist { is_xtream: true, source: base.clone(), ..Default::default() };
    assert_eq!(import::import_playlist(&mut db, &mut playlist).unwrap(), 1);
    assert_eq!(db.find(&live(&playlist), 0, 10).unwrap()[0].url, format!("{base}/live///7.m3u8"));
}

#[test]
fn progress_resumes_until_finished() {
    let db = open("progress");
    db.save_progress(1, "a", 5000, 10000).unwrap();
    assert_eq!(db.resume_position(1, "a").unwrap(), 5000);
    db.save_progress(1, "a", 9900, 10000).unwrap();
    assert_eq!(db.resume_position(1, "a").unwrap(), 0);
    assert_eq!(db.resume_position(2, "a").unwrap(), 0);
}

#[test]
fn remembers_episodes_choices_and_intros() {
    let mut db = open("remembers");
    let (playlist, ..) = import_m3u(&mut db);
    db.save_progress(1, "1|3|a", 3000, 10000).unwrap();
    db.save_progress(1, "1|3|b", 9800, 10000).unwrap();
    db.save_progress(1, "1|2|series", 0, 0).unwrap();
    let watched = db.watched(1).unwrap();
    assert_eq!(watched.len(), 2);
    assert!((watched["1|3|a"].part() - 0.3).abs() < 0.001 && !watched["1|3|a"].is_finished() && watched["1|3|b"].is_finished());

    assert_eq!(db.text_setting("audio_language").unwrap(), "");
    db.set_setting("audio_language", "Dutch").unwrap();
    assert_eq!(db.text_setting("audio_language").unwrap(), "Dutch");

    let channel = db.find(&live(&playlist), 0, 1).unwrap().remove(0);
    assert_eq!(db.item(playlist.id, &channel.key).unwrap().unwrap().name, channel.name);
    assert!(db.item(playlist.id, "nothing").unwrap().is_none());

    let looks = |seed: u64, count: u64| (1..=count).map(|i| (seed * 1000 + i).wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_mul(0xD1B5_4A32_D192_ED03).rotate_left(i as u32 % 64)).collect::<Vec<_>>();
    let episode = |seed| [looks(seed, 80 + seed), looks(9, 100), looks(seed + 20, 200)].concat();
    let season = format!("{}|2|5|1", playlist.id);
    db.learn_intro(&season, "one", &episode(1)).unwrap();
    assert!(db.intro(&season).unwrap().is_empty());
    db.learn_intro(&season, "one", &episode(1)).unwrap();
    assert!(db.intro(&season).unwrap().is_empty(), "an episode is not compared with itself");
    db.learn_intro(&season, "two", &episode(2)).unwrap();
    assert_eq!(db.intro(&season).unwrap(), looks(9, 100));
    db.delete_playlist(playlist.id).unwrap();
    assert!(db.intro(&season).unwrap().is_empty());
}

#[test]
fn filters_on_language_also_in_an_older_database() {
    let mut db = open("language");
    let item = |name: &str, group: &str| Item { name: name.into(), group: group.into(), url: format!("http://t/{name}"), ..Default::default() };
    let mut playlist = Playlist::default();
    db.save_playlist(&mut playlist, &[item("Dune (TR)", "A"), item("Dune (DE)", "B"), item("Heat (TR)", "A"), item("Alien", "B")]).unwrap();
    let check = |db: &Db| {
        assert_eq!(db.languages(playlist.id, Kind::Live).unwrap(), ["TR", "DE"]);
        assert_eq!(names(&db.find(&Query { language: Some("TR"), ..live(&playlist) }, 0, 10).unwrap()), ["Dune (TR)", "Heat (TR)"]);
        assert_eq!(db.groups(playlist.id, Kind::Live, Some("TR")).unwrap(), ["A"]);
    };
    check(&db);
    drop(db);
    // As version 0.3.0 left it.
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("language.db");
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch("DROP INDEX item_lang; ALTER TABLE item DROP COLUMN lang;").unwrap();
    drop(old);
    check(&Db::open(&path).unwrap());
}

#[test]
fn searches_50000_channels_quickly() {
    let mut db = open("large");
    let items: Vec<_> = (0..50_000).map(|i| Item { name: format!("Zender {i}"), url: format!("http://t/{i}"), ..Default::default() }).collect();
    let mut playlist = Playlist::default();
    db.save_playlist(&mut playlist, &items).unwrap();
    let start = std::time::Instant::now();
    assert_eq!(db.find(&Query { search: "zender 49999", ..live(&playlist) }, 0, 100).unwrap().len(), 1);
    assert!(start.elapsed().as_millis() < 500, "Zoeken duurde {:?}", start.elapsed());
}
