//! Opnemen op de server zelf, als die dat kan (HSS): de app mag dan dicht. Gewone aanbieders kennen dit niet.

use crate::db::{Item, Kind, Playlist};
use crate::{import, xtream};
use anyhow::{Result, bail};
use serde_json::Value;

/// Broadcasts rarely keep to the second, and more often run late than early.
const BEFORE: i64 = 60;
const AFTER: i64 = 180;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Planned,
    Busy,
    /// Over, and being made into a film.
    Finishing,
    Ready,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Recording {
    pub id: String,
    pub state: State,
    pub title: String,
    pub channel: String,
    /// The `remote_id` of the channel.
    pub channel_id: Option<String>,
    pub start: i64,
    pub end: i64,
    pub size: u64,
    /// This viewer may stop and delete it.
    pub mine: bool,
    pub error: Option<String>,
    /// To watch it; only when it is ready.
    pub film: Option<Item>,
}

impl Recording {
    /// Is this programme (being) recorded with it?
    pub fn covers(&self, channel: &Item, start: i64, end: i64) -> bool {
        // What is on already may have begun before somebody pressed the button.
        let begins = self.state == State::Busy || self.state == State::Planned && self.start <= start;
        begins && self.channel_id.is_some() && self.channel_id == channel.remote_id && self.end >= end
    }
}

/// The recordings on the server; nothing when this server or this account can't record.
pub fn recordings(p: &Playlist) -> Result<Option<Vec<Recording>>> {
    // The normal answer to signing in tells it, so other providers never get a question they don't know.
    if !p.is_xtream || xtream::call(p, "")?["hss"]["may_record"] != true {
        return Ok(None);
    }
    let answer = ask(p, &[("action", "get_recordings")])?;
    Ok(Some(xtream::list(&answer["recordings"]).iter().filter_map(|v| read(p, v)).collect()))
}

fn read(p: &Playlist, v: &Value) -> Option<Recording> {
    let text = |name| xtream::text(v, name);
    let number = |name| v[name].as_i64().unwrap_or_default();
    let (id, title) = (text("id")?, text("title").unwrap_or_default());
    let state = match text("state")?.as_str() {
        "planned" => State::Planned,
        "recording" => State::Busy,
        "converting" => State::Finishing,
        "ready" => State::Ready,
        _ => State::Failed,
    };
    let film = text("vod_id").filter(|_| state == State::Ready).map(|film| Item {
        key: format!("server-recording:{}:{id}", p.id),
        kind: Kind::Movie,
        name: title.clone(),
        group: text("channel").unwrap_or_default(),
        url: xtream::stream_url(p, "movie", &film, "mp4"),
        ..Default::default()
    });
    Some(Recording { id, state, title, channel: text("channel").unwrap_or_default(), channel_id: text("stream_id"), start: number("start"), end: number("end"), size: number("bytes").max(0) as u64, mine: v["may_change"] == true, error: text("error"), film })
}

/// Records a programme, or from now on for two hours when nothing is known about what is on.
pub fn record(p: &Playlist, channel: &Item, programme: Option<(&str, i64, i64)>, now: i64) -> Result<()> {
    let (title, start, end) = programme.map_or((String::new(), now, now + 2 * 3600), |(title, start, end)| (title.to_owned(), start - BEFORE, end + AFTER));
    let mut form = vec![("action", "start_recording".to_owned()), ("stream_id", channel.remote_id.clone().unwrap_or_default()), ("title", title), ("end", end.to_string())];
    // Without a start it begins right away.
    if start > now {
        form.push(("start", start.to_string()));
    }
    ask(p, &form).map(drop)
}

/// Stops it, or takes it from the plan; `delete` also removes what is ready.
pub fn stop(p: &Playlist, id: &str, delete: bool) -> Result<()> {
    ask(p, &[("action", if delete { "delete_recording" } else { "stop_recording" }), ("id", id)]).map(drop)
}

/// The login goes along in the form, so it is not in an address that somebody writes down.
fn ask(p: &Playlist, form: &[(&str, impl AsRef<str>)]) -> Result<Value> {
    let login = [("username", p.username.as_str()), ("password", p.password.as_str())];
    let answer: Value = serde_json::from_reader(import::send(&format!("{}/player_api.php", p.source), login.into_iter().chain(form.iter().map(|(name, value)| (*name, value.as_ref()))))?)?;
    // The server tells in Dutch why not.
    if let Some(error) = xtream::text(&answer, "error") {
        bail!("{}{}.", error.chars().next().into_iter().flat_map(char::to_uppercase).collect::<String>(), error.chars().skip(1).collect::<String>().trim_end_matches('.'));
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    /// A server that gives these answers in turn, and returns what it was asked.
    fn serve(answers: Vec<(&'static str, &'static str)>) -> (Playlist, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let source = format!("http://{}", listener.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            answers
                .into_iter()
                .map(|(status, answer)| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let (mut head, mut length) = (String::new(), 0);
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).unwrap();
                        if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                            length = n.trim().parse().unwrap();
                        }
                        if line.trim().is_empty() {
                            break;
                        }
                        if head.is_empty() {
                            head = line.trim().to_owned();
                        }
                    }
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).unwrap();
                    format!("{head} | {}", String::from_utf8(body).unwrap())
                })
                .collect()
        });
        (Playlist { id: 7, is_xtream: true, source, username: "lynn".into(), password: "a b&c".into(), ..Default::default() }, asked)
    }

    fn channel() -> Item {
        Item { name: "Ham TV".into(), remote_id: Some("12".into()), ..Default::default() }
    }

    #[test]
    fn only_a_server_that_can_is_asked() {
        for answer in [r#"{"user_info":{"auth":1}}"#, r#"{"user_info":{"auth":1},"hss":{"may_record":false}}"#, "[]"] {
            let (p, asked) = serve(vec![("200 OK", answer)]);
            assert!(recordings(&p).unwrap().is_none());
            assert_eq!(asked.join().unwrap().len(), 1);
        }
        assert!(recordings(&Playlist { source: "http://127.0.0.1:1/list.m3u".into(), ..Default::default() }).unwrap().is_none());
    }

    #[test]
    fn reads_what_is_there() {
        let list = r#"{"may_record":true,"recordings":[
            {"id":"a","state":"planned","title":"Journaal","channel":"Ham TV","stream_id":12,"start":940,"end":2180,"vod_id":null,"may_change":true},
            {"id":"b","state":"ready","title":"Contest","channel":"Ham TV","stream_id":12,"start":1,"end":2,"bytes":5000000,"vod_id":31,"may_change":false},
            {"id":"c","state":"failed","title":"X","stream_id":null,"start":1,"end":2,"error":"de bron gaf geen beeld","may_change":true}]}"#;
        let (p, asked) = serve(vec![("200 OK", r#"{"hss":{"may_record":true}}"#), ("200 OK", list)]);
        let found = recordings(&p).unwrap().unwrap();
        assert_eq!(found.iter().map(|r| (r.state, r.mine)).collect::<Vec<_>>(), [(State::Planned, true), (State::Ready, false), (State::Failed, true)]);
        assert!(found[0].covers(&channel(), 1000, 2000) && !found[0].covers(&channel(), 2000, 3000) && !found[1].covers(&channel(), 1, 2));
        assert!(!found[0].covers(&Item { remote_id: Some("13".into()), ..Default::default() }, 1000, 2000));
        let busy = Recording { state: State::Busy, start: 1500, ..found[0].clone() };
        assert!(busy.covers(&channel(), 1000, 2000) && !busy.covers(&channel(), 1000, 3000));
        let film = found[1].film.as_ref().unwrap();
        assert!(film.url.ends_with("/movie/lynn/a%20b%26c/31.mp4") && found[0].film.is_none());
        let asked = asked.join().unwrap();
        assert!(asked[1].starts_with("POST /player_api.php HTTP") && asked[1].contains("password=a+b%26c") && asked[1].contains("action=get_recordings"));
    }

    #[test]
    fn records_now_and_later_and_says_why_not() {
        let (p, asked) = serve(vec![("200 OK", r#"{"ok":true}"#), ("200 OK", r#"{"ok":true}"#), ("200 OK", r#"{"ok":true}"#), ("409 Conflict", r#"{"ok":false,"error":"de schijf is bijna vol"}"#), ("200 OK", r#"{"ok":true}"#)]);
        record(&p, &channel(), None, 10_000).unwrap();
        record(&p, &channel(), Some(("Nu bezig", 9_000, 11_000)), 10_000).unwrap();
        record(&p, &channel(), Some(("Later", 20_000, 21_000)), 10_000).unwrap();
        assert_eq!(record(&p, &channel(), None, 10_000).unwrap_err().to_string(), "De schijf is bijna vol.");
        stop(&p, "a", true).unwrap();
        let asked = asked.join().unwrap();
        assert!(asked[0].contains("stream_id=12") && asked[0].contains("end=17200") && !asked[0].contains("start="));
        assert!(asked[1].contains("title=Nu+bezig") && asked[1].contains("end=11180") && !asked[1].contains("&start="));
        assert!(asked[2].contains("start=19940") && asked[2].contains("end=21180"));
        assert!(asked[4].contains("action=delete_recording") && asked[4].contains("id=a") && !asked.iter().any(|a| a.split(" | ").next().unwrap().contains("lynn")));
    }
}
