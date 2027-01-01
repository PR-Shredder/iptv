//! M3U/M3U8-afspeellijsten.

use crate::db::{Item, Kind};
use anyhow::{Result, bail};
use std::io::BufRead;
use url::Url;

const SCHEMES: [&str; 6] = ["http", "https", "rtsp", "rtmp", "rtp", "udp"];
const FILE_EXTENSIONS: [&str; 6] = [".mp4", ".mkv", ".avi", ".mov", ".m4v", ".webm"];

/// Returns the items and the guide address, when the list names one.
pub fn parse(mut reader: impl BufRead) -> Result<(Vec<Item>, Option<String>)> {
    let mut items = vec![];
    let mut epg_url = None;
    let mut group = String::new();
    let mut pending: Option<Item> = None;
    let mut bytes = vec![];
    while reader.read_until(b'\n', &mut bytes)? > 0 {
        // Lists are not always valid UTF-8.
        let text = String::from_utf8_lossy(&bytes);
        let line = text.trim_start_matches('\u{feff}').trim();
        if tag(line, "#EXTM3U").is_some() {
            // Some providers list several guides separated by commas; the first one is used.
            epg_url = attribute(line, "x-tvg-url").or(attribute(line, "url-tvg")).and_then(|v| http_url(v.split(',').next()?));
        } else if tag(line, "#EXTINF:").is_some() {
            let name = name_of(line);
            pending = Some(Item {
                name: if name.is_empty() { attribute(line, "tvg-name").unwrap_or_default() } else { name }.to_owned(),
                group: attribute(line, "group-title").unwrap_or_default().trim().to_owned(),
                logo: attribute(line, "tvg-logo").and_then(http_url),
                tvg_id: attribute(line, "tvg-id").map(|v| v.trim().to_owned()),
                ..Default::default()
            });
        } else if let Some(value) = tag(line, "#EXTGRP:") {
            group = value.trim().to_owned();
        } else if tag(line, "#EXT-X-").is_some() {
            bail!(t!("This is a single stream, not a playlist with channels.", "Dit is één losse stream, geen afspeellijst met zenders."));
        } else if !line.is_empty() && !line.starts_with('#') {
            let mut item = pending.take().unwrap_or_default();
            let group = std::mem::take(&mut group);
            // The list is untrusted: only network streams, never file:// or VLC's own access schemes.
            if let Some(url) = Url::parse(line).ok().filter(|u| SCHEMES.contains(&u.scheme())) {
                if item.name.is_empty() {
                    item.name = url.path_segments().and_then(|mut s| s.next_back()).filter(|s| !s.is_empty()).unwrap_or(line).to_owned();
                }
                if item.group.is_empty() {
                    item.group = group;
                }
                item.kind = classify(&url.path().to_ascii_lowercase(), &item.name);
                item.url = line.to_owned();
                items.push(item);
            }
        }
        bytes.clear();
    }
    Ok((items, epg_url))
}

/// The rest of the line after a case-insensitive tag.
fn tag<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let head = line.get(..name.len())?;
    head.eq_ignore_ascii_case(name).then(|| &line[name.len()..])
}

fn attribute<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    // ASCII lower-casing keeps every byte position.
    let start = line.to_ascii_lowercase().find(&format!("{name}=\""))? + name.len() + 2;
    let value = &line[start..];
    Some(&value[..value.find('"')?])
}

/// The name follows the first comma outside quotes.
fn name_of(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => return line[i + 1..].trim(),
            _ => {}
        }
    }
    ""
}

fn classify(path: &str, name: &str) -> Kind {
    let is_file = FILE_EXTENSIONS.iter().any(|e| path.ends_with(e));
    if path.starts_with("/series/") || (is_file && has_episode_code(name)) {
        Kind::Series
    } else if path.starts_with("/movie/") || is_file {
        Kind::Movie
    } else {
        Kind::Live
    }
}

/// "S01E02" or "S1 E2".
fn has_episode_code(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    name.match_indices('S').any(|(i, _)| {
        let rest = &name[i + 1..];
        let season = digits(rest);
        !name[..i].ends_with(char::is_alphanumeric)
            && (1..=2).contains(&season)
            && rest[season..].trim_start().strip_prefix('E').is_some_and(|e| (1..=3).contains(&digits(e)))
    })
}

pub fn http_url(text: &str) -> Option<String> {
    let url = Url::parse(text.trim()).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.into())
}
