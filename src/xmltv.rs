//! XMLTV-programmagids.

use crate::db::Program;
use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDateTime};
use quick_xml::{Reader, events::Event};
use std::collections::HashSet;
use std::io::BufRead;

/// Reads a guide as a stream and keeps only the wanted channels (lower-case ids) within the given window.
pub fn parse(input: impl BufRead, wanted: &HashSet<String>, from: i64, to: i64) -> Result<Vec<Program>> {
    let broken = t!("The program guide is damaged or not an XMLTV file.", "De programmagids is beschadigd of geen XMLTV-bestand.");
    let mut reader = Reader::from_reader(input);
    let mut result = vec![];
    let mut current: Option<Program> = None;
    // Which text is being read: a title (true) or a description (false).
    let mut field: Option<bool> = None;
    let mut buffer = vec![];
    loop {
        match reader.read_event_into(&mut buffer).context(broken)? {
            Event::Start(e) => match e.name().as_ref() {
                "programme" => {
                    let get = |name: &str| {
                        let value = e.try_get_attribute(name).ok()??.value;
                        let value = value.into_owned();
                        Some(quick_xml::escape::unescape(&value).map(|v| v.into_owned()).unwrap_or(value))
                    };
                    current = (|| {
                        let tvg_id = get("channel")?.trim().to_ascii_lowercase();
                        let (start, end) = (parse_time(&get("start")?)?, parse_time(&get("stop")?)?);
                        (wanted.contains(&tvg_id) && start < to && end > from).then(|| Program {
                            tvg_id,
                            start,
                            end,
                            title: String::new(),
                            description: String::new(),
                        })
                    })();
                }
                "title" => field = current.as_ref().filter(|p| p.title.is_empty()).map(|_| true),
                "desc" => field = current.as_ref().filter(|p| p.description.is_empty()).map(|_| false),
                _ => {}
            },
            Event::Text(t) => append(&mut current, field, &t),
            Event::CData(t) => append(&mut current, field, &t),
            // "&amp;" and the like arrive as separate events.
            Event::GeneralRef(r) => {
                let entity = format!("&{};", &*r);
                append(&mut current, field, &quick_xml::escape::unescape(&entity).unwrap_or_default());
            }
            Event::End(e) => match e.name().as_ref() {
                "programme" => result.extend(current.take()),
                "title" | "desc" => field = None,
                _ => {}
            },
            Event::Eof => return Ok(result),
            _ => {}
        }
        buffer.clear();
    }
}

fn append(program: &mut Option<Program>, field: Option<bool>, text: &str) {
    if let (Some(program), Some(is_title)) = (program, field) {
        if is_title { &mut program.title } else { &mut program.description }.push_str(text);
    }
}

/// "20260131203000 +0100"; without an offset XMLTV means UTC.
fn parse_time(text: &str) -> Option<i64> {
    let (digits, offset) = text.trim().split_once(' ').unwrap_or((text.trim(), "+0000"));
    let digits = if digits.len() == 12 { format!("{digits}00") } else { digits.to_owned() };
    DateTime::parse_from_str(&format!("{digits} {}", offset.trim()), "%Y%m%d%H%M%S %z")
        .map(|t| t.timestamp())
        .or_else(|_| NaiveDateTime::parse_from_str(&digits, "%Y%m%d%H%M%S").map(|t| t.and_utc().timestamp()))
        .ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn times() {
        let at = |s| super::parse_time(s);
        assert_eq!(at("20260131203000 +0100"), Some(1769887800));
        assert_eq!(at("202601312030"), Some(1769891400));
        assert_eq!(at("onzin"), None);
    }
}
