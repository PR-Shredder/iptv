//! De server achter de webversie. Een browser mag op een https-site niets van http laden, en aanbieders
//! staan andere websites meestal niet toe; daarom leest deze server de lijst en geeft hij de video door.
//!
//! Hij luistert alleen op 127.0.0.1, achter nginx. Iedereen met de toegangscode kan er adressen mee ophalen:
//! daarom is er een code, en weigert hij adressen in het eigen netwerk. Hij bewaart en logt niets.

use anyhow::{Context, Result, bail};
use mijn_iptv::db::{Item, Kind, Playlist};
use mijn_iptv::{import, m3u, xtream};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicUsize, Ordering};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};
use url::{Url, form_urlencoded};

type Answer = Response<Box<dyn Read + Send>>;

/// Requests at the same time; each has its own thread.
const MAX_REQUESTS: usize = 200;
/// Playlists of a stream are small; anything larger is not one.
const MAX_MANIFEST: u64 = 4 << 20;

static REQUESTS: AtomicUsize = AtomicUsize::new(0);

fn main() -> Result<()> {
    let address = std::env::var("PULSETV_ADDRESS").unwrap_or("127.0.0.1:8095".into());
    let code = std::env::var("PULSETV_CODE_SHA256").context("PULSETV_CODE_SHA256 is not set")?;
    // Only for trying it out against a server on the same computer.
    let local = std::env::var_os("PULSETV_ALLOW_LOCAL").is_some();
    let agent = ureq::Agent::with_parts(
        import::config(),
        ureq::unversioned::transport::DefaultConnector::default(),
        Public { local, inner: Default::default() },
    );
    import::HTTP.set(agent).ok();
    let server = Server::http(&address).map_err(|e| anyhow::anyhow!("{address}: {e}"))?;
    println!("PulseTv web on {address}");
    for request in server.incoming_requests() {
        if REQUESTS.fetch_add(1, Ordering::Relaxed) >= MAX_REQUESTS {
            REQUESTS.fetch_sub(1, Ordering::Relaxed);
            let _ = request.respond(text(503, "Too many viewers at the moment."));
            continue;
        }
        let code = code.clone();
        std::thread::spawn(move || {
            serve(request, &code);
            REQUESTS.fetch_sub(1, Ordering::Relaxed);
        });
    }
    Ok(())
}

fn serve(mut request: Request, code: &str) {
    let answer = route(&mut request, code).unwrap_or_else(|e| text(502, &e.to_string()));
    // Fails when the viewer left, which ends the stream from the provider too.
    let _ = request.respond(answer);
}

fn route(request: &mut Request, code: &str) -> Result<Answer> {
    let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
    let (path, query) = (path.to_owned(), query.to_owned());
    if path == "/api/login" && *request.method() == Method::Post {
        let given = body(request)?["code"].as_str().unwrap_or_default().trim().to_owned();
        if !matches(&given, code) {
            return Ok(text(401, "That code is not right."));
        }
        let cookie = format!("pulsetv={given}; Path=/api; Max-Age=31536000; HttpOnly; Secure; SameSite=Strict");
        return Ok(text(200, "ok").with_header(header("Set-Cookie", &cookie)));
    }
    if !matches(cookie(request).unwrap_or_default(), code) {
        return Ok(text(401, "Enter the access code first."));
    }
    match (request.method(), path.as_str()) {
        (Method::Post, "/api/check") => Ok(text(200, "ok")),
        (Method::Post, "/api/list") => {
            let items = load(&body(request)?)?;
            Ok(json(&Value::Array(items.iter().map(describe).collect())))
        }
        (Method::Post, "/api/info") => {
            let v = body(request)?;
            let item = Item {
                kind: if v["kind"] == "series" { Kind::Series } else { Kind::Movie },
                remote_id: v["id"].as_str().map(str::to_owned),
                ..Default::default()
            };
            let info = xtream::info(&playlist(&v)?, &item)?;
            Ok(json(&json!({
                "episodes": info.episodes.iter().map(describe).collect::<Vec<_>>(),
                "description": info.description, "facts": info.facts, "rating": info.rating,
            })))
        }
        (Method::Get, "/api/stream") => stream(request, &query),
        _ => Ok(text(404, "Not found")),
    }
}

fn matches(given: &str, sha256: &str) -> bool {
    Sha256::digest(given.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>() == sha256
}

fn cookie(request: &Request) -> Option<&str> {
    value(request, "Cookie")?.split(';').find_map(|c| c.trim().strip_prefix("pulsetv="))
}

fn value<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

fn body(request: &mut Request) -> Result<Value> {
    Ok(serde_json::from_reader(request.as_reader().take(64 << 10))?)
}

fn playlist(v: &Value) -> Result<Playlist> {
    let field = |name: &str| v[name].as_str().unwrap_or_default().to_owned();
    Ok(Playlist {
        is_xtream: true,
        source: import::normalize_url(&field("server"))?,
        username: field("username"),
        password: field("password"),
        ..Default::default()
    })
}

fn load(v: &Value) -> Result<Vec<Item>> {
    let items = if let Some(source) = v["source"].as_str() {
        m3u::parse(import::fetch(&import::normalize_url(source)?)?)?.0
    } else {
        xtream::load_all(&playlist(v)?)?
    };
    if items.is_empty() {
        bail!("No channels or videos were found in this playlist.");
    }
    Ok(items)
}

fn describe(item: &Item) -> Value {
    let kind = match item.kind {
        Kind::Live => "live",
        Kind::Movie => "movie",
        Kind::Series => "series",
        Kind::Episode => "episode",
    };
    json!({"kind": kind, "name": item.name, "group": item.group, "logo": item.logo, "url": item.url, "id": item.remote_id})
}

/// Passes on a stream, picture or film. Addresses inside an HLS playlist are changed to come through here as well.
fn stream(request: &Request, query: &str) -> Result<Answer> {
    let url = form_urlencoded::parse(query.as_bytes()).find(|(k, _)| k == "url").map(|(_, v)| v.into_owned());
    let url = url.as_deref().and_then(m3u::http_url).context("This address can't be played in a browser.")?;
    let agent = import::HTTP.get().context("no agent")?;
    // A file is passed on byte for byte, so the browser can seek in it.
    let mut get = agent.get(&url).header("Accept-Encoding", "identity").config().http_status_as_error(false).build();
    if let Some(range) = value(request, "Range") {
        get = get.header("Range", range);
    }
    let response = get.call().map_err(|_| anyhow::anyhow!("The provider can't be reached."))?;
    let status = response.status().as_u16();
    if status >= 400 {
        // Not 401: that means the access code here.
        return Ok(text(502, &format!("The provider returned an error ({status}).")));
    }
    use ureq::ResponseExt;
    let base = Url::parse(&response.get_uri().to_string())?;
    let field = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let kind = field("content-type").unwrap_or_default().to_ascii_lowercase();
    let range = field("content-range");
    let length = field("content-length").and_then(|l| l.parse::<usize>().ok());
    let reader = response.into_body().into_reader();
    if kind.contains("mpegurl") || base.path().to_ascii_lowercase().ends_with(".m3u8") {
        let mut bytes = vec![];
        reader.take(MAX_MANIFEST).read_to_end(&mut bytes)?;
        let manifest = rewrite(&String::from_utf8_lossy(&bytes), &base);
        return Ok(answer(200, "application/vnd.apple.mpegurl", manifest.into_bytes()));
    }
    // Anything else, such as a web page, must never run as part of this site.
    let media = ["video/", "audio/", "image/"].iter().any(|m| kind.starts_with(m));
    let mut headers = headers(if media { &kind } else { "application/octet-stream" });
    headers.push(header("Accept-Ranges", "bytes"));
    headers.extend(range.map(|r| header("Content-Range", &r)));
    if kind.starts_with("image/") {
        headers.retain(|h| !h.field.equiv("Cache-Control"));
        headers.push(header("Cache-Control", "private, max-age=604800"));
    }
    let reader: Box<dyn Read + Send> = Box::new(reader);
    // The browser needs the length of a file, so it is never sent in chunks.
    Ok(Response::new(StatusCode(status), headers, reader, length, None).with_chunked_threshold(usize::MAX))
}

fn rewrite(manifest: &str, base: &Url) -> String {
    let through = |address: &str| match base.join(address) {
        Ok(url) => format!("/api/stream?url={}", form_urlencoded::byte_serialize(url.as_str().as_bytes()).collect::<String>()),
        Err(_) => address.to_owned(),
    };
    let mut out = String::with_capacity(manifest.len() * 2);
    for line in manifest.lines().map(str::trim) {
        if line.is_empty() {
            continue;
        } else if !line.starts_with('#') {
            out += &through(line);
        } else if let Some((head, rest)) = line.split_once("URI=\"")
            && let Some((address, tail)) = rest.split_once('"')
        {
            out += &format!("{head}URI=\"{}\"{tail}", through(address));
        } else {
            out += line;
        }
        out.push('\n');
    }
    out
}

fn header(name: &str, value: &str) -> Header {
    // Only fails for control characters, which a provider could send.
    Header::from_bytes(name, value).unwrap_or_else(|()| Header::from_bytes("X-Skipped", "1").expect("valid header"))
}

fn headers(kind: &str) -> Vec<Header> {
    vec![
        header("Content-Type", kind),
        header("Cache-Control", "no-store"),
        header("X-Content-Type-Options", "nosniff"),
        header("Content-Security-Policy", "sandbox; default-src 'none'"),
        header("X-Accel-Buffering", "no"),
    ]
}

fn answer(status: u16, kind: &str, bytes: Vec<u8>) -> Answer {
    let length = bytes.len();
    Response::new(StatusCode(status), headers(kind), Box::new(Cursor::new(bytes)), Some(length), None)
}

fn text(status: u16, message: &str) -> Answer {
    answer(status, "text/plain; charset=utf-8", message.as_bytes().to_vec())
}

fn json(value: &Value) -> Answer {
    answer(200, "application/json", value.to_string().into_bytes())
}

/// Looks up names like normal, but leaves out every address that is not on the public internet.
#[derive(Debug)]
struct Public {
    local: bool,
    inner: ureq::unversioned::resolver::DefaultResolver,
}

impl ureq::unversioned::resolver::Resolver for Public {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let all = self.inner.resolve(uri, config, timeout)?;
        let mut public = self.empty();
        for address in all.iter().filter(|a| self.local || is_public(a.ip())) {
            public.push(*address);
        }
        if public.is_empty() { Err(ureq::Error::HostNotFound) } else { Ok(public) }
    }
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (18..20).contains(&b)))
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    // Only global unicast, without the ranges that wrap an IPv4 address.
    let s = ip.segments();
    (0x2000..0x4000).contains(&s[0]) && s[0] != 0x2002 && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0xdb8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_its_own_network() {
        for ip in ["127.0.0.1", "10.1.2.3", "192.168.1.1", "172.20.0.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "::1", "::ffff:127.0.0.1", "fd00::1", "fe80::1", "64:ff9b::a00:1", "2002:7f00:1::"] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "185.10.20.30", "2606:4700::1111"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn leads_every_address_in_a_playlist_through_here() {
        let base = Url::parse("http://tv.example:8080/live/a.m3u8?t=1").unwrap();
        let manifest = "#EXTM3U\r\n#EXT-X-KEY:METHOD=AES-128,URI=\"k.bin\",IV=0x1\r\n#EXTINF:6,\r\nseg 1.ts?x=1&y=2\r\n/other/b.ts\r\n";
        assert_eq!(
            rewrite(manifest, &base),
            "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"/api/stream?url=http%3A%2F%2Ftv.example%3A8080%2Flive%2Fk.bin\",IV=0x1\n#EXTINF:6,\n\
             /api/stream?url=http%3A%2F%2Ftv.example%3A8080%2Flive%2Fseg%25201.ts%3Fx%3D1%26y%3D2\n/api/stream?url=http%3A%2F%2Ftv.example%3A8080%2Fother%2Fb.ts\n"
        );
    }

    #[test]
    fn only_lets_the_right_code_in() {
        let sha = "2bb80d537b1da3e38bd30361aa855686bde0eacd7162fef6a25fe97bf527a25b"; // "secret"
        assert!(matches("secret", sha) && !matches("", sha) && !matches("Secret", sha));
    }
}
