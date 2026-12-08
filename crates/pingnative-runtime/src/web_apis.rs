//! Browser and Node.js standard runtime compatibility layer (`PingDOM` & `PingNode`).
//!
//! Provides zero-JS-engine Rust implementations of URL/URLSearchParams, TextEncoder/TextDecoder,
//! Buffer helpers, EventEmitter, UUID generation, Socket.IO v4 / WebSocket framing, Zod schema
//! runtime helpers, and Lodash collection/string utilities callable from AOT-compiled Rust apps.

use std::collections::{BTreeMap, BTreeSet};

use crate::json::{parse_json, stringify_json};
use crate::StateValue;

/// Parsed RFC-3986-style URL compatible with standard `new URL(...)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebUrl {
    pub href: String,
    pub protocol: String,
    pub hostname: String,
    pub port: String,
    pub host: String,
    pub origin: String,
    pub pathname: String,
    pub search: String,
    pub hash: String,
}

impl WebUrl {
    pub fn parse(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        let (before_hash, hash) = match trimmed.find('#') {
            Some(idx) => (&trimmed[..idx], trimmed[idx..].to_string()),
            None => (trimmed, String::new()),
        };
        let (before_query, search) = match before_hash.find('?') {
            Some(idx) => (&before_hash[..idx], before_hash[idx..].to_string()),
            None => (before_hash, String::new()),
        };
        let Some(scheme_idx) = before_query.find("://") else {
            return Err(format!("Invalid URL (missing scheme): `{input}`"));
        };
        let scheme = before_query[..scheme_idx].to_ascii_lowercase();
        let protocol = format!("{scheme}:");
        let after_scheme = &before_query[scheme_idx + 3..];
        let (authority, raw_path) = match after_scheme.find('/') {
            Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
            None => (after_scheme, "/"),
        };
        if authority.is_empty() {
            return Err(format!("Invalid URL (missing host): `{input}`"));
        }
        let host_part = authority.rsplit('@').next().unwrap_or(authority);
        let (hostname, port) = if host_part.starts_with('[') {
            if let Some(end_br) = host_part.find(']') {
                let h = host_part[..=end_br].to_string();
                let p = host_part[end_br + 1..]
                    .strip_prefix(':')
                    .unwrap_or_default()
                    .to_string();
                (h, p)
            } else {
                (host_part.to_string(), String::new())
            }
        } else if let Some(colon) = host_part.rfind(':') {
            (
                host_part[..colon].to_ascii_lowercase(),
                host_part[colon + 1..].to_string(),
            )
        } else {
            (host_part.to_ascii_lowercase(), String::new())
        };
        let host = if port.is_empty() {
            hostname.clone()
        } else {
            format!("{hostname}:{port}")
        };
        let origin = format!("{protocol}//{host}");
        let pathname = if raw_path.is_empty() {
            "/".to_string()
        } else {
            raw_path.to_string()
        };
        let href = format!("{origin}{pathname}{search}{hash}");
        Ok(Self {
            href,
            protocol,
            hostname,
            port,
            host,
            origin,
            pathname,
            search,
            hash,
        })
    }

    pub fn search_params(&self) -> UrlSearchParams {
        UrlSearchParams::parse(&self.search)
    }
}

/// Standard `URLSearchParams` implementation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UrlSearchParams {
    entries: Vec<(String, String)>,
}

impl UrlSearchParams {
    pub fn parse(raw: &str) -> Self {
        let stripped = raw.trim().trim_start_matches('?');
        let mut entries = Vec::new();
        if stripped.is_empty() {
            return Self { entries };
        }
        for pair in stripped.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = match pair.find('=') {
                Some(idx) => (&pair[..idx], &pair[idx + 1..]),
                None => (pair, ""),
            };
            entries.push((percent_decode(k), percent_decode(v)));
        }
        Self { entries }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn get_all(&self, key: &str) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    pub fn has(&self, key: &str) -> bool {
        self.entries.iter().any(|(k, _)| k == key)
    }

    pub fn append(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.entries.push((key.into(), value.into()));
    }

    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        let value = value.into();
        self.entries.retain(|(k, _)| k != &key);
        self.entries.push((key, value));
    }

    pub fn delete(&mut self, key: &str) {
        self.entries.retain(|(k, _)| k != key);
    }

    pub fn serialize(&self) -> String {
        self.entries
            .iter()
            .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
            .collect::<Vec<_>>()
            .join("&")
    }
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex_str, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Web `TextEncoder` equivalent.
pub struct TextEncoder;

impl TextEncoder {
    pub fn encode(text: &str) -> Vec<u8> {
        text.as_bytes().to_vec()
    }
}

/// Web `TextDecoder` equivalent.
pub struct TextDecoder;

impl TextDecoder {
    pub fn decode(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Subset of Node.js `Buffer` compatible with utf8 / hex / base64 encodings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeBuffer(pub Vec<u8>);

impl NodeBuffer {
    pub fn from_utf8(s: &str) -> Self {
        Self(s.as_bytes().to_vec())
    }

    pub fn from_hex(hex: &str) -> Result<Self, String> {
        let cleaned = hex.trim();
        if !cleaned.len().is_multiple_of(2) {
            return Err("Invalid hex string length".into());
        }
        let mut out = Vec::with_capacity(cleaned.len() / 2);
        for i in (0..cleaned.len()).step_by(2) {
            let b = u8::from_str_radix(&cleaned[i..i + 2], 16)
                .map_err(|e| format!("Invalid hex byte: {e}"))?;
            out.push(b);
        }
        Ok(Self(out))
    }

    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn to_utf8(&self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }

    pub fn to_base64(&self) -> String {
        base64_encode(&self.0)
    }

    pub fn from_base64(input: &str) -> Result<Self, String> {
        base64_decode(input).map(Self)
    }
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut i = 0usize;
    while i < clean.len() {
        let a = val(clean[i]).ok_or("Invalid base64 character")?;
        let b = clean
            .get(i + 1)
            .copied()
            .and_then(val)
            .ok_or("Truncated base64 block")?;
        out.push((a << 2) | (b >> 4));
        if let Some(&c_byte) = clean.get(i + 2) {
            let c = val(c_byte).ok_or("Invalid base64 character")?;
            out.push((b << 4) | (c >> 2));
            if let Some(&d_byte) = clean.get(i + 3) {
                let d = val(d_byte).ok_or("Invalid base64 character")?;
                out.push((c << 6) | d);
            }
        }
        i += 4;
    }
    Ok(out)
}

/// RFC-4122 v4 UUID helper (`crypto.randomUUID()`).
pub fn random_uuid_v4() -> String {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = u128::from(std::process::id());
    let mut seed = t ^ (pid << 64) ^ 0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C834u128;
    // xorshift128+ mix
    seed ^= seed << 13;
    seed ^= seed >> 17;
    seed ^= seed << 43;
    let mut b = seed.to_le_bytes();
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

type EventListener = Box<dyn Fn(&StateValue) + Send + Sync>;

/// Synchronous `events.EventEmitter`-style event bus.
#[derive(Default)]
pub struct EventEmitter {
    listeners: BTreeMap<String, Vec<EventListener>>,
}

impl EventEmitter {
    pub fn on<F>(&mut self, event: impl Into<String>, cb: F)
    where
        F: Fn(&StateValue) + Send + Sync + 'static,
    {
        self.listeners
            .entry(event.into())
            .or_default()
            .push(Box::new(cb));
    }

    pub fn emit(&self, event: &str, payload: &StateValue) -> usize {
        let Some(list) = self.listeners.get(event) else {
            return 0;
        };
        for cb in list {
            cb(payload);
        }
        list.len()
    }

    pub fn listener_count(&self, event: &str) -> usize {
        self.listeners.get(event).map(Vec::len).unwrap_or(0)
    }

    pub fn remove_all(&mut self, event: &str) {
        self.listeners.remove(event);
    }
}

/// Engine.IO v4 / Socket.IO v4 packet codec (`socket.io-client` compatibility layer).
#[derive(Debug, Clone, PartialEq)]
pub struct SocketIoPacket {
    pub packet_type: u8,
    pub namespace: String,
    pub event: Option<String>,
    pub payload: StateValue,
}

impl SocketIoPacket {
    pub fn encode_event(namespace: &str, event: &str, payload: &StateValue) -> String {
        let body = StateValue::Array(vec![StateValue::Text(event.to_string()), payload.clone()]);
        let json = stringify_json(&body);
        if namespace.is_empty() || namespace == "/" {
            format!("42{json}")
        } else {
            format!("42{namespace},{json}")
        }
    }

    pub fn decode(raw: &str) -> Result<Self, String> {
        let s = raw.trim();
        let rest = s
            .strip_prefix('4')
            .ok_or_else(|| format!("Expected Engine.IO message prefix '4' in `{s}`"))?;
        let ptype_char = rest.chars().next().ok_or("Empty Socket.IO packet")?;
        let packet_type = ptype_char
            .to_digit(10)
            .ok_or("Invalid Socket.IO packet type")? as u8;
        let after_type = &rest[1..];
        let (namespace, data_part) = if after_type.starts_with('/') {
            match after_type.find(',') {
                Some(idx) => (after_type[..idx].to_string(), &after_type[idx + 1..]),
                None => (after_type.to_string(), ""),
            }
        } else {
            ("/".to_string(), after_type)
        };
        if data_part.is_empty() {
            return Ok(Self {
                packet_type,
                namespace,
                event: None,
                payload: StateValue::Null,
            });
        }
        let val = parse_json(data_part).unwrap_or(StateValue::Text(data_part.to_string()));
        if let StateValue::Array(items) = &val {
            if let Some(StateValue::Text(ev)) = items.first() {
                return Ok(Self {
                    packet_type,
                    namespace,
                    event: Some(ev.clone()),
                    payload: items.get(1).cloned().unwrap_or(StateValue::Null),
                });
            }
        }
        Ok(Self {
            packet_type,
            namespace,
            event: None,
            payload: val,
        })
    }
}

/// Pure-Rust Axios-compatible response wrapper around PingNative's native HTTP client.
/// Preserves `{ status, statusText, headers, data }` response semantics.
pub fn axios_response_object(status: i64, body_text: &str) -> StateValue {
    let data = parse_json(body_text).unwrap_or_else(|_| StateValue::Text(body_text.to_string()));
    let mut map = BTreeMap::new();
    map.insert("status".to_string(), StateValue::Int(status));
    map.insert(
        "statusText".to_string(),
        StateValue::Text(if (200..300).contains(&status) {
            "OK".to_string()
        } else {
            format!("HTTP {status}")
        }),
    );
    map.insert(
        "ok".to_string(),
        StateValue::Bool((200..300).contains(&status)),
    );
    map.insert("headers".to_string(), StateValue::Object(BTreeMap::new()));
    map.insert("data".to_string(), data);
    StateValue::Object(map)
}

/// Pure-Rust Lodash-compatible helpers for AOT expressions.
pub fn lodash_uniq(val: &StateValue) -> StateValue {
    let StateValue::Array(items) = val else {
        return StateValue::Array(Vec::new());
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in items {
        let key = stringify_json(item);
        if seen.insert(key) {
            out.push(item.clone());
        }
    }
    StateValue::Array(out)
}

pub fn lodash_compact(val: &StateValue) -> StateValue {
    let StateValue::Array(items) = val else {
        return StateValue::Array(Vec::new());
    };
    StateValue::Array(items.iter().filter(|v| v.as_bool()).cloned().collect())
}

pub fn lodash_flatten(val: &StateValue) -> StateValue {
    let StateValue::Array(items) = val else {
        return StateValue::Array(Vec::new());
    };
    let mut out = Vec::new();
    for item in items {
        if let StateValue::Array(inner) = item {
            out.extend(inner.iter().cloned());
        } else {
            out.push(item.clone());
        }
    }
    StateValue::Array(out)
}

pub fn lodash_chunk(val: &StateValue, size: i64) -> StateValue {
    let StateValue::Array(items) = val else {
        return StateValue::Array(Vec::new());
    };
    let sz = size.max(1) as usize;
    let out = items
        .chunks(sz)
        .map(|slice| StateValue::Array(slice.to_vec()))
        .collect();
    StateValue::Array(out)
}

pub fn lodash_capitalize(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = first.to_uppercase().to_string();
    out.push_str(&chars.as_str().to_lowercase());
    out
}

/// Evaluates a Zod-compatible validation descriptor encoded as JSON rules.
/// Descriptor format: `{ "kind": "object"|"string"|"number"|"boolean", "min"?: n, "max"?: n, "email"?: bool, "optional"?: bool, "fields"?: { ... } }`
pub fn zod_safe_parse_json_spec(spec_json: &str, value: &StateValue) -> StateValue {
    let Ok(spec) = parse_json(spec_json) else {
        return zod_err("Invalid schema specification");
    };
    match validate_zod_node(&spec, value, "$") {
        Ok(normalized) => {
            let mut res = BTreeMap::new();
            res.insert("success".to_string(), StateValue::Bool(true));
            res.insert("data".to_string(), normalized);
            res.insert("error".to_string(), StateValue::Null);
            StateValue::Object(res)
        }
        Err(msg) => zod_err(&msg),
    }
}

fn zod_err(msg: &str) -> StateValue {
    let mut err_obj = BTreeMap::new();
    err_obj.insert("message".to_string(), StateValue::Text(msg.to_string()));
    let mut res = BTreeMap::new();
    res.insert("success".to_string(), StateValue::Bool(false));
    res.insert("data".to_string(), StateValue::Null);
    res.insert("error".to_string(), StateValue::Object(err_obj));
    StateValue::Object(res)
}

fn validate_zod_node(
    spec: &StateValue,
    val: &StateValue,
    path: &str,
) -> Result<StateValue, String> {
    let StateValue::Object(rules) = spec else {
        return Ok(val.clone());
    };
    let optional = rules.get("optional").is_some_and(StateValue::as_bool);
    if matches!(val, StateValue::Null) {
        if optional {
            return Ok(StateValue::Null);
        }
        return Err(format!("{path}: Required"));
    }
    let kind = rules
        .get("kind")
        .map(StateValue::display)
        .unwrap_or_else(|| "any".to_string());
    match kind.as_str() {
        "string" => {
            let StateValue::Text(s) = val else {
                return Err(format!("{path}: Expected string"));
            };
            if let Some(min) = rules.get("min").map(StateValue::as_i64) {
                if (s.chars().count() as i64) < min {
                    return Err(format!(
                        "{path}: String must contain at least {min} character(s)"
                    ));
                }
            }
            if let Some(max) = rules.get("max").map(StateValue::as_i64) {
                if (s.chars().count() as i64) > max {
                    return Err(format!(
                        "{path}: String must contain at most {max} character(s)"
                    ));
                }
            }
            if rules.get("email").is_some_and(StateValue::as_bool) {
                let valid = s.contains('@') && s.split('@').nth(1).is_some_and(|d| d.contains('.'));
                if !valid {
                    return Err(format!("{path}: Invalid email"));
                }
            }
            Ok(val.clone())
        }
        "number" => {
            let num = match val {
                StateValue::Int(i) => *i as f64,
                StateValue::Float(f) => *f,
                _ => return Err(format!("{path}: Expected number")),
            };
            if let Some(min) = rules.get("min").map(StateValue::as_f64) {
                if num < min {
                    return Err(format!("{path}: Number must be >= {min}"));
                }
            }
            if let Some(max) = rules.get("max").map(StateValue::as_f64) {
                if num > max {
                    return Err(format!("{path}: Number must be <= {max}"));
                }
            }
            Ok(val.clone())
        }
        "boolean" => match val {
            StateValue::Bool(_) => Ok(val.clone()),
            _ => Err(format!("{path}: Expected boolean")),
        },
        "object" => {
            let StateValue::Object(obj) = val else {
                return Err(format!("{path}: Expected object"));
            };
            let Some(StateValue::Object(fields)) = rules.get("fields") else {
                return Ok(val.clone());
            };
            let mut out = BTreeMap::new();
            for (k, field_spec) in fields {
                let field_val = obj.get(k).unwrap_or(&StateValue::Null);
                let checked = validate_zod_node(field_spec, field_val, &format!("{path}.{k}"))?;
                if !matches!(checked, StateValue::Null) {
                    out.insert(k.clone(), checked);
                }
            }
            Ok(StateValue::Object(out))
        }
        _ => Ok(val.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_web_url_and_search_params() {
        let url = WebUrl::parse(
            "https://api.example.com:8443/v1/users?page=2&tag=rust+aot&tag=native#top",
        )
        .expect("valid URL");
        assert_eq!(url.protocol, "https:");
        assert_eq!(url.hostname, "api.example.com");
        assert_eq!(url.port, "8443");
        assert_eq!(url.pathname, "/v1/users");
        assert_eq!(url.hash, "#top");

        let mut params = url.search_params();
        assert_eq!(params.get("page"), Some("2"));
        assert_eq!(params.get_all("tag"), vec!["rust aot", "native"]);
        params.set("page", "3");
        params.delete("tag");
        assert_eq!(params.serialize(), "page=3");
    }

    #[test]
    fn encodes_decodes_buffer_text_socketio_and_uuid() {
        let enc = TextEncoder::encode("PingNative 🚀");
        assert_eq!(TextDecoder::decode(&enc), "PingNative 🚀");

        let buf = NodeBuffer::from_utf8("pingnative");
        let b64 = buf.to_base64();
        let dec = NodeBuffer::from_base64(&b64).expect("decode base64");
        assert_eq!(dec.to_utf8(), "pingnative");

        let pkt =
            SocketIoPacket::encode_event("/chat", "message", &StateValue::Text("hello".into()));
        assert_eq!(pkt, "42/chat,[\"message\",\"hello\"]");
        let parsed = SocketIoPacket::decode(&pkt).expect("decode socketio");
        assert_eq!(parsed.namespace, "/chat");
        assert_eq!(parsed.event.as_deref(), Some("message"));
        assert_eq!(parsed.payload, StateValue::Text("hello".into()));

        let id = random_uuid_v4();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
    }

    #[test]
    fn validates_zod_specs_and_lodash_helpers() {
        let spec = r#"{"kind":"object","fields":{"name":{"kind":"string","min":2},"email":{"kind":"string","email":true},"age":{"kind":"number","min":18}}}"#;
        let valid =
            parse_json(r#"{"name":"Ravindra","email":"dev@pingnative.dev","age":25}"#).unwrap();
        let ok_res = zod_safe_parse_json_spec(spec, &valid);
        let StateValue::Object(ok_map) = ok_res else {
            panic!("expected object");
        };
        assert_eq!(ok_map.get("success"), Some(&StateValue::Bool(true)));

        let bad = parse_json(r#"{"name":"A","email":"invalid","age":12}"#).unwrap();
        let err_res = zod_safe_parse_json_spec(spec, &bad);
        let StateValue::Object(err_map) = err_res else {
            panic!("expected object");
        };
        assert_eq!(err_map.get("success"), Some(&StateValue::Bool(false)));

        let arr = StateValue::Array(vec![
            StateValue::Int(1),
            StateValue::Int(1),
            StateValue::Int(2),
            StateValue::Int(3),
        ]);
        assert_eq!(
            lodash_uniq(&arr),
            StateValue::Array(vec![
                StateValue::Int(1),
                StateValue::Int(2),
                StateValue::Int(3)
            ])
        );
        assert_eq!(lodash_capitalize("pING"), "Ping");
    }
}
