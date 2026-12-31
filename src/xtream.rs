//! Client voor de Xtream Codes player-API. Veldtypes verschillen per aanbieder, vandaar het tolerante lezen.

use crate::db::{Item, Kind, Playlist, make_key};
use crate::import::fetch;
use crate::m3u::http_url;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::collections::HashMap;
use url::form_urlencoded;

pub fn load_all(p: &Playlist) -> Result<Vec<Item>> {
    let login = call(p, "")?;
    let user = &login["user_info"];
    if text(user, "auth").as_deref() != Some("1") {
        bail!("Inloggen mislukt. Controleer gebruikersnaam en wachtwoord.");
    }
    if let Some(status) = text(user, "status").filter(|s| s != "Active") {
        bail!("Dit account is niet actief (status: {status}).");
    }
    let mut items = load(p, Kind::Live, "get_live_categories", "get_live_streams", "stream_id", "stream_icon")?;
    items.extend(load(p, Kind::Movie, "get_vod_categories", "get_vod_streams", "stream_id", "stream_icon")?);
    items.extend(load(p, Kind::Series, "get_series_categories", "get_series", "series_id", "cover")?);
    Ok(items)
}

fn load(p: &Playlist, kind: Kind, categories: &str, action: &str, id_field: &str, image_field: &str) -> Result<Vec<Item>> {
    let categories = call(p, &format!("&action={categories}"))?;
    let groups: HashMap<String, String> =
        list(&categories).iter().filter_map(|c| Some((text(c, "category_id")?, text(c, "category_name")?))).collect();
    let items = call(p, &format!("&action={action}"))?;
    Ok(list(&items)
        .iter()
        .filter_map(|v| {
            let id = text(v, id_field)?;
            Some(Item {
                kind,
                name: text(v, "name").unwrap_or_else(|| id.clone()),
                group: text(v, "category_id").and_then(|c| groups.get(&c).cloned()).unwrap_or_default(),
                logo: text(v, image_field).and_then(|u| http_url(&u)),
                tvg_id: text(v, "epg_channel_id"),
                description: text(v, "plot"),
                url: match kind {
                    Kind::Live => stream_url(p, "live", &id, "m3u8"),
                    Kind::Movie => stream_url(p, "movie", &id, &text(v, "container_extension").unwrap_or("mp4".into())),
                    _ => String::new(),
                },
                remote_id: Some(id),
                ..Default::default()
            })
        })
        .collect())
}

pub fn movie_description(p: &Playlist, id: &str) -> Result<Option<String>> {
    let v = call(p, &format!("&action=get_vod_info&vod_id={}", encode(id)))?;
    Ok(text(&v["info"], "plot").or_else(|| text(&v["info"], "description")))
}

pub fn episodes(p: &Playlist, series: &Item) -> Result<Vec<Item>> {
    let id = series.remote_id.as_deref().context("Deze serie heeft geen afleveringen.")?;
    let v = call(p, &format!("&action=get_series_info&series_id={}", encode(id)))?;
    // "episodes" is an object keyed by season, or an array of seasons.
    let mut seasons: Vec<&Value> = match &v["episodes"] {
        Value::Object(map) => map.values().collect(),
        other => list(other).iter().collect(),
    };
    // Object keys come out in text order ("10" before "2").
    seasons.sort_by_key(|s| text(&s[0], "season").and_then(|n| n.parse::<i64>().ok()));
    Ok(seasons
        .into_iter()
        .flat_map(list)
        .filter_map(|e| {
            let id = text(e, "id")?;
            let mut item = Item {
                kind: Kind::Episode,
                name: text(e, "title").unwrap_or_else(|| format!("Aflevering {}", text(e, "episode_num").unwrap_or_default())),
                group: format!("Seizoen {}", text(e, "season").unwrap_or_default()),
                logo: series.logo.clone(),
                description: text(&e["info"], "plot"),
                url: stream_url(p, "series", &id, &text(e, "container_extension").unwrap_or("mp4".into())),
                remote_id: Some(id),
                ..Default::default()
            };
            item.key = make_key(p.id, &item);
            Some(item)
        })
        .collect())
}

pub fn epg_url(p: &Playlist) -> String {
    format!("{}/xmltv.php?{}", p.source, credentials(p))
}

fn call(p: &Playlist, action: &str) -> Result<Value> {
    let reader = fetch(&format!("{}/player_api.php?{}{action}", p.source, credentials(p)))?;
    serde_json::from_reader(reader).context("De server gaf een onverwacht antwoord. Is dit een Xtream Codes-server?")
}

fn encode(text: &str) -> String {
    // Also used in paths, where "+" is not a space.
    form_urlencoded::byte_serialize(text.as_bytes()).collect::<String>().replace('+', "%20")
}

fn credentials(p: &Playlist) -> String {
    format!("username={}&password={}", encode(&p.username), encode(&p.password))
}

fn stream_url(p: &Playlist, kind: &str, id: &str, extension: &str) -> String {
    format!("{}/{kind}/{}/{}/{}.{}", p.source, encode(&p.username), encode(&p.password), encode(id), encode(extension))
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn text(v: &Value, name: &str) -> Option<String> {
    let text = match &v[name] {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Bool(true) => "1".into(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}
