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

pub fn fill_os_csprng_bytes(buf: &mut [u8]) -> Result<(), String> {
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(
                h_algorithm: *mut std::ffi::c_void,
                pb_buffer: *mut u8,
                cb_buffer: u32,
                dw_flags: u32,
            ) -> i32;
        }
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        // SAFETY: Valid slice pointer and byte length passed to Windows BCryptGenRandom CSPRNG.
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status >= 0 {
            return Ok(());
        }
        Err(format!(
            "BCryptGenRandom failed with NTSTATUS 0x{status:08x}"
        ))
    }
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut f = std::fs::File::open("/dev/urandom")
            .map_err(|e| format!("Failed to open /dev/urandom: {e}"))?;
        f.read_exact(buf)
            .map_err(|e| format!("Failed reading /dev/urandom: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(windows, unix)))]
    {
        Err("OS CSPRNG unavailable on target platform".into())
    }
}

/// RFC-4122 v4 UUID helper (`crypto.randomUUID()`) backed by the OS CSPRNG (`BCryptGenRandom` on Windows, `/dev/urandom` on Unix).
pub fn random_uuid_v4() -> String {
    let mut b = [0u8; 16];
    if fill_os_csprng_bytes(&mut b).is_err() {
        panic!("OS cryptographically secure PRNG unavailable for crypto.randomUUID()");
    }
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

/// Fills `len` bytes using the OS CSPRNG (`BCryptGenRandom` on Windows, `/dev/urandom` on Unix).
pub fn js_crypto_get_random_values(target: &StateValue) -> StateValue {
    let n = match target {
        StateValue::Array(a) => a.len(),
        StateValue::Int(k) => (*k).max(0) as usize,
        _ => 16,
    }
    .min(65_536);
    let mut buf = vec![0u8; n];
    if fill_os_csprng_bytes(&mut buf).is_err() {
        panic!("OS cryptographically secure PRNG unavailable for crypto.getRandomValues()");
    }
    StateValue::Array(buf.into_iter().map(|b| StateValue::Int(b as i64)).collect())
}

/// Returns current UNIX epoch milliseconds.
pub fn js_date_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m as u32, d as u32)
}

fn ms_to_utc_parts(ms: i64) -> (i64, u32, u32, u32, u32, u32, u32, u32) {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    let (y, m, d) = civil_from_days(days);
    let weekday = ((days + 4).rem_euclid(7)) as u32; // 1970-01-01 was Thursday (4)
    let hour = (rem / 3_600_000) as u32;
    let rem_h = rem % 3_600_000;
    let min = (rem_h / 60_000) as u32;
    let rem_m = rem_h % 60_000;
    let sec = (rem_m / 1_000) as u32;
    let millis = (rem_m % 1_000) as u32;
    (y, m, d, weekday, hour, min, sec, millis)
}

/// Parses ISO-8601 date strings (`YYYY-MM-DD`, `YYYY-MM-DDTHH:MM:SS(.sss)?Z|+/-HH:MM`) into epoch ms.
pub fn js_date_parse_ms(input: &str) -> Option<i64> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let (date_part, time_part) = match s.find(['T', 't', ' ']) {
        Some(idx) => (&s[..idx], Some(&s[idx + 1..])),
        None => (s, None),
    };
    let mut dp = date_part.split('-');
    let year: i64 = dp.next()?.parse().ok()?;
    let month: i64 = dp.next().unwrap_or("1").parse().ok()?;
    let day: i64 = dp.next().unwrap_or("1").parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let base_days = days_from_civil(year, month, day);
    let mut ms = base_days * 86_400_000;
    if let Some(tp_raw) = time_part {
        let mut tz_offset_ms = 0i64;
        let tp = if let Some(stripped) = tp_raw
            .strip_suffix('Z')
            .or_else(|| tp_raw.strip_suffix('z'))
        {
            stripped
        } else if let Some(pos) = tp_raw.rfind(['+', '-']) {
            let sign = if &tp_raw[pos..pos + 1] == "-" { -1 } else { 1 };
            let off_str = &tp_raw[pos + 1..];
            let (oh, om) = match off_str.split_once(':') {
                Some((h, m)) => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
                None if off_str.len() == 4 => (
                    off_str[..2].parse::<i64>().ok()?,
                    off_str[2..].parse::<i64>().ok()?,
                ),
                None => (off_str.parse::<i64>().ok()?, 0),
            };
            tz_offset_ms = sign * (oh * 3_600_000 + om * 60_000);
            &tp_raw[..pos]
        } else {
            tp_raw
        };
        let mut tparts = tp.split(':');
        let h: i64 = tparts.next().unwrap_or("0").parse().ok()?;
        let m: i64 = tparts.next().unwrap_or("0").parse().ok()?;
        let sec_raw = tparts.next().unwrap_or("0");
        let (sec, millis) = match sec_raw.split_once('.') {
            Some((s_str, f_str)) => {
                let s_val: i64 = s_str.parse().ok()?;
                let padded = format!("{f_str:0<3}");
                let ms_val: i64 = padded[..3].parse().unwrap_or(0);
                (s_val, ms_val)
            }
            None => (sec_raw.parse::<i64>().ok()?, 0),
        };
        ms += h * 3_600_000 + m * 60_000 + sec * 1_000 + millis - tz_offset_ms;
    }
    Some(ms)
}

/// Computes `Date.UTC(year, monthIndex, day?, hour?, min?, sec?, ms?)`.
pub fn js_date_utc_ms(args: &[StateValue]) -> i64 {
    let mut y = args.first().map(StateValue::as_i64).unwrap_or(1970);
    if (0..100).contains(&y) {
        y += 1900;
    }
    let m0 = args.get(1).map(StateValue::as_i64).unwrap_or(0);
    let y_adj = y + m0.div_euclid(12);
    let m1 = m0.rem_euclid(12) + 1;
    let d = args.get(2).map(StateValue::as_i64).unwrap_or(1);
    let hh = args.get(3).map(StateValue::as_i64).unwrap_or(0);
    let mm = args.get(4).map(StateValue::as_i64).unwrap_or(0);
    let ss = args.get(5).map(StateValue::as_i64).unwrap_or(0);
    let ms = args.get(6).map(StateValue::as_i64).unwrap_or(0);
    days_from_civil(y_adj, m1, 1) * 86_400_000
        + (d - 1) * 86_400_000
        + hh * 3_600_000
        + mm * 60_000
        + ss * 1_000
        + ms
}

pub fn make_js_date_object(ms: i64) -> StateValue {
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("Date".into()));
    m.insert("__ms".into(), StateValue::Int(ms));
    StateValue::Object(m)
}

pub fn is_js_date_object(val: &StateValue) -> Option<i64> {
    if let StateValue::Object(m) = val {
        if m.get("__type").is_some_and(|v| v.display() == "Date") {
            return m.get("__ms").map(StateValue::as_i64);
        }
    }
    None
}

/// Constructs a `Date` object matching `new Date(...)` semantics (using UTC calendar consistently).
pub fn js_date_new(args: &[StateValue]) -> StateValue {
    let ms = match args.len() {
        0 => js_date_now_ms(),
        1 => match &args[0] {
            StateValue::Int(n) => *n,
            StateValue::Float(f) => *f as i64,
            other => {
                if let Some(existing) = is_js_date_object(other) {
                    existing
                } else {
                    js_date_parse_ms(&other.display()).unwrap_or(0)
                }
            }
        },
        _ => js_date_utc_ms(args),
    };
    make_js_date_object(ms)
}

pub fn js_date_iso(ms: i64) -> String {
    let (y, m, d, _, hh, mm, ss, millis) = ms_to_utc_parts(ms);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}.{millis:03}Z")
}

/// Invokes a standard `Date.prototype.*` method, returning `(return_value, optional_mutated_date)`.
pub fn js_date_call(
    date_val: &StateValue,
    method: &str,
    args: &[StateValue],
) -> (StateValue, Option<StateValue>) {
    let Some(ms) = is_js_date_object(date_val) else {
        return (StateValue::Null, None);
    };
    let (y, m, d, wd, hh, mm, ss, millis) = ms_to_utc_parts(ms);
    match method {
        "getTime" | "valueOf" => (StateValue::Int(ms), None),
        "getFullYear" | "getUTCFullYear" => (StateValue::Int(y), None),
        "getMonth" | "getUTCMonth" => (StateValue::Int(m as i64 - 1), None),
        "getDate" | "getUTCDate" => (StateValue::Int(d as i64), None),
        "getDay" | "getUTCDay" => (StateValue::Int(wd as i64), None),
        "getHours" | "getUTCHours" => (StateValue::Int(hh as i64), None),
        "getMinutes" | "getUTCMinutes" => (StateValue::Int(mm as i64), None),
        "getSeconds" | "getUTCSeconds" => (StateValue::Int(ss as i64), None),
        "getMilliseconds" | "getUTCMilliseconds" => (StateValue::Int(millis as i64), None),
        "getTimezoneOffset" => (StateValue::Int(0), None),
        "toISOString" | "toJSON" => (StateValue::Text(js_date_iso(ms)), None),
        "setTime" => {
            let next_ms = args.first().map(StateValue::as_i64).unwrap_or(ms);
            (StateValue::Int(next_ms), Some(make_js_date_object(next_ms)))
        }
        "setDate" | "setUTCDate" => {
            let new_d = args.first().map(StateValue::as_i64).unwrap_or(d as i64);
            let next_ms = js_date_utc_ms(&[
                StateValue::Int(y),
                StateValue::Int(m as i64 - 1),
                StateValue::Int(new_d),
                StateValue::Int(hh as i64),
                StateValue::Int(mm as i64),
                StateValue::Int(ss as i64),
                StateValue::Int(millis as i64),
            ]);
            (StateValue::Int(next_ms), Some(make_js_date_object(next_ms)))
        }
        "setMonth" | "setUTCMonth" => {
            let new_m = args.first().map(StateValue::as_i64).unwrap_or(m as i64 - 1);
            let new_d = args.get(1).map(StateValue::as_i64).unwrap_or(d as i64);
            let next_ms = js_date_utc_ms(&[
                StateValue::Int(y),
                StateValue::Int(new_m),
                StateValue::Int(new_d),
                StateValue::Int(hh as i64),
                StateValue::Int(mm as i64),
                StateValue::Int(ss as i64),
                StateValue::Int(millis as i64),
            ]);
            (StateValue::Int(next_ms), Some(make_js_date_object(next_ms)))
        }
        "setFullYear" | "setUTCFullYear" => {
            let new_y = args.first().map(StateValue::as_i64).unwrap_or(y);
            let new_m = args.get(1).map(StateValue::as_i64).unwrap_or(m as i64 - 1);
            let new_d = args.get(2).map(StateValue::as_i64).unwrap_or(d as i64);
            let next_ms = js_date_utc_ms(&[
                StateValue::Int(new_y),
                StateValue::Int(new_m),
                StateValue::Int(new_d),
                StateValue::Int(hh as i64),
                StateValue::Int(mm as i64),
                StateValue::Int(ss as i64),
                StateValue::Int(millis as i64),
            ]);
            (StateValue::Int(next_ms), Some(make_js_date_object(next_ms)))
        }
        "setHours" | "setUTCHours" => {
            let nh = args.first().map(StateValue::as_i64).unwrap_or(hh as i64);
            let nm = args.get(1).map(StateValue::as_i64).unwrap_or(mm as i64);
            let ns = args.get(2).map(StateValue::as_i64).unwrap_or(ss as i64);
            let nms = args.get(3).map(StateValue::as_i64).unwrap_or(millis as i64);
            let next_ms = js_date_utc_ms(&[
                StateValue::Int(y),
                StateValue::Int(m as i64 - 1),
                StateValue::Int(d as i64),
                StateValue::Int(nh),
                StateValue::Int(nm),
                StateValue::Int(ns),
                StateValue::Int(nms),
            ]);
            (StateValue::Int(next_ms), Some(make_js_date_object(next_ms)))
        }
        "setMinutes" | "setUTCMinutes" => {
            let nm = args.first().map(StateValue::as_i64).unwrap_or(mm as i64);
            let ns = args.get(1).map(StateValue::as_i64).unwrap_or(ss as i64);
            let nms = args.get(2).map(StateValue::as_i64).unwrap_or(millis as i64);
            let next_ms = js_date_utc_ms(&[
                StateValue::Int(y),
                StateValue::Int(m as i64 - 1),
                StateValue::Int(d as i64),
                StateValue::Int(hh as i64),
                StateValue::Int(nm),
                StateValue::Int(ns),
                StateValue::Int(nms),
            ]);
            (StateValue::Int(next_ms), Some(make_js_date_object(next_ms)))
        }
        "setSeconds" | "setUTCSeconds" => {
            let ns = args.first().map(StateValue::as_i64).unwrap_or(ss as i64);
            let nms = args.get(1).map(StateValue::as_i64).unwrap_or(millis as i64);
            let next_ms = js_date_utc_ms(&[
                StateValue::Int(y),
                StateValue::Int(m as i64 - 1),
                StateValue::Int(d as i64),
                StateValue::Int(hh as i64),
                StateValue::Int(mm as i64),
                StateValue::Int(ns),
                StateValue::Int(nms),
            ]);
            (StateValue::Int(next_ms), Some(make_js_date_object(next_ms)))
        }
        "setMilliseconds" | "setUTCMilliseconds" => {
            let nms = args
                .first()
                .map(StateValue::as_i64)
                .unwrap_or(millis as i64);
            let next_ms = js_date_utc_ms(&[
                StateValue::Int(y),
                StateValue::Int(m as i64 - 1),
                StateValue::Int(d as i64),
                StateValue::Int(hh as i64),
                StateValue::Int(mm as i64),
                StateValue::Int(ss as i64),
                StateValue::Int(nms),
            ]);
            (StateValue::Int(next_ms), Some(make_js_date_object(next_ms)))
        }
        _ => (StateValue::Null, None),
    }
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
    axios_response_with_headers(status, body_text, BTreeMap::new())
}

/// Pure-Rust Axios-compatible response wrapper with explicit parsed headers map.
pub fn axios_response_with_headers(
    status: i64,
    body_text: &str,
    headers: BTreeMap<String, StateValue>,
) -> StateValue {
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
    map.insert("headers".to_string(), StateValue::Object(headers));
    map.insert("data".to_string(), data);
    StateValue::Object(map)
}

/// Builds an AxiosError-compatible structured error object (`message`, `name`, `code`, `status`, `response`).
pub fn axios_error_object(status: i64, body_text: &str, message: &str) -> StateValue {
    let response = axios_response_object(status, body_text);
    let mut map = BTreeMap::new();
    map.insert("isAxiosError".into(), StateValue::Bool(true));
    map.insert("name".into(), StateValue::Text("AxiosError".into()));
    map.insert("message".into(), StateValue::Text(message.to_string()));
    map.insert("status".into(), StateValue::Int(status));
    map.insert(
        "code".into(),
        StateValue::Text(
            if status >= 500 {
                "ERR_BAD_RESPONSE"
            } else if status >= 400 {
                "ERR_BAD_REQUEST"
            } else if message.to_ascii_lowercase().contains("abort")
                || message.to_ascii_lowercase().contains("cancel")
            {
                "ERR_CANCELED"
            } else {
                "ERR_NETWORK"
            }
            .to_string(),
        ),
    );
    map.insert("response".into(), response);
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

fn split_lodash_words(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for ch in s.chars() {
        if !ch.is_alphanumeric() {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
            continue;
        }
        if ch.is_uppercase() && prev_lower && !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
        prev_lower = ch.is_lowercase() || ch.is_numeric();
        cur.extend(ch.to_lowercase());
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

pub fn lodash_camel_case(s: &str) -> String {
    let words = split_lodash_words(s);
    let mut out = String::new();
    for (idx, w) in words.iter().enumerate() {
        if idx == 0 {
            out.push_str(w);
        } else {
            out.push_str(&lodash_capitalize(w));
        }
    }
    out
}

pub fn lodash_kebab_case(s: &str) -> String {
    split_lodash_words(s).join("-")
}

pub fn lodash_snake_case(s: &str) -> String {
    split_lodash_words(s).join("_")
}

pub fn lodash_truncate(s: &str, max_len: usize) -> String {
    let count = s.chars().count();
    if count <= max_len {
        return s.to_string();
    }
    if max_len <= 3 {
        return "...".chars().take(max_len).collect();
    }
    let mut out: String = s.chars().take(max_len - 3).collect();
    out.push_str("...");
    out
}

pub fn lodash_pick(obj: &StateValue, keys: &StateValue) -> StateValue {
    let StateValue::Object(src) = obj else {
        return StateValue::Object(BTreeMap::new());
    };
    let mut out = BTreeMap::new();
    match keys {
        StateValue::Array(arr) => {
            for k in arr {
                let key = k.display();
                if let Some(v) = src.get(&key) {
                    out.insert(key, v.clone());
                }
            }
        }
        StateValue::Text(key) => {
            if let Some(v) = src.get(key) {
                out.insert(key.clone(), v.clone());
            }
        }
        _ => {}
    }
    StateValue::Object(out)
}

pub fn lodash_omit(obj: &StateValue, keys: &StateValue) -> StateValue {
    let StateValue::Object(src) = obj else {
        return StateValue::Object(BTreeMap::new());
    };
    let mut drop_keys = BTreeSet::new();
    match keys {
        StateValue::Array(arr) => {
            for k in arr {
                drop_keys.insert(k.display());
            }
        }
        StateValue::Text(key) => {
            drop_keys.insert(key.clone());
        }
        _ => {}
    }
    let mut out = BTreeMap::new();
    for (k, v) in src {
        if !drop_keys.contains(k) {
            out.insert(k.clone(), v.clone());
        }
    }
    StateValue::Object(out)
}

pub fn lodash_group_by(val: &StateValue, key: &str) -> StateValue {
    let mut groups: BTreeMap<String, Vec<StateValue>> = BTreeMap::new();
    for item in val.items() {
        let gkey = if key.is_empty() {
            item.display()
        } else {
            item.get_prop(key).display()
        };
        groups.entry(gkey).or_default().push(item.clone());
    }
    let map = groups
        .into_iter()
        .map(|(k, v)| (k, StateValue::Array(v)))
        .collect();
    StateValue::Object(map)
}

pub fn lodash_sort_by(val: &StateValue, key: &str) -> StateValue {
    let mut items = val.items().to_vec();
    items.sort_by(|a, b| {
        let av = if key.is_empty() {
            a.clone()
        } else {
            a.get_prop(key)
        };
        let bv = if key.is_empty() {
            b.clone()
        } else {
            b.get_prop(key)
        };
        match (&av, &bv) {
            (StateValue::Int(x), StateValue::Int(y)) => x.cmp(y),
            (StateValue::Float(x), StateValue::Float(y)) => {
                x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
            }
            _ => av.display().cmp(&bv.display()),
        }
    });
    StateValue::Array(items)
}

pub fn lodash_get(obj: &StateValue, path: &str, default: StateValue) -> StateValue {
    let mut cur = obj;
    for seg in path.split('.').filter(|s| !s.is_empty()) {
        match cur {
            StateValue::Object(map) => match map.get(seg) {
                Some(next) => cur = next,
                None => return default,
            },
            StateValue::Array(arr) => {
                if let Ok(idx) = seg.parse::<usize>() {
                    match arr.get(idx) {
                        Some(next) => cur = next,
                        None => return default,
                    }
                } else {
                    return default;
                }
            }
            _ => return default,
        }
    }
    if matches!(cur, StateValue::Null) {
        default
    } else {
        cur.clone()
    }
}

/// Evaluates a Zod-compatible validation descriptor encoded as JSON rules.
/// Supports `object`, `string`, `number`, `boolean`, `array`, `enum`, `literal`, `union`,
/// modifiers (`optional`, `nullable`, `default`, `min`, `max`, `email`, `url`, `uuid`, `regex`),
/// and populates structured `error.issues` alongside `error.message`.
pub fn zod_safe_parse_json_spec(spec_json: &str, value: &StateValue) -> StateValue {
    let Ok(spec) = parse_json(spec_json) else {
        return zod_err(vec![ZodIssue {
            path: Vec::new(),
            code: "custom".into(),
            message: "Invalid schema specification".into(),
        }]);
    };
    let mut issues = Vec::new();
    let normalized = validate_zod_node(&spec, value, &[], &mut issues);
    if issues.is_empty() {
        let mut res = BTreeMap::new();
        res.insert("success".to_string(), StateValue::Bool(true));
        res.insert("data".to_string(), normalized);
        res.insert("error".to_string(), StateValue::Null);
        StateValue::Object(res)
    } else {
        zod_err(issues)
    }
}

#[derive(Debug, Clone)]
struct ZodIssue {
    path: Vec<StateValue>,
    code: String,
    message: String,
}

fn zod_err(issues: Vec<ZodIssue>) -> StateValue {
    let msg = issues
        .iter()
        .map(|i| {
            let p: Vec<String> = i.path.iter().map(StateValue::display).collect();
            if p.is_empty() {
                i.message.clone()
            } else {
                format!("{}: {}", p.join("."), i.message)
            }
        })
        .collect::<Vec<_>>()
        .join("; ");
    let issue_vals = issues
        .into_iter()
        .map(|i| {
            let mut m = BTreeMap::new();
            m.insert("code".into(), StateValue::Text(i.code));
            m.insert("path".into(), StateValue::Array(i.path));
            m.insert("message".into(), StateValue::Text(i.message));
            StateValue::Object(m)
        })
        .collect();
    let mut err_obj = BTreeMap::new();
    err_obj.insert("message".to_string(), StateValue::Text(msg));
    err_obj.insert("issues".to_string(), StateValue::Array(issue_vals));
    let mut res = BTreeMap::new();
    res.insert("success".to_string(), StateValue::Bool(false));
    res.insert("data".to_string(), StateValue::Null);
    res.insert("error".to_string(), StateValue::Object(err_obj));
    StateValue::Object(res)
}

fn validate_zod_node(
    spec: &StateValue,
    val: &StateValue,
    path: &[StateValue],
    issues: &mut Vec<ZodIssue>,
) -> StateValue {
    let StateValue::Object(rules) = spec else {
        return val.clone();
    };
    let optional = rules.get("optional").is_some_and(StateValue::as_bool);
    let nullable = rules.get("nullable").is_some_and(StateValue::as_bool);
    if matches!(val, StateValue::Null) {
        if let Some(def) = rules.get("default") {
            return def.clone();
        }
        if optional || nullable {
            return StateValue::Null;
        }
        issues.push(ZodIssue {
            path: path.to_vec(),
            code: "invalid_type".into(),
            message: "Required".into(),
        });
        return StateValue::Null;
    }
    let kind = rules
        .get("kind")
        .map(StateValue::display)
        .unwrap_or_else(|| "any".to_string());
    match kind.as_str() {
        "string" => {
            let StateValue::Text(s) = val else {
                issues.push(ZodIssue {
                    path: path.to_vec(),
                    code: "invalid_type".into(),
                    message: "Expected string".into(),
                });
                return val.clone();
            };
            if let Some(min) = rules.get("min").map(StateValue::as_i64) {
                if (s.chars().count() as i64) < min {
                    issues.push(ZodIssue {
                        path: path.to_vec(),
                        code: "too_small".into(),
                        message: format!("String must contain at least {min} character(s)"),
                    });
                }
            }
            if let Some(max) = rules.get("max").map(StateValue::as_i64) {
                if (s.chars().count() as i64) > max {
                    issues.push(ZodIssue {
                        path: path.to_vec(),
                        code: "too_big".into(),
                        message: format!("String must contain at most {max} character(s)"),
                    });
                }
            }
            if rules.get("email").is_some_and(StateValue::as_bool) {
                let valid = s.contains('@')
                    && s.split('@').nth(1).is_some_and(|d| {
                        d.contains('.') && !d.starts_with('.') && !d.ends_with('.')
                    });
                if !valid {
                    issues.push(ZodIssue {
                        path: path.to_vec(),
                        code: "invalid_string".into(),
                        message: "Invalid email".into(),
                    });
                }
            }
            if rules.get("url").is_some_and(StateValue::as_bool) && WebUrl::parse(s).is_err() {
                issues.push(ZodIssue {
                    path: path.to_vec(),
                    code: "invalid_string".into(),
                    message: "Invalid url".into(),
                });
            }
            if rules.get("uuid").is_some_and(StateValue::as_bool)
                && !js_regex_test(
                    "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
                    "i",
                    s,
                )
            {
                issues.push(ZodIssue {
                    path: path.to_vec(),
                    code: "invalid_string".into(),
                    message: "Invalid uuid".into(),
                });
            }
            if let Some(StateValue::Text(pat)) = rules.get("regex") {
                if !js_regex_test(pat, "", s) {
                    issues.push(ZodIssue {
                        path: path.to_vec(),
                        code: "invalid_string".into(),
                        message: "Invalid".into(),
                    });
                }
            }
            val.clone()
        }
        "number" => {
            let num = match val {
                StateValue::Int(i) => *i as f64,
                StateValue::Float(f) => *f,
                _ => {
                    issues.push(ZodIssue {
                        path: path.to_vec(),
                        code: "invalid_type".into(),
                        message: "Expected number".into(),
                    });
                    return val.clone();
                }
            };
            if let Some(min) = rules.get("min").map(StateValue::as_f64) {
                if num < min {
                    issues.push(ZodIssue {
                        path: path.to_vec(),
                        code: "too_small".into(),
                        message: format!("Number must be >= {min}"),
                    });
                }
            }
            if let Some(max) = rules.get("max").map(StateValue::as_f64) {
                if num > max {
                    issues.push(ZodIssue {
                        path: path.to_vec(),
                        code: "too_big".into(),
                        message: format!("Number must be <= {max}"),
                    });
                }
            }
            val.clone()
        }
        "boolean" => {
            if !matches!(val, StateValue::Bool(_)) {
                issues.push(ZodIssue {
                    path: path.to_vec(),
                    code: "invalid_type".into(),
                    message: "Expected boolean".into(),
                });
            }
            val.clone()
        }
        "literal" => {
            if let Some(expected) = rules.get("value") {
                if val != expected {
                    issues.push(ZodIssue {
                        path: path.to_vec(),
                        code: "invalid_literal".into(),
                        message: format!("Invalid literal value, expected {}", expected.display()),
                    });
                }
            }
            val.clone()
        }
        "enum" => {
            let Some(StateValue::Array(vals)) = rules.get("values") else {
                return val.clone();
            };
            if !vals.contains(val) {
                let choices: Vec<String> = vals.iter().map(StateValue::display).collect();
                issues.push(ZodIssue {
                    path: path.to_vec(),
                    code: "invalid_enum_value".into(),
                    message: format!(
                        "Invalid enum value, expected one of [{}]",
                        choices.join(", ")
                    ),
                });
            }
            val.clone()
        }
        "array" => {
            let StateValue::Array(items) = val else {
                issues.push(ZodIssue {
                    path: path.to_vec(),
                    code: "invalid_type".into(),
                    message: "Expected array".into(),
                });
                return val.clone();
            };
            if let Some(min) = rules.get("min").map(StateValue::as_i64) {
                if (items.len() as i64) < min {
                    issues.push(ZodIssue {
                        path: path.to_vec(),
                        code: "too_small".into(),
                        message: format!("Array must contain at least {min} element(s)"),
                    });
                }
            }
            if let Some(max) = rules.get("max").map(StateValue::as_i64) {
                if (items.len() as i64) > max {
                    issues.push(ZodIssue {
                        path: path.to_vec(),
                        code: "too_big".into(),
                        message: format!("Array must contain at most {max} element(s)"),
                    });
                }
            }
            if let Some(item_spec) = rules.get("items") {
                let mut out = Vec::with_capacity(items.len());
                for (i, item) in items.iter().enumerate() {
                    let mut p = path.to_vec();
                    p.push(StateValue::Int(i as i64));
                    out.push(validate_zod_node(item_spec, item, &p, issues));
                }
                StateValue::Array(out)
            } else {
                val.clone()
            }
        }
        "union" => {
            let Some(StateValue::Array(opts)) = rules.get("options") else {
                return val.clone();
            };
            for opt in opts {
                let mut sub_issues = Vec::new();
                let res = validate_zod_node(opt, val, path, &mut sub_issues);
                if sub_issues.is_empty() {
                    return res;
                }
            }
            issues.push(ZodIssue {
                path: path.to_vec(),
                code: "invalid_union".into(),
                message: "Invalid input: did not match any union option".into(),
            });
            val.clone()
        }
        "object" => {
            let StateValue::Object(obj) = val else {
                issues.push(ZodIssue {
                    path: path.to_vec(),
                    code: "invalid_type".into(),
                    message: "Expected object".into(),
                });
                return val.clone();
            };
            let Some(StateValue::Object(fields)) = rules.get("fields") else {
                return val.clone();
            };
            let mut out = BTreeMap::new();
            for (k, field_spec) in fields {
                let field_val = obj.get(k).unwrap_or(&StateValue::Null);
                let mut p = path.to_vec();
                p.push(StateValue::Text(k.clone()));
                let checked = validate_zod_node(field_spec, field_val, &p, issues);
                if !matches!(checked, StateValue::Null) {
                    out.insert(k.clone(), checked);
                }
            }
            StateValue::Object(out)
        }
        _ => val.clone(),
    }
}

/// Pure-Rust JavaScript `typeof` operator.
pub fn js_typeof(val: &StateValue) -> &'static str {
    match val {
        StateValue::Null => "object",
        StateValue::Bool(_) => "boolean",
        StateValue::Int(_) | StateValue::Float(_) => "number",
        StateValue::Text(t) => {
            if t.starts_with("__pn_fn:")
                || t.starts_with("__ping_fn__:")
                || t.starts_with("__pn_builtin:")
            {
                "function"
            } else {
                "string"
            }
        }
        StateValue::Array(_) => "object",
        StateValue::Object(m) => {
            if m.contains_key("__pn_bound_fn") {
                "function"
            } else {
                "object"
            }
        }
    }
}

/// Pure-Rust JS `Math.*` dispatch for AOT-compiled JS packages.
pub fn js_math_call(method: &str, args: &[StateValue]) -> StateValue {
    let a0 = args.first().map(StateValue::as_f64).unwrap_or(0.0);
    let a1 = args.get(1).map(StateValue::as_f64).unwrap_or(0.0);
    let num_val = |f: f64| -> StateValue {
        if f.is_finite() && f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
            StateValue::Int(f as i64)
        } else {
            StateValue::Float(f)
        }
    };
    match method {
        "abs" => num_val(a0.abs()),
        "floor" => StateValue::Int(a0.floor() as i64),
        "ceil" => StateValue::Int(a0.ceil() as i64),
        "round" => StateValue::Int(a0.round() as i64),
        "trunc" => StateValue::Int(a0.trunc() as i64),
        "sqrt" => num_val(a0.sqrt()),
        "log" => StateValue::Float(a0.ln()),
        "log10" => StateValue::Float(a0.log10()),
        "pow" => num_val(a0.powf(a1)),
        "sign" => StateValue::Int(if a0 > 0.0 {
            1
        } else if a0 < 0.0 {
            -1
        } else {
            0
        }),
        "min" => {
            if args.is_empty() {
                return StateValue::Float(f64::INFINITY);
            }
            let mut m = f64::INFINITY;
            for a in args {
                m = m.min(a.as_f64());
            }
            num_val(m)
        }
        "max" => {
            if args.is_empty() {
                return StateValue::Float(f64::NEG_INFINITY);
            }
            let mut m = f64::NEG_INFINITY;
            for a in args {
                m = m.max(a.as_f64());
            }
            num_val(m)
        }
        "random" => {
            let mut bytes = [0u8; 8];
            let _ = fill_os_csprng_bytes(&mut bytes);
            let u = u64::from_le_bytes(bytes) >> 11;
            StateValue::Float((u as f64) / ((1u64 << 53) as f64))
        }
        _ => StateValue::Null,
    }
}

/// Pure-Rust JS `Object.*` static methods (`keys`, `values`, `entries`, `assign`, `fromEntries`).
pub fn js_object_call(method: &str, args: &[StateValue]) -> StateValue {
    match method {
        "keys" | "getOwnPropertyNames" => {
            let Some(StateValue::Object(map)) = args.first() else {
                return StateValue::Array(Vec::new());
            };
            StateValue::Array(
                map.keys()
                    .filter(|k| {
                        !k.starts_with("__pn_")
                            && !k.starts_with("__cls")
                            && k.as_str() != "__proto"
                    })
                    .cloned()
                    .map(StateValue::Text)
                    .collect(),
            )
        }
        "values" => {
            let Some(StateValue::Object(map)) = args.first() else {
                return StateValue::Array(Vec::new());
            };
            StateValue::Array(
                map.iter()
                    .filter(|(k, _)| {
                        !k.starts_with("__pn_")
                            && !k.starts_with("__cls")
                            && k.as_str() != "__proto"
                    })
                    .map(|(_, v)| v.clone())
                    .collect(),
            )
        }
        "entries" => {
            let Some(StateValue::Object(map)) = args.first() else {
                return StateValue::Array(Vec::new());
            };
            StateValue::Array(
                map.iter()
                    .filter(|(k, _)| {
                        !k.starts_with("__pn_")
                            && !k.starts_with("__cls")
                            && k.as_str() != "__proto"
                    })
                    .map(|(k, v)| StateValue::Array(vec![StateValue::Text(k.clone()), v.clone()]))
                    .collect(),
            )
        }
        "fromEntries" => {
            let mut map = BTreeMap::new();
            if let Some(arr) = args.first() {
                for item in arr.items() {
                    let pair = item.items();
                    if pair.len() >= 2 {
                        map.insert(pair[0].display(), pair[1].clone());
                    }
                }
            }
            StateValue::Object(map)
        }
        "assign" => {
            let mut out = if let Some(StateValue::Object(m)) = args.first() {
                m.clone()
            } else {
                BTreeMap::new()
            };
            for src in args.iter().skip(1) {
                if let StateValue::Object(m) = src {
                    for (k, v) in m {
                        out.insert(k.clone(), v.clone());
                    }
                }
            }
            StateValue::Object(out)
        }
        "hasOwn" | "hasOwnProperty" => {
            let (Some(StateValue::Object(m)), Some(k)) = (args.first(), args.get(1)) else {
                return StateValue::Bool(false);
            };
            StateValue::Bool(m.contains_key(&k.display()))
        }
        "create" => {
            let mut out = match args.first() {
                Some(StateValue::Object(proto)) => {
                    let mut m = proto.clone();
                    m.insert("__proto".into(), StateValue::Object(proto.clone()));
                    m
                }
                _ => BTreeMap::new(),
            };
            if let Some(StateValue::Object(props)) = args.get(1) {
                for (k, desc) in props {
                    if let StateValue::Object(dm) = desc {
                        if let Some(val) = dm.get("value") {
                            out.insert(k.clone(), val.clone());
                        }
                    }
                }
            }
            StateValue::Object(out)
        }
        "getPrototypeOf" => args
            .first()
            .and_then(|o| match o {
                StateValue::Object(m) => m.get("__proto").cloned(),
                _ => None,
            })
            .unwrap_or(StateValue::Null),
        "freeze" | "seal" | "preventExtensions" => {
            args.first().cloned().unwrap_or(StateValue::Null)
        }
        _ => StateValue::Null,
    }
}

/// Pure-Rust `Array.from(...)` helper.
pub fn js_array_from(arg: &StateValue) -> StateValue {
    match arg {
        StateValue::Array(_) => arg.clone(),
        StateValue::Text(s) => {
            StateValue::Array(s.chars().map(|c| StateValue::Text(c.to_string())).collect())
        }
        StateValue::Object(map) => {
            if let Some(StateValue::Array(items)) = map.get("__items") {
                return StateValue::Array(items.clone());
            }
            if let Some(len) = map.get("length").map(StateValue::as_i64) {
                let n = len.max(0) as usize;
                let mut out = Vec::with_capacity(n);
                for i in 0..n {
                    out.push(map.get(&i.to_string()).cloned().unwrap_or(StateValue::Null));
                }
                return StateValue::Array(out);
            }
            StateValue::Array(Vec::new())
        }
        _ => StateValue::Array(Vec::new()),
    }
}

/// Pure-Rust mini-RegExp engine for JS `RegExp.test()`, `RegExp.exec()`, `String.replace()`, `String.split()`, and `String.match()`.
pub fn js_regex_test(pattern: &str, flags: &str, input: &str) -> bool {
    let chars: Vec<char> = input.chars().collect();
    let (ast, group_count) = parse_mini_regex_caps(pattern);
    let ci = flags.contains('i');
    let ml = flags.contains('m');
    let mut caps = vec![None; group_count];
    find_regex_match_caps(&ast, &chars, 0, ci, ml, &mut caps).is_some()
}

pub fn js_regex_find_caps(
    pattern: &str,
    flags: &str,
    input: &str,
    from: usize,
) -> Option<(usize, usize, Vec<Option<String>>)> {
    let chars: Vec<char> = input.chars().collect();
    let (ast, group_count) = parse_mini_regex_caps(pattern);
    let ci = flags.contains('i');
    let ml = flags.contains('m');
    let mut caps = vec![None; group_count];
    let (start, end) = find_regex_match_caps(&ast, &chars, from, ci, ml, &mut caps)?;
    let cap_strs = caps
        .into_iter()
        .map(|opt| opt.map(|(cs, ce)| chars[cs..ce].iter().collect()))
        .collect();
    Some((start, end, cap_strs))
}

pub fn js_regex_exec(pattern: &str, flags: &str, input: &str) -> StateValue {
    let Some((start, end, caps)) = js_regex_find_caps(pattern, flags, input, 0) else {
        return StateValue::Null;
    };
    let full: String = input.chars().skip(start).take(end - start).collect();
    let mut out = Vec::with_capacity(1 + caps.len());
    out.push(StateValue::Text(full));
    for c in caps {
        out.push(c.map(StateValue::Text).unwrap_or(StateValue::Null));
    }
    StateValue::Array(out)
}

fn expand_regex_replacement(
    replacement: &str,
    chars: &[char],
    start: usize,
    end: usize,
    caps: &[Option<(usize, usize)>],
) -> String {
    if !replacement.contains('$') {
        return replacement.to_string();
    }
    let rb: Vec<char> = replacement.chars().collect();
    let mut out = String::with_capacity(replacement.len());
    let mut i = 0usize;
    while i < rb.len() {
        if rb[i] == '$' && i + 1 < rb.len() {
            match rb[i + 1] {
                '$' => {
                    out.push('$');
                    i += 2;
                    continue;
                }
                '&' => {
                    for &ch in &chars[start..end] {
                        out.push(ch);
                    }
                    i += 2;
                    continue;
                }
                '`' => {
                    for &ch in &chars[..start] {
                        out.push(ch);
                    }
                    i += 2;
                    continue;
                }
                '\'' => {
                    for &ch in &chars[end..] {
                        out.push(ch);
                    }
                    i += 2;
                    continue;
                }
                d if d.is_ascii_digit() => {
                    let mut n = d.to_digit(10).unwrap() as usize;
                    let mut consumed = 2usize;
                    if i + 2 < rb.len() && rb[i + 2].is_ascii_digit() {
                        let two = n * 10 + rb[i + 2].to_digit(10).unwrap() as usize;
                        if two >= 1 && two <= caps.len() {
                            n = two;
                            consumed = 3;
                        }
                    }
                    if n >= 1 && n <= caps.len() {
                        if let Some((cs, ce)) = caps[n - 1] {
                            for &ch in &chars[cs..ce] {
                                out.push(ch);
                            }
                        }
                        i += consumed;
                        continue;
                    }
                }
                _ => {}
            }
        }
        out.push(rb[i]);
        i += 1;
    }
    out
}

pub fn js_regex_replace(input: &str, pattern: &str, flags: &str, replacement: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let (ast, group_count) = parse_mini_regex_caps(pattern);
    let ci = flags.contains('i');
    let ml = flags.contains('m');
    let global = flags.contains('g');

    let mut out = String::new();
    let mut pos = 0usize;
    while pos <= chars.len() {
        let mut caps = vec![None; group_count];
        if let Some((start, end)) = find_regex_match_caps(&ast, &chars, pos, ci, ml, &mut caps) {
            for &ch in &chars[pos..start] {
                out.push(ch);
            }
            out.push_str(&expand_regex_replacement(
                replacement,
                &chars,
                start,
                end,
                &caps,
            ));
            if !global {
                for &ch in &chars[end..] {
                    out.push(ch);
                }
                return out;
            }
            if end == start {
                if end < chars.len() {
                    out.push(chars[end]);
                }
                pos = end + 1;
            } else {
                pos = end;
            }
        } else {
            for &ch in &chars[pos..] {
                out.push(ch);
            }
            break;
        }
    }
    out
}

pub fn js_regex_split(input: &str, pattern: &str, flags: &str) -> StateValue {
    let chars: Vec<char> = input.chars().collect();
    let (ast, group_count) = parse_mini_regex_caps(pattern);
    let ci = flags.contains('i');
    let ml = flags.contains('m');
    let mut out = Vec::new();
    let mut last_end = 0usize;
    let mut pos = 0usize;
    while pos <= chars.len() {
        let mut caps = vec![None; group_count];
        let Some((start, end)) = find_regex_match_caps(&ast, &chars, pos, ci, ml, &mut caps) else {
            break;
        };
        if end == start && start == last_end && start < chars.len() {
            pos += 1;
            continue;
        }
        out.push(StateValue::Text(chars[last_end..start].iter().collect()));
        for c in &caps {
            out.push(
                c.map(|(cs, ce)| StateValue::Text(chars[cs..ce].iter().collect()))
                    .unwrap_or(StateValue::Null),
            );
        }
        last_end = end;
        pos = if end == start { end + 1 } else { end };
    }
    if last_end <= chars.len() {
        out.push(StateValue::Text(chars[last_end..].iter().collect()));
    }
    StateValue::Array(out)
}

pub fn js_regex_match(input: &str, pattern: &str, flags: &str) -> StateValue {
    let chars: Vec<char> = input.chars().collect();
    let (ast, group_count) = parse_mini_regex_caps(pattern);
    let ci = flags.contains('i');
    let ml = flags.contains('m');
    let global = flags.contains('g');
    let mut matches = Vec::new();
    let mut pos = 0usize;
    while pos <= chars.len() {
        let mut caps = vec![None; group_count];
        let Some((start, end)) = find_regex_match_caps(&ast, &chars, pos, ci, ml, &mut caps) else {
            break;
        };
        let slice: String = chars[start..end].iter().collect();
        matches.push(StateValue::Text(slice));
        if !global {
            for c in caps {
                matches.push(
                    c.map(|(cs, ce)| StateValue::Text(chars[cs..ce].iter().collect()))
                        .unwrap_or(StateValue::Null),
                );
            }
            return StateValue::Array(matches);
        }
        pos = if end == start { end + 1 } else { end };
    }
    if matches.is_empty() {
        StateValue::Null
    } else {
        StateValue::Array(matches)
    }
}

#[derive(Clone)]
enum RxNode {
    Concat(Vec<RxNode>),
    Alt(Vec<RxNode>),
    Group {
        idx: usize, // 0 = non-capturing, 1+ = capture group index
        inner: Box<RxNode>,
    },
    Lookahead {
        positive: bool,
        inner: Box<RxNode>,
    },
    Repeat {
        inner: Box<RxNode>,
        min: usize,
        max: Option<usize>,
        greedy: bool,
    },
    Any,
    Char(char),
    EscapeClass(char),
    UnicodeClass(bool, String),
    CharClass {
        negated: bool,
        ranges: Vec<(char, char)>,
        escapes: Vec<char>,
        unicode_classes: Vec<(bool, String)>,
    },
    AnchorStart,
    AnchorEnd,
    WordBoundary(bool),
}

fn parse_mini_regex_caps(pattern: &str) -> (RxNode, usize) {
    let chars: Vec<char> = pattern.chars().collect();
    let mut idx = 0usize;
    let mut groups = 0usize;
    let ast = parse_rx_alt(&chars, &mut idx, &mut groups);
    (ast, groups)
}

fn parse_rx_alt(chars: &[char], idx: &mut usize, groups: &mut usize) -> RxNode {
    let mut branches = vec![parse_rx_concat(chars, idx, groups)];
    while *idx < chars.len() && chars[*idx] == '|' {
        *idx += 1;
        branches.push(parse_rx_concat(chars, idx, groups));
    }
    if branches.len() == 1 {
        branches.pop().unwrap()
    } else {
        RxNode::Alt(branches)
    }
}

fn parse_rx_concat(chars: &[char], idx: &mut usize, groups: &mut usize) -> RxNode {
    let mut nodes = Vec::new();
    while *idx < chars.len() {
        match chars[*idx] {
            ')' | '|' => break,
            '(' => {
                *idx += 1;
                let mut lookahead: Option<bool> = None;
                let group_idx = if *idx + 1 < chars.len() && chars[*idx] == '?' {
                    match chars[*idx + 1] {
                        ':' => {
                            *idx += 2;
                            0
                        }
                        '=' => {
                            *idx += 2;
                            lookahead = Some(true);
                            0
                        }
                        '!' => {
                            *idx += 2;
                            lookahead = Some(false);
                            0
                        }
                        _ => {
                            *groups += 1;
                            *groups
                        }
                    }
                } else {
                    *groups += 1;
                    *groups
                };
                let inner = parse_rx_alt(chars, idx, groups);
                if *idx < chars.len() && chars[*idx] == ')' {
                    *idx += 1;
                }
                let node = if let Some(pos_la) = lookahead {
                    RxNode::Lookahead {
                        positive: pos_la,
                        inner: Box::new(inner),
                    }
                } else if group_idx > 0 {
                    RxNode::Group {
                        idx: group_idx,
                        inner: Box::new(inner),
                    }
                } else {
                    inner
                };
                nodes.push(parse_rx_quantifier(chars, idx, node));
            }
            '[' => {
                let atom = parse_rx_char_class(chars, idx);
                nodes.push(parse_rx_quantifier(chars, idx, atom));
            }
            '^' => {
                *idx += 1;
                nodes.push(RxNode::AnchorStart);
            }
            '$' => {
                *idx += 1;
                nodes.push(RxNode::AnchorEnd);
            }
            '.' => {
                *idx += 1;
                nodes.push(parse_rx_quantifier(chars, idx, RxNode::Any));
            }
            '\\' => {
                let atom = parse_rx_backslash_atom(chars, idx);
                nodes.push(parse_rx_quantifier(chars, idx, atom));
            }
            c => {
                *idx += 1;
                nodes.push(parse_rx_quantifier(chars, idx, RxNode::Char(c)));
            }
        }
    }
    RxNode::Concat(nodes)
}

fn parse_rx_hex_char(chars: &[char], idx: &mut usize) -> Option<char> {
    if *idx >= chars.len() {
        return None;
    }
    match chars[*idx] {
        'n' => {
            *idx += 1;
            Some('\n')
        }
        'r' => {
            *idx += 1;
            Some('\r')
        }
        't' => {
            *idx += 1;
            Some('\t')
        }
        '0' => {
            *idx += 1;
            Some('\0')
        }
        'x' => {
            *idx += 1;
            if *idx + 2 <= chars.len() {
                let hex: String = chars[*idx..*idx + 2].iter().collect();
                if let Ok(code) = u32::from_str_radix(&hex, 16) {
                    *idx += 2;
                    return char::from_u32(code);
                }
            }
            Some('x')
        }
        'u' => {
            *idx += 1;
            if *idx < chars.len() && chars[*idx] == '{' {
                *idx += 1;
                let start = *idx;
                while *idx < chars.len() && chars[*idx] != '}' && chars[*idx].is_ascii_hexdigit() {
                    *idx += 1;
                }
                let hex: String = chars[start..*idx].iter().collect();
                if *idx < chars.len() && chars[*idx] == '}' {
                    *idx += 1;
                }
                if let Ok(code) = u32::from_str_radix(&hex, 16) {
                    if let Some(ch) = char::from_u32(code) {
                        return Some(ch);
                    }
                }
            } else if *idx + 4 <= chars.len() {
                let hex: String = chars[*idx..*idx + 4].iter().collect();
                if let Ok(code) = u32::from_str_radix(&hex, 16) {
                    *idx += 4;
                    if let Some(ch) = char::from_u32(code) {
                        return Some(ch);
                    }
                }
            }
            Some('u')
        }
        other => {
            *idx += 1;
            Some(other)
        }
    }
}

fn parse_rx_unicode_prop(chars: &[char], idx: &mut usize) -> Option<(bool, String)> {
    if *idx >= chars.len() {
        return None;
    }
    let positive = match chars[*idx] {
        'p' => true,
        'P' => false,
        _ => return None,
    };
    if *idx + 1 >= chars.len() || chars[*idx + 1] != '{' {
        return None;
    }
    let mut j = *idx + 2;
    let mut name = String::new();
    while j < chars.len() && chars[j] != '}' {
        name.push(chars[j]);
        j += 1;
    }
    if j < chars.len() && chars[j] == '}' {
        *idx = j + 1;
        return Some((positive, name));
    }
    None
}

fn parse_rx_backslash_atom(chars: &[char], idx: &mut usize) -> RxNode {
    *idx += 1; // skip '\'
    if *idx >= chars.len() {
        return RxNode::Char('\\');
    }
    if let Some((pos, name)) = parse_rx_unicode_prop(chars, idx) {
        return RxNode::UnicodeClass(pos, name);
    }
    let c = chars[*idx];
    match c {
        'd' | 'D' | 'w' | 'W' | 's' | 'S' => {
            *idx += 1;
            RxNode::EscapeClass(c)
        }
        'b' => {
            *idx += 1;
            RxNode::WordBoundary(true)
        }
        'B' => {
            *idx += 1;
            RxNode::WordBoundary(false)
        }
        _ => RxNode::Char(parse_rx_hex_char(chars, idx).unwrap_or('\\')),
    }
}

fn rx_char_matches_unicode(ch: char, positive: bool, name: &str) -> bool {
    let base = match name {
        "L" | "Letter" => ch.is_alphabetic(),
        "Ll" | "Lowercase_Letter" => ch.is_lowercase(),
        "Lu" | "Uppercase_Letter" => ch.is_uppercase(),
        "Lt" | "Titlecase_Letter" => ch.is_uppercase(),
        "N" | "Number" | "Nd" | "Decimal_Number" => ch.is_numeric(),
        "Z" | "Separator" | "Zs" | "Space_Separator" => ch.is_whitespace(),
        "P" | "Punctuation" => ch.is_ascii_punctuation(),
        "S" | "Symbol" => !ch.is_alphanumeric() && !ch.is_whitespace() && !ch.is_control(),
        _ => false,
    };
    base == positive
}

fn parse_rx_char_class(chars: &[char], idx: &mut usize) -> RxNode {
    *idx += 1; // [
    let negated = if *idx < chars.len() && chars[*idx] == '^' {
        *idx += 1;
        true
    } else {
        false
    };
    let mut ranges = Vec::new();
    let mut escapes = Vec::new();
    let mut unicode_classes = Vec::new();
    let mut first = true;
    while *idx < chars.len() && (first || chars[*idx] != ']') {
        first = false;
        if chars[*idx] == '\\' && *idx + 1 < chars.len() {
            *idx += 1;
            if let Some((pos, name)) = parse_rx_unicode_prop(chars, idx) {
                unicode_classes.push((pos, name));
                continue;
            }
            let ec = chars[*idx];
            if matches!(ec, 'd' | 'D' | 'w' | 'W' | 's' | 'S') {
                *idx += 1;
                escapes.push(ec);
                continue;
            }
            let c = parse_rx_hex_char(chars, idx).unwrap_or('\\');
            if *idx + 1 < chars.len() && chars[*idx] == '-' && chars[*idx + 1] != ']' {
                *idx += 1;
                let end = if chars[*idx] == '\\' && *idx + 1 < chars.len() {
                    *idx += 1;
                    parse_rx_hex_char(chars, idx).unwrap_or('\\')
                } else {
                    let ec2 = chars[*idx];
                    *idx += 1;
                    ec2
                };
                ranges.push((c.min(end), c.max(end)));
            } else {
                ranges.push((c, c));
            }
            continue;
        }
        let start = chars[*idx];
        *idx += 1;
        if *idx + 1 < chars.len() && chars[*idx] == '-' && chars[*idx + 1] != ']' {
            *idx += 1;
            let end = if chars[*idx] == '\\' && *idx + 1 < chars.len() {
                *idx += 1;
                parse_rx_hex_char(chars, idx).unwrap_or('\\')
            } else {
                let ec = chars[*idx];
                *idx += 1;
                ec
            };
            ranges.push((start.min(end), start.max(end)));
        } else {
            ranges.push((start, start));
        }
    }
    if *idx < chars.len() && chars[*idx] == ']' {
        *idx += 1;
    }
    RxNode::CharClass {
        negated,
        ranges,
        escapes,
        unicode_classes,
    }
}

fn parse_rx_quantifier(chars: &[char], idx: &mut usize, inner: RxNode) -> RxNode {
    if matches!(
        inner,
        RxNode::AnchorStart | RxNode::AnchorEnd | RxNode::WordBoundary(_)
    ) {
        return inner;
    }
    if *idx >= chars.len() {
        return inner;
    }
    let (min, max) = match chars[*idx] {
        '*' => {
            *idx += 1;
            (0, None)
        }
        '+' => {
            *idx += 1;
            (1, None)
        }
        '?' => {
            *idx += 1;
            (0, Some(1))
        }
        '{' => {
            let save = *idx;
            *idx += 1;
            let mut n1 = String::new();
            while *idx < chars.len() && chars[*idx].is_ascii_digit() {
                n1.push(chars[*idx]);
                *idx += 1;
            }
            if n1.is_empty() {
                *idx = save;
                return inner;
            }
            let min_val = n1.parse::<usize>().unwrap_or(0);
            if *idx < chars.len() && chars[*idx] == '}' {
                *idx += 1;
                (min_val, Some(min_val))
            } else if *idx < chars.len() && chars[*idx] == ',' {
                *idx += 1;
                let mut n2 = String::new();
                while *idx < chars.len() && chars[*idx].is_ascii_digit() {
                    n2.push(chars[*idx]);
                    *idx += 1;
                }
                if *idx < chars.len() && chars[*idx] == '}' {
                    *idx += 1;
                    let max_val = if n2.is_empty() {
                        None
                    } else {
                        Some(n2.parse::<usize>().unwrap_or(min_val))
                    };
                    (min_val, max_val)
                } else {
                    *idx = save;
                    return inner;
                }
            } else {
                *idx = save;
                return inner;
            }
        }
        _ => return inner,
    };
    let greedy = if *idx < chars.len() && chars[*idx] == '?' {
        *idx += 1;
        false
    } else {
        true
    };
    RxNode::Repeat {
        inner: Box::new(inner),
        min,
        max,
        greedy,
    }
}

fn rx_char_matches_escape(ch: char, esc: char) -> bool {
    match esc {
        'd' => ch.is_ascii_digit(),
        'D' => !ch.is_ascii_digit(),
        'w' => ch.is_ascii_alphanumeric() || ch == '_',
        'W' => !(ch.is_ascii_alphanumeric() || ch == '_'),
        's' => ch.is_whitespace(),
        'S' => !ch.is_whitespace(),
        _ => false,
    }
}

fn rx_char_eq(a: char, b: char, ci: bool) -> bool {
    if !ci {
        a == b
    } else {
        a.eq_ignore_ascii_case(&b)
    }
}

fn find_regex_match_caps(
    node: &RxNode,
    chars: &[char],
    from: usize,
    ci: bool,
    ml: bool,
    caps: &mut Vec<Option<(usize, usize)>>,
) -> Option<(usize, usize)> {
    for start in from..=chars.len() {
        let mut steps = 0usize;
        let saved = caps.clone();
        if let Some(end) = eval_rx_at(node, chars, start, ci, ml, &mut steps, caps) {
            return Some((start, end));
        }
        *caps = saved;
    }
    None
}

fn eval_rx_at(
    node: &RxNode,
    chars: &[char],
    pos: usize,
    ci: bool,
    ml: bool,
    steps: &mut usize,
    caps: &mut Vec<Option<(usize, usize)>>,
) -> Option<usize> {
    *steps += 1;
    if *steps > 50_000 {
        return None;
    }
    match node {
        RxNode::Concat(items) => eval_rx_seq(items, chars, pos, ci, ml, steps, caps),
        RxNode::Alt(branches) => {
            for b in branches {
                let saved = caps.clone();
                if let Some(end) = eval_rx_at(b, chars, pos, ci, ml, steps, caps) {
                    return Some(end);
                }
                *caps = saved;
            }
            None
        }
        RxNode::Group { idx, inner } => {
            let saved = caps.clone();
            if let Some(end) = eval_rx_at(inner, chars, pos, ci, ml, steps, caps) {
                if *idx > 0 && *idx <= caps.len() {
                    caps[*idx - 1] = Some((pos, end));
                }
                Some(end)
            } else {
                *caps = saved;
                None
            }
        }
        RxNode::Lookahead { positive, inner } => {
            let mut probe_caps = caps.clone();
            let matched = eval_rx_at(inner, chars, pos, ci, ml, steps, &mut probe_caps).is_some();
            if matched == *positive {
                if *positive {
                    *caps = probe_caps;
                }
                Some(pos)
            } else {
                None
            }
        }
        RxNode::AnchorStart => {
            let ok = pos == 0 || (ml && pos > 0 && chars[pos - 1] == '\n');
            ok.then_some(pos)
        }
        RxNode::AnchorEnd => {
            let ok = pos == chars.len() || (ml && pos < chars.len() && chars[pos] == '\n');
            ok.then_some(pos)
        }
        RxNode::WordBoundary(want_boundary) => {
            let left_w = pos > 0 && rx_char_matches_escape(chars[pos - 1], 'w');
            let right_w = pos < chars.len() && rx_char_matches_escape(chars[pos], 'w');
            ((left_w != right_w) == *want_boundary).then_some(pos)
        }
        RxNode::Any => (pos < chars.len() && chars[pos] != '\n').then_some(pos + 1),
        RxNode::Char(c) => (pos < chars.len() && rx_char_eq(chars[pos], *c, ci)).then_some(pos + 1),
        RxNode::EscapeClass(e) => {
            (pos < chars.len() && rx_char_matches_escape(chars[pos], *e)).then_some(pos + 1)
        }
        RxNode::UnicodeClass(positive, name) => (pos < chars.len()
            && rx_char_matches_unicode(chars[pos], *positive, name))
        .then_some(pos + 1),
        RxNode::CharClass {
            negated,
            ranges,
            escapes,
            unicode_classes,
        } => {
            if pos >= chars.len() {
                return None;
            }
            let ch = chars[pos];
            let mut matched = escapes.iter().any(|&e| rx_char_matches_escape(ch, e))
                || unicode_classes
                    .iter()
                    .any(|(p, name)| rx_char_matches_unicode(ch, *p, name));
            if !matched {
                matched = ranges.iter().any(|&(lo, hi)| {
                    if ci {
                        let cl = ch.to_ascii_lowercase();
                        cl >= lo.to_ascii_lowercase() && cl <= hi.to_ascii_lowercase()
                    } else {
                        ch >= lo && ch <= hi
                    }
                });
            }
            (matched != *negated).then_some(pos + 1)
        }
        RxNode::Repeat { .. } => {
            eval_rx_seq(std::slice::from_ref(node), chars, pos, ci, ml, steps, caps)
        }
    }
}

fn eval_rx_seq(
    items: &[RxNode],
    chars: &[char],
    pos: usize,
    ci: bool,
    ml: bool,
    steps: &mut usize,
    caps: &mut Vec<Option<(usize, usize)>>,
) -> Option<usize> {
    *steps += 1;
    if *steps > 50_000 {
        return None;
    }
    let Some((first, rest)) = items.split_first() else {
        return Some(pos);
    };
    if let RxNode::Repeat {
        inner,
        min,
        max,
        greedy,
    } = first
    {
        type RxCaps = Vec<Option<(usize, usize)>>;
        let mut states: Vec<(usize, RxCaps)> = vec![(pos, caps.clone())];
        let limit = max.unwrap_or(chars.len() - pos + 1);
        for _ in 0..limit {
            let (cur, cur_caps) = states.last().unwrap().clone();
            let mut next_caps = cur_caps;
            let Some(next) = eval_rx_at(inner, chars, cur, ci, ml, steps, &mut next_caps) else {
                break;
            };
            states.push((next, next_caps));
            if next == cur {
                break;
            }
        }
        if states.len() - 1 < *min {
            return None;
        }
        let valid_range = *min..states.len();
        if *greedy {
            for k in valid_range.rev() {
                let mut branch_caps = states[k].1.clone();
                if let Some(end) =
                    eval_rx_seq(rest, chars, states[k].0, ci, ml, steps, &mut branch_caps)
                {
                    *caps = branch_caps;
                    return Some(end);
                }
            }
        } else {
            for k in valid_range {
                let mut branch_caps = states[k].1.clone();
                if let Some(end) =
                    eval_rx_seq(rest, chars, states[k].0, ci, ml, steps, &mut branch_caps)
                {
                    *caps = branch_caps;
                    return Some(end);
                }
            }
        }
        None
    } else {
        let saved = caps.clone();
        let Some(next) = eval_rx_at(first, chars, pos, ci, ml, steps, caps) else {
            *caps = saved;
            return None;
        };
        if let Some(end) = eval_rx_seq(rest, chars, next, ci, ml, steps, caps) {
            Some(end)
        } else {
            *caps = saved;
            None
        }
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

    #[test]
    fn date_and_csprng_helpers_match_ecmascript_utc_calendar() {
        let d = js_date_new(&[StateValue::Text("2026-01-01T00:00:00Z".into())]);
        let (yr, _) = js_date_call(&d, "getUTCFullYear", &[]);
        assert_eq!(yr, StateValue::Int(2026));
        let (_, mutated) = js_date_call(&d, "setUTCDate", &[StateValue::Int(32)]);
        let d2 = mutated.expect("setUTCDate returns updated Date");
        let (iso, _) = js_date_call(&d2, "toISOString", &[]);
        assert_eq!(iso, StateValue::Text("2026-02-01T00:00:00.000Z".into()));

        let rnd = js_crypto_get_random_values(&StateValue::Int(16));
        assert_eq!(rnd.items().len(), 16);
    }

    #[test]
    fn regex_captures_lookahead_and_replacement_match_ecmascript() {
        assert_eq!(
            js_regex_replace("a+b.c?", "[.*+?^${}()|[\\]\\\\]", "g", "\\$&"),
            "a\\+b\\.c\\?"
        );
        assert_eq!(
            js_regex_replace("helloWorld", "([a-z])([A-Z])", "g", "$1-$2"),
            "hello-World"
        );
        assert_eq!(
            js_regex_exec("(\\d+)([a-z]+)", "i", "2d"),
            StateValue::Array(vec![
                StateValue::Text("2d".into()),
                StateValue::Text("2".into()),
                StateValue::Text("d".into()),
            ])
        );
        assert_eq!(
            js_regex_split("foo-bar_baz", "[-_]+", ""),
            StateValue::Array(vec![
                StateValue::Text("foo".into()),
                StateValue::Text("bar".into()),
                StateValue::Text("baz".into()),
            ])
        );
        assert_eq!(
            js_typeof(&StateValue::Text("__ping_fn__:4".into())),
            "function"
        );
    }
}
