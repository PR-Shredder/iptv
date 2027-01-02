//! Haalt afspeellijsten en gidsen op en slaat ze op. Een mislukte poging laat de opgeslagen gegevens intact.

use crate::db::{Db, Playlist, now};
use crate::{m3u, xmltv, xtream};
use anyhow::{Result, bail};
use flate2::bufread::MultiGzDecoder;
use std::io::{BufRead, BufReader};
use std::sync::OnceLock;
use std::time::Duration;

/// The web version sets its own, which refuses addresses inside the server's network.
pub static HTTP: OnceLock<ureq::Agent> = OnceLock::new();

pub fn config() -> ureq::config::Config {
    ureq::Agent::config_builder()
        .user_agent(concat!("PulseTv/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build()
}

/// Opens an address; a .gz body is unpacked, because guides are often served that way without a Content-Encoding header.
pub fn fetch(url: &str) -> Result<Box<dyn BufRead>> {
    let response = HTTP.get_or_init(|| config().into()).get(url).call().map_err(describe)?;
    unpack(BufReader::new(response.into_body().into_reader()))
}

/// Sends a form. An error comes with what the server says about it, when that is readable.
pub fn send<'a>(url: &str, form: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Box<dyn BufRead>> {
    let agent = HTTP.get_or_init(|| config().into());
    let response = agent.post(url).config().http_status_as_error(false).build().send_form(form).map_err(describe)?;
    let status = response.status();
    let is_json = response.headers().get("content-type").is_some_and(|t| t.as_bytes().starts_with(b"application/json"));
    if !status.is_success() && !is_json {
        return Err(describe(ureq::Error::StatusCode(status.as_u16())));
    }
    unpack(BufReader::new(response.into_body().into_reader()))
}

pub fn unpack(mut reader: impl BufRead + 'static) -> Result<Box<dyn BufRead>> {
    let gzip = reader.fill_buf()?.starts_with(&[0x1f, 0x8b]);
    Ok(if gzip { Box::new(BufReader::new(MultiGzDecoder::new(reader))) } else { Box::new(reader) })
}

fn describe(error: ureq::Error) -> anyhow::Error {
    match error {
        ureq::Error::StatusCode(code) => anyhow::anyhow!(tf!("The server returned an error ({}).", "De server gaf een fout terug ({}).", code)),
        ureq::Error::Timeout(_) => anyhow::anyhow!(t!("The server did not respond in time.", "De server reageert niet op tijd.")),
        other => {
            log::warn!("{other}");
            anyhow::anyhow!(t!("The server can't be reached. Check the address and your connection.", "De server is niet bereikbaar. Controleer het adres en je verbinding."))
        }
    }
}

/// Validates an address typed by the user; "server.nl:8080" becomes "http://server.nl:8080".
pub fn normalize_url(text: &str) -> Result<String> {
    let text = text.trim().trim_end_matches('/');
    let text = if text.contains("://") { text.to_owned() } else { format!("http://{text}") };
    if m3u::http_url(&text).is_none() {
        bail!(t!("This is not a valid http or https address.", "Dit is geen geldig http- of https-adres."));
    }
    Ok(text)
}

pub fn is_file(source: &str) -> bool {
    m3u::http_url(source).is_none()
}

/// Copies a picked file next to the database, so a refresh still works when the original is gone.
pub fn keep_copy(source: &str, db_path: &std::path::Path) -> Result<String> {
    let target = db_path.with_file_name(format!("{}.m3u", chrono::Utc::now().timestamp_millis()));
    std::fs::copy(source, &target)?;
    Ok(target.to_string_lossy().into_owned())
}

/// Adds a new playlist or refreshes an existing one. Returns the number of items.
pub fn import_playlist(db: &mut Db, p: &mut Playlist) -> Result<usize> {
    let items = if p.is_xtream {
        if p.epg_url.is_none() {
            p.epg_url = Some(xtream::epg_url(p));
        }
        xtream::load_all(p)?
    } else {
        let reader = if !is_file(&p.source) {
            fetch(&p.source)?
        } else {
            unpack(BufReader::new(std::fs::File::open(&p.source)?))?
        };
        let (items, epg_url) = m3u::parse(reader)?;
        p.epg_url = p.epg_url.take().or(epg_url);
        items
    };
    if items.is_empty() {
        bail!(t!("No channels or videos were found in this playlist.", "Er zijn geen zenders of video's gevonden in deze afspeellijst."));
    }
    p.refreshed = now();
    db.save_playlist(p, &items)?;
    Ok(items.len())
}

/// Loads yesterday up to three days ahead. Returns the number of programmes, 0 when there is no guide.
pub fn import_guide(db: &mut Db, p: &Playlist) -> Result<usize> {
    const DAY: i64 = 86_400;
    let Some(url) = &p.epg_url else { return Ok(0) };
    let wanted = db.wanted_ids(p.id)?;
    if wanted.is_empty() {
        return Ok(0);
    }
    let today = now() / DAY * DAY;
    let programs = xmltv::parse(fetch(url)?, &wanted, today - DAY, today + 5 * DAY)?;
    if !programs.is_empty() {
        db.replace_guide(p.id, &programs)?;
    }
    Ok(programs.len())
}
