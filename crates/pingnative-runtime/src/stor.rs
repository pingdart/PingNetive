//! Universal persistent native key-value storage (`stor`) backed by platform storage directories.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::StateValue;

const STORAGE_FILENAME: &str = "pingnative_storage.dat";

#[derive(Debug, Clone, Default)]
pub struct Stor {
    entries: BTreeMap<String, StateValue>,
    storage_dir: Option<PathBuf>,
}

impl Stor {
    pub fn with_default_dir() -> Self {
        let mut stor = Self::default();
        if let Some(env_dir) = std::env::var_os("PINGNATIVE_STORAGE_DIR") {
            stor.set_dir(PathBuf::from(env_dir));
            return stor;
        }
        if !cfg!(test) {
            if let Some(dir) = default_app_storage_dir("default") {
                stor.set_dir(dir);
            }
        }
        stor
    }

    pub fn set_dir(&mut self, dir: PathBuf) {
        self.storage_dir = Some(dir);
        self.load_from_disk();
    }

    pub fn storage_file(&self) -> Option<PathBuf> {
        self.storage_dir.as_ref().map(|d| d.join(STORAGE_FILENAME))
    }

    pub fn get_value(&self, key: &str, default: StateValue) -> StateValue {
        match self.entries.get(key) {
            Some(found) => coerce_to_default_kind(found, &default),
            None => default,
        }
    }

    pub fn get(&self, key: &str, default: &str) -> String {
        self.entries
            .get(key)
            .map(StateValue::display)
            .unwrap_or_else(|| default.to_string())
    }

    pub fn get_i64(&self, key: &str, default: i64) -> i64 {
        self.entries
            .get(key)
            .map(StateValue::as_i64)
            .unwrap_or(default)
    }

    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        self.entries
            .get(key)
            .map(StateValue::as_bool)
            .unwrap_or(default)
    }

    pub fn set(&mut self, key: &str, value: StateValue) -> bool {
        if self.entries.get(key) == Some(&value) {
            return false;
        }
        self.entries.insert(key.to_string(), value);
        self.flush_to_disk();
        true
    }

    pub fn remove(&mut self, key: &str) -> bool {
        if self.entries.remove(key).is_some() {
            self.flush_to_disk();
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        self.entries.clear();
        self.flush_to_disk();
        true
    }

    pub fn has(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    pub fn keys(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }

    fn load_from_disk(&mut self) {
        let Some(file) = self.storage_file() else {
            return;
        };
        let Ok(raw) = fs::read_to_string(&file) else {
            return;
        };
        let mut loaded = BTreeMap::new();
        for line in raw.lines() {
            if let Some((k, v)) = parse_storage_line(line) {
                loaded.insert(k, v);
            }
        }
        self.entries = loaded;
    }

    fn flush_to_disk(&self) {
        let Some(dir) = self.storage_dir.as_ref() else {
            return;
        };
        let Some(file) = self.storage_file() else {
            return;
        };
        if fs::create_dir_all(dir).is_err() {
            return;
        }
        let mut out = String::new();
        for (k, v) in &self.entries {
            out.push_str(&format_storage_line(k, v));
        }
        let tmp = dir.join(format!("{STORAGE_FILENAME}.tmp"));
        if fs::write(&tmp, &out).is_ok() {
            if fs::rename(&tmp, &file).is_err() {
                let _ = fs::write(&file, &out);
                let _ = fs::remove_file(&tmp);
            }
        } else {
            let _ = fs::write(&file, &out);
        }
    }
}

pub fn default_app_storage_dir(app_slug: &str) -> Option<PathBuf> {
    let clean: String = app_slug
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let folder = if clean.is_empty() {
        "default".to_string()
    } else {
        clean
    };

    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return Some(Path::new(&local).join("PingNative").join(folder));
        }
        if let Some(app_data) = std::env::var_os("APPDATA") {
            return Some(Path::new(&app_data).join("PingNative").join(folder));
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return Some(
                Path::new(&home)
                    .join("Library")
                    .join("Application Support")
                    .join("PingNative")
                    .join(folder),
            );
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return Some(Path::new(&xdg).join("pingnative").join(folder));
        }
        if let Some(home) = std::env::var_os("HOME") {
            return Some(
                Path::new(&home)
                    .join(".local")
                    .join("share")
                    .join("pingnative")
                    .join(folder),
            );
        }
    }

    Some(std::env::temp_dir().join("pingnative_storage").join(folder))
}

fn coerce_to_default_kind(found: &StateValue, default: &StateValue) -> StateValue {
    match default {
        StateValue::Int(_) => StateValue::Int(found.as_i64()),
        StateValue::Bool(_) => StateValue::Bool(found.as_bool()),
        StateValue::Float(_) => StateValue::Float(found.as_f64()),
        StateValue::Text(_) => StateValue::Text(found.display()),
        StateValue::Array(_) => match found {
            StateValue::Array(_) => found.clone(),
            StateValue::Text(s) => crate::json::parse_json(s)
                .ok()
                .filter(|v| matches!(v, StateValue::Array(_)))
                .unwrap_or_else(|| default.clone()),
            _ => default.clone(),
        },
        StateValue::Object(_) => match found {
            StateValue::Object(_) => found.clone(),
            StateValue::Text(s) => crate::json::parse_json(s)
                .ok()
                .filter(|v| matches!(v, StateValue::Object(_)))
                .unwrap_or_else(|| default.clone()),
            _ => default.clone(),
        },
        StateValue::Null => found.clone(),
    }
}

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn format_storage_line(key: &str, value: &StateValue) -> String {
    let (tag, raw) = match value {
        StateValue::Text(s) => ('s', s.clone()),
        StateValue::Int(i) => ('i', i.to_string()),
        StateValue::Float(f) => ('f', f.to_string()),
        StateValue::Bool(b) => ('b', b.to_string()),
        StateValue::Null | StateValue::Array(_) | StateValue::Object(_) => {
            ('j', crate::json::stringify_json(value))
        }
    };
    format!("{}\t{tag}\t{}\n", escape_field(key), escape_field(&raw))
}

fn parse_storage_line(line: &str) -> Option<(String, StateValue)> {
    let mut parts = line.splitn(3, '\t');
    let key = unescape_field(parts.next()?);
    let tag = parts.next()?;
    let raw = unescape_field(parts.next()?);
    let val = match tag {
        "s" => StateValue::Text(raw),
        "i" => StateValue::Int(raw.parse().ok()?),
        "f" => StateValue::Float(raw.parse().ok()?),
        "b" => StateValue::Bool(raw == "true" || raw == "1"),
        "j" => crate::json::parse_json(&raw).ok()?,
        _ => StateValue::Text(raw),
    };
    Some((key, val))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_and_reloads_values_on_disk() {
        let dir = std::env::temp_dir().join(format!("pingnative_stor_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let mut s1 = Stor::default();
        s1.set_dir(dir.clone());
        assert_eq!(s1.get("font", "magettas"), "magettas");
        assert!(s1.set("font", StateValue::Text("serif".to_string())));
        assert!(s1.set("count", StateValue::Int(42)));
        assert!(s1.set("dark", StateValue::Bool(true)));

        let mut s2 = Stor::default();
        s2.set_dir(dir.clone());
        assert_eq!(s2.get("font", "magettas"), "serif");
        assert_eq!(s2.get_i64("count", 0), 42);
        assert!(s2.get_bool("dark", false));
        assert!(s2.has("font"));

        assert!(s2.remove("font"));
        assert!(!s2.has("font"));

        let structured =
            StateValue::parse_json(r#"{"user":"Ada","tags":["admin","crm"]}"#).unwrap();
        assert!(s2.set("profile", structured.clone()));
        let mut s3 = Stor::default();
        s3.set_dir(dir.clone());
        assert_eq!(s3.get_value("profile", StateValue::Null), structured);
        let _ = fs::remove_dir_all(&dir);
    }
}
