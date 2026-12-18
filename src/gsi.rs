//! Local CS2 Game State Integration receiver and held-speed resolver.
//!
//! GSI is a game-authored HTTP POST to loopback. It does NOT expose physical key
//! state or the in-memory velocity used by the macro. We use it only to select a
//! held-speed group and to gate injection from the local player's own view.
//! Zero third-party crates: a deliberately small JSON reader handles the fields
//! we consume; unknown fields are ignored by design.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::thread;
use std::time::Duration;

/// The bundled gamestate_integration_*.cfg posts to this loopback port.
pub const PORT: u16 = 36521;
/// A session older than this is treated as absent; CS2 heartbeat is 1 second.
pub const STALE_MS: u64 = 3500;
const MAX_HEADER: usize = 16 * 1024;
const MAX_BODY: usize = 64 * 1024;

static LAST_PACKET_MS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// Explicit first-person local player: activity=playing AND health>0.
    Alive,
    /// Local player is dead or spectating somebody else. Spectated health is irrelevant.
    Dead,
    /// Menu, text input, missing/partial fields, or other non-gameplay state.
    Inactive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub presence: Presence,
    /// GSI name of the currently equipped weapon (active, or reloading fallback).
    pub weapon: Option<String>,
}

/// Start the loopback-only receiver. It deliberately stays listening while the
/// feature is toggled so tray/config changes take effect without a restart.
pub fn start() -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).map_err(|e| e.to_string())?;
    thread::Builder::new()
        .name("cs2-gsi-loopback".into())
        .spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                match read_request(&mut stream) {
                    Ok(Some(body)) => {
                        let (status, cb) = if let Some(obs) = parse_gsi(&body) {
                            crate::on_gsi_observation(obs);
                            ("200 OK", "OK")
                        } else {
                            ("400 Bad Request", "invalid GSI JSON")
                        };
                        let _ = respond(&mut stream, status, cb);
                    }
                    Ok(None) => {
                        let _ = respond(&mut stream, "400 Bad Request", "bad request");
                    }
                    Err(_) => {
                        let _ = respond(&mut stream, "400 Bad Request", "bad request");
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Milliseconds since application startup, used to age the last valid packet.
pub fn now_ms() -> u64 {
    crate::START_TIME
        .get()
        .map(|t| t.elapsed().as_millis() as u64)
        .unwrap_or(0)
}

pub fn mark_packet() {
    LAST_PACKET_MS.store(now_ms().max(1), Relaxed);
}

/// Returns the packet age in ms if a packet was ever accepted this session.
pub fn packet_age_ms() -> Option<u64> {
    let t = LAST_PACKET_MS.load(Relaxed);
    if t == 0 {
        None
    } else {
        Some(now_ms().saturating_sub(t))
    }
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

/// Minimal HTTP/1.x request reader for CS2 GSI: POST, Content-Length, bounded.
/// Returns None for anything else (GET, missing/oversized length, non-root path).
fn read_request(stream: &mut TcpStream) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::with_capacity(1024);
    let mut tmp = [0u8; 1024];
    let header_end = loop {
        if let Some(pos) = find_bytes(&buf, b"\r\n\r\n") {
            break pos;
        }
        if buf.len() >= MAX_HEADER {
            return Ok(None);
        }
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
    };
    let header = std::str::from_utf8(&buf[..header_end]).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "non-UTF8 HTTP header")
    })?;
    let mut lines = header.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut first = request_line.split_whitespace();
    if first.next() != Some("POST") || first.next() != Some("/") {
        return Ok(None);
    }
    let mut content_length: Option<usize> = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                let parsed = value.trim().parse::<usize>().ok();
                // Conflicting duplicate lengths are malformed.
                if content_length.is_some() && content_length != parsed {
                    return Ok(None);
                }
                content_length = parsed;
            } else if name.trim().eq_ignore_ascii_case("transfer-encoding") {
                // CS2 GSI sends Content-Length; do not guess at chunked framing.
                return Ok(None);
            }
        }
    }
    let Some(length) = content_length else {
        return Ok(None);
    };
    if length > MAX_BODY {
        return Ok(None);
    }
    let body_start = header_end + 4;
    while buf.len() < body_start + length {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    Ok(Some(buf[body_start..body_start + length].to_vec()))
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Parse one complete GSI snapshot. No player object (for example a pure
/// provider/added event) is not a local-player observation.
pub fn parse_gsi(bytes: &[u8]) -> Option<Observation> {
    let text = std::str::from_utf8(bytes).ok()?;
    let root = JsonParser::new(text).parse()?;
    let root = root.object()?;
    let player = root.get("player")?.object()?;
    let activity = player
        .get("activity")
        .and_then(Json::string)
        .unwrap_or("")
        .to_ascii_lowercase();
    let health_value = player
        .get("state")
        .and_then(Json::object)
        .and_then(|s| s.get("health"));
    let health = match health_value {
        Some(Json::Number(n)) => Some(*n as i64),
        Some(Json::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    // The local player's own activity/health is authoritative. In particular,
    // player.health may describe a spectated pawn while activity=spectating;
    // that positive health must never reopen the injection gate.
    let presence = match activity.as_str() {
        "spectating" => Presence::Dead,
        "playing" if health.is_some_and(|h| h > 0) => Presence::Alive,
        "playing" if health == Some(0) => Presence::Dead,
        _ => Presence::Inactive,
    };
    let weapon = extract_weapon(player.get("weapons"));
    Some(Observation { presence, weapon })
}

/// Prefer an active weapon; CS2 may temporarily expose only reloading while the
/// previous weapon is already holstered. Never select an inactive holstered one.
fn extract_weapon(value: Option<&Json>) -> Option<String> {
    let weapons = value?.object()?;
    let mut reloading = None;
    for w in weapons.values() {
        let Some(obj) = w.object() else { continue };
        let Some(name) = obj.get("name").and_then(Json::string) else {
            continue;
        };
        let state = obj
            .get("state")
            .and_then(Json::string)
            .unwrap_or("")
            .to_ascii_lowercase();
        if state == "active" {
            return Some(normalize_weapon_name(name));
        }
        if state == "reloading" && reloading.is_none() {
            reloading = Some(normalize_weapon_name(name));
        }
    }
    reloading
}

fn normalize_weapon_name(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

impl Json {
    fn object(&self) -> Option<&BTreeMap<String, Json>> {
        match self {
            Json::Object(o) => Some(o),
            _ => None,
        }
    }
    fn string(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s),
            _ => None,
        }
    }
}

/// Small strict RFC 8259 reader (objects, arrays, strings with escapes, numbers,
/// booleans, null), bounded nesting. GSI payloads are tiny; no serde dependency
/// is warranted for the handful of fields above.
struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn parse(mut self) -> Option<Json> {
        self.ws();
        let value = self.value(0)?;
        self.ws();
        (self.pos == self.bytes.len()).then_some(value)
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn value(&mut self, depth: u8) -> Option<Json> {
        if depth > 48 {
            return None;
        }
        self.ws();
        match self.peek()? {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => self.string().map(Json::String),
            b't' => self.literal(b"true", Json::Bool(true)),
            b'f' => self.literal(b"false", Json::Bool(false)),
            b'n' => self.literal(b"null", Json::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn literal(&mut self, lit: &[u8], value: Json) -> Option<Json> {
        if self.bytes.get(self.pos..)?.starts_with(lit) {
            self.pos += lit.len();
            Some(value)
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek()? {
            b'0' => self.pos += 1,
            b'1'..=b'9' => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return None,
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        text.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Json::Number)
    }

    fn string(&mut self) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = Vec::new();
        loop {
            let b = self.peek()?;
            self.pos += 1;
            match b {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let esc = self.peek()?;
                    self.pos += 1;
                    match esc {
                        b'"' | b'\\' | b'/' => out.push(esc),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            let code = if (0xD800..=0xDBFF).contains(&hi) {
                                if self.bytes.get(self.pos..self.pos + 2)? != b"\\u" {
                                    return None;
                                }
                                self.pos += 2;
                                let lo = self.hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&lo) {
                                    return None;
                                }
                                0x10000 + (((hi as u32 - 0xD800) << 10) | (lo as u32 - 0xDC00))
                            } else if (0xDC00..=0xDFFF).contains(&hi) {
                                return None;
                            } else {
                                hi as u32
                            };
                            let ch = char::from_u32(code)?;
                            let mut tmp = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut tmp).as_bytes());
                        }
                        _ => return None,
                    }
                }
                0..=0x1F => return None,
                _ => out.push(b),
            }
        }
    }

    fn hex4(&mut self) -> Option<u16> {
        let mut n = 0u16;
        for _ in 0..4 {
            let b = self.peek()?;
            self.pos += 1;
            n = (n << 4) | (b as char).to_digit(16)? as u16;
        }
        Some(n)
    }

    fn array(&mut self, depth: u8) -> Option<Json> {
        self.pos += 1;
        let mut out = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(Json::Array(out));
        }
        loop {
            out.push(self.value(depth + 1)?);
            self.ws();
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                    self.ws();
                }
                b']' => {
                    self.pos += 1;
                    return Some(Json::Array(out));
                }
                _ => return None,
            }
        }
    }

    fn object(&mut self, depth: u8) -> Option<Json> {
        self.pos += 1;
        let mut out = BTreeMap::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(Json::Object(out));
        }
        loop {
            self.ws();
            let key = self.string()?;
            self.ws();
            if self.peek()? != b':' {
                return None;
            }
            self.pos += 1;
            let value = self.value(depth + 1)?;
            out.insert(key, value);
            self.ws();
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                    self.ws();
                }
                b'}' => {
                    self.pos += 1;
                    return Some(Json::Object(out));
                }
                _ => return None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AK_ALIVE: &str = r#"{
      "provider": {"name":"Counter-Strike: Global Offensive","appid":730},
      "player": {"steamid":"7656119","clan":"","activity":"playing","name":"tester",
        "state":{"health":100,"armor":100,"helmet":true,"money":4750,"round_kills":0},
        "weapons":{"weapon_0":{"name":"weapon_knife","paintkit":"default","type":"Knife","state":"holstered"},
                   "weapon_1":{"name":"weapon_ak47","paintkit":"default","type":"Rifle","state":"active"},
                   "weapon_2":{"name":"weapon_glock","paintkit":"default","type":"Pistol","state":"holstered"}}}
    }"#;

    #[test]
    fn alive_uses_only_active_weapon() {
        let o = parse_gsi(AK_ALIVE.as_bytes()).unwrap();
        assert_eq!(o.presence, Presence::Alive);
        assert_eq!(o.weapon.as_deref(), Some("weapon_ak47"));
    }

    #[test]
    fn spectating_positive_health_is_still_dead_local_view() {
        let s = AK_ALIVE
            .replace("\"playing\"", "\"spectating\"")
            .replace("100", "77");
        let o = parse_gsi(s.as_bytes()).unwrap();
        assert_eq!(o.presence, Presence::Dead);
        assert_eq!(
            o.weapon.as_deref(),
            Some("weapon_ak47"),
            "weapon belongs to spectated target; main must ignore it while dead"
        );
    }

    #[test]
    fn playing_zero_health_is_dead() {
        let o = parse_gsi(
            AK_ALIVE
                .replace("\"health\":100", "\"health\":0")
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(o.presence, Presence::Dead);
    }

    #[test]
    fn missing_or_nonpositive_health_never_alive() {
        let missing = AK_ALIVE.replace("\"health\":100,", "");
        assert_eq!(
            parse_gsi(missing.as_bytes()).unwrap().presence,
            Presence::Inactive
        );
        let negative = AK_ALIVE.replace("\"health\":100", "\"health\":-1");
        assert_eq!(
            parse_gsi(negative.as_bytes()).unwrap().presence,
            Presence::Inactive
        );
        let numeric_string = AK_ALIVE.replace("\"health\":100", "\"health\":\"82\"");
        assert_eq!(
            parse_gsi(numeric_string.as_bytes()).unwrap().presence,
            Presence::Alive
        );
    }

    #[test]
    fn menu_and_missing_player_are_not_observations() {
        assert!(parse_gsi(br#"{"provider":{"appid":730},"map":{"name":"de_dust2"}}"#).is_none());
        assert_eq!(
            parse_gsi(br#"{"player":{"activity":"menu","state":{"health":100}}}"#)
                .unwrap()
                .presence,
            Presence::Inactive
        );
        assert_eq!(
            parse_gsi(br#"{"player":{"activity":"playing"}}"#)
                .unwrap()
                .presence,
            Presence::Inactive
        );
    }

    #[test]
    fn reloading_is_current_only_without_active_and_holstered_ignored() {
        let s = AK_ALIVE.replace(
            "\"weapon_ak47\",\"paintkit\":\"default\",\"type\":\"Rifle\",\"state\":\"active\"",
            "\"weapon_ak47\",\"paintkit\":\"default\",\"type\":\"Rifle\",\"state\":\"reloading\"",
        );
        assert_eq!(
            parse_gsi(s.as_bytes()).unwrap().weapon.as_deref(),
            Some("weapon_ak47")
        );
        let holster = s.replace("\"state\":\"reloading\"", "\"state\":\"holstered\"");
        assert_eq!(parse_gsi(holster.as_bytes()).unwrap().weapon, None);
        let active_and_reload = s.replace(
            "\"weapon_glock\",\"paintkit\":\"default\",\"type\":\"Pistol\",\"state\":\"holstered\"",
            "\"weapon_glock\",\"paintkit\":\"default\",\"type\":\"Pistol\",\"state\":\"active\"",
        );
        assert_eq!(
            parse_gsi(active_and_reload.as_bytes())
                .unwrap()
                .weapon
                .as_deref(),
            Some("weapon_glock")
        );
    }

    #[test]
    fn malformed_and_bounded_inputs_fail_closed() {
        for bad in [
            "",
            "{",
            "null",
            "[]",
            "{\"player\":null}",
            "{\"player\":{\"activity\":\"playing\",\"state\":{\"health\":100}}} trailing",
            "{\"player\":{\"activity\":\"playing\",\"state\":{\"health\":01}}}",
        ] {
            assert!(parse_gsi(bad.as_bytes()).is_none(), "should reject {bad}");
        }
        assert!(parse_gsi(&vec![b' '; MAX_BODY + 1]).is_none());
        assert!(parse_gsi(b"{\"player\":{\"activity\":\"\xff\"}}").is_none());
    }

    #[test]
    fn json_reader_decodes_escapes_and_nested_unknown_fields() {
        let j = JsonParser::new(r#"{"player":{"name":"a\"b\\c\/\u4e2d\ud83d\ude3a","activity":"playing","state":{"health":1e2},"weapons":{"x":{"name":"weapon_aug","state":"ACTIVE","extra":[1,true,null,{"k":"v"}]}}}}"#).parse().unwrap();
        let p = j.object().unwrap().get("player").unwrap().object().unwrap();
        assert_eq!(p.get("name").unwrap().string(), Some("a\"b\\c/中😺"));
        let o = parse_gsi(r#"{"player":{"activity":"playing","state":{"health":1e2},"weapons":{"x":{"name":"weapon_aug","state":"ACTIVE"}}}}"#.as_bytes()).unwrap();
        assert_eq!(o.presence, Presence::Alive);
        assert_eq!(o.weapon.as_deref(), Some("weapon_aug"));
    }

    #[test]
    fn https_framing_keeps_request_body_boundary() {
        // Exercise header/body parsing without binding a port: TcpStream::connect
        // is replaced by a local listener on an ephemeral loopback port.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let client = thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            s.write_all(b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\ncontent-length: 33\r\n\r\n{\"player\":{\"activity\":\"menu\"}}   ").unwrap();
        });
        let (mut s, _) = listener.accept().unwrap();
        let body = read_request(&mut s).unwrap().unwrap();
        client.join().unwrap();
        assert_eq!(body, b"{\"player\":{\"activity\":\"menu\"}}   ");
        assert_eq!(body.len(), 33);
    }
}
