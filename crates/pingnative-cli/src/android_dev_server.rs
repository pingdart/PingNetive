use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use pingnative_renderer::c_abi::CSystemBarStyle;
use pingnative_renderer::{DrawCommand, PingEngine};
use pingnative_router::scan_app_dir;
use pingnative_runtime::CompileTarget;

use crate::config::{load_app_config, AppConfig};
use crate::desktop_shell::DesktopShellApp;

pub const ANDROID_DEV_PORT: u16 = 18999;

struct LiveDevState {
    engine: PingEngine<DesktopShellApp>,
    cfg: AppConfig,
    rev: u64,
    app_dir: PathBuf,
    last_config_mtime: SystemTime,
    device_info_applied: bool,
}

impl LiveDevState {
    fn new(app_dir: PathBuf) -> Result<Self, String> {
        let cfg = load_app_config(&app_dir);
        let manifest = scan_app_dir(&app_dir.join("app")).map_err(|e| e.to_string())?;
        let shell = DesktopShellApp::from_app_dir_for_target(
            app_dir.clone(),
            &manifest,
            CompileTarget::Android,
        )?;
        let mut engine = PingEngine::new(shell, 411.0, 860.0);
        if let Some(dir) = pingnative_runtime::default_app_storage_dir(&cfg.package_name) {
            engine.set_storage_dir(dir);
        }
        let last_config_mtime = file_mtime(&app_dir.join("pingnative.config.ts"));
        Ok(Self {
            engine,
            cfg,
            rev: 1,
            app_dir,
            last_config_mtime,
            device_info_applied: false,
        })
    }

    fn poll_changes(&mut self) -> bool {
        let mut changed = self.engine.poll_reload();
        let cfg_path = self.app_dir.join("pingnative.config.ts");
        let cfg_mtime = file_mtime(&cfg_path);
        if cfg_mtime > self.last_config_mtime {
            self.last_config_mtime = cfg_mtime;
            self.cfg = load_app_config(&self.app_dir);
            crate::term_log::set_terminal_title(&format!("{} • Android", self.cfg.app_name));
            self.engine.relayout();
            crate::term_log::log_success("[PingNative] Hot reloaded `pingnative.config.ts`");
            changed = true;
        }
        if changed {
            self.rev += 1;
        }
        changed
    }

    fn encode_snapshot(&mut self) -> String {
        let mut out = String::with_capacity(4096);
        out.push_str(&format!("REV {}\n", self.rev));

        let bar = CSystemBarStyle::from(self.engine.active_system_bar());
        let top_en = match bar.top_enabled {
            0 => false,
            1 => true,
            _ => self.cfg.safe_area_top,
        };
        let bot_en = match bar.bottom_enabled {
            0 => false,
            1 => true,
            _ => self.cfg.safe_area_bottom,
        };
        let top_argb = if bar.has_top_bg != 0 {
            bar.top_bg_argb
        } else {
            parse_hex_argb(&self.cfg.safe_area_bg_color, 0xFFFFFFFF)
        };
        let bot_argb = if bar.has_bottom_bg != 0 {
            bar.bottom_bg_argb
        } else {
            parse_hex_argb(&self.cfg.safe_area_bottom_bg_color, top_argb)
        };
        let icon_code = if bar.icon_style != 0 {
            bar.icon_style
        } else {
            match self.cfg.safe_area_icon_style.to_ascii_lowercase().as_str() {
                "dark" => 1,
                "light" => 2,
                _ => 3,
            }
        };
        out.push_str(&format!(
            "BAR {} {} 1 {:08x} 1 {:08x} {}\n",
            i32::from(top_en),
            i32::from(bot_en),
            top_argb,
            bot_argb,
            icon_code
        ));
        out.push_str(&format!(
            "FOCUS {}\n",
            u8::from(self.engine.has_focused_input())
        ));

        for cmd in self.engine.commands() {
            match cmd {
                DrawCommand::FillRect {
                    rect,
                    color,
                    border_radius,
                } => {
                    out.push_str(&format!(
                        "F {} {} {} {} {} {:08x}\n",
                        rect.x,
                        rect.y,
                        rect.width,
                        rect.height,
                        border_radius,
                        rgba_to_argb(color.r, color.g, color.b, color.a)
                    ));
                }
                DrawCommand::StrokeRect {
                    rect,
                    color,
                    border_width,
                    border_radius,
                } => {
                    out.push_str(&format!(
                        "S {} {} {} {} {} {} {:08x}\n",
                        rect.x,
                        rect.y,
                        rect.width,
                        rect.height,
                        border_radius,
                        border_width,
                        rgba_to_argb(color.r, color.g, color.b, color.a)
                    ));
                }
                DrawCommand::DrawText {
                    x,
                    y,
                    box_rect,
                    center_x,
                    center_y,
                    text,
                    color,
                    font_size,
                    bold,
                    font_family,
                } => {
                    let escaped = text
                        .replace('\\', "\\\\")
                        .replace('\r', "\\r")
                        .replace('\n', "\\n");
                    let font_tag = font_family
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .map(|s| s.replace(' ', "_"))
                        .unwrap_or_else(|| "-".to_string());
                    out.push_str(&format!(
                        "TF {} {} {} {} {} {} {} {} {} {} {:08x} {} {}\n",
                        x,
                        y,
                        box_rect.x,
                        box_rect.y,
                        box_rect.width,
                        box_rect.height,
                        u8::from(*center_x),
                        u8::from(*center_y),
                        font_size,
                        u8::from(*bold),
                        rgba_to_argb(color.r, color.g, color.b, color.a),
                        font_tag,
                        escaped
                    ));
                }
                DrawCommand::PushClip { rect } => {
                    out.push_str(&format!(
                        "CLIP {} {} {} {}\n",
                        rect.x, rect.y, rect.width, rect.height
                    ));
                }
                DrawCommand::PopClip => {
                    out.push_str("POPCLIP\n");
                }
                DrawCommand::DrawImage {
                    rect,
                    src,
                    border_radius,
                } => {
                    let escaped = src
                        .replace('\\', "\\\\")
                        .replace('\r', "\\r")
                        .replace('\n', "\\n");
                    out.push_str(&format!(
                        "IMG {} {} {} {} {} {}\n",
                        rect.x, rect.y, rect.width, rect.height, border_radius, escaped
                    ));
                }
                DrawCommand::DrawSvg { rect, markup } => {
                    let escaped = markup
                        .replace('\\', "\\\\")
                        .replace('\r', "\\r")
                        .replace('\n', "\\n");
                    out.push_str(&format!(
                        "SVG {} {} {} {} {}\n",
                        rect.x, rect.y, rect.width, rect.height, escaped
                    ));
                }
            }
        }
        for nc in self.engine.drain_native_calls() {
            let escaped = nc
                .arg
                .replace('\\', "\\\\")
                .replace('\r', "\\r")
                .replace('\n', "\\n");
            out.push_str(&format!("NC {} {} {}\n", nc.module, nc.method, escaped));
        }
        out
    }
}

pub fn start_android_live_server(app_dir: PathBuf) -> Result<u16, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let state = Arc::new(Mutex::new(LiveDevState::new(app_dir)?));

    // Background watcher polling file mtimes every 200ms so terminal prints changes immediately.
    let watcher_state = Arc::clone(&state);
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(200));
        if let Ok(mut guard) = watcher_state.lock() {
            guard.poll_changes();
        }
    });

    // HTTP server thread handling `/state` and `/touch` from Android over `adb reverse`.
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            handle_client(stream, &state);
        }
    });

    Ok(port)
}

fn handle_client(mut stream: TcpStream, state: &Arc<Mutex<LiveDevState>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    loop {
        let mut hdr = String::new();
        match reader.read_line(&mut hdr) {
            Ok(0) | Err(_) => break,
            Ok(_) if hdr == "\r\n" || hdr == "\n" => break,
            Ok(_) => {}
        }
    }

    let target = request_line.split_whitespace().nth(1).unwrap_or("/state");
    let (path, query_str) = target.split_once('?').unwrap_or((target, ""));
    let params = parse_query(query_str);

    let body = match path {
        "/state" => {
            let Ok(mut guard) = state.lock() else {
                return;
            };
            guard.poll_changes();

            let mut resized = false;
            if let (Some(w), Some(h)) = (
                params.get("w").and_then(|s| s.parse::<f32>().ok()),
                params.get("h").and_then(|s| s.parse::<f32>().ok()),
            ) {
                if w > 1.0
                    && h > 1.0
                    && ((w - guard.engine.viewport_width).abs() > 0.5
                        || (h - guard.engine.viewport_height).abs() > 0.5)
                {
                    guard.engine.resize(w, h);
                    resized = true;
                }
            }

            if !guard.device_info_applied {
                if let Some(model) = params.get("model") {
                    if !model.is_empty() {
                        guard.engine.set_device_info(
                            params.get("osVer").cloned().unwrap_or_default(),
                            model.clone(),
                            params.get("mfr").cloned().unwrap_or_default(),
                            params.get("sdk").cloned().unwrap_or_default(),
                            params.get("emu").map(|v| v == "1").unwrap_or(false),
                            params.get("tab").map(|v| v == "1").unwrap_or(false),
                        );
                        guard.device_info_applied = true;
                        resized = true;
                    }
                }
            }

            let client_rev = params
                .get("rev")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            if !resized && client_rev == guard.rev {
                format!("SAME {}\n", guard.rev)
            } else {
                guard.encode_snapshot()
            }
        }
        "/touch" => {
            let x = params
                .get("x")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(-1.0);
            let y = params
                .get("y")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(-1.0);
            let Ok(mut guard) = state.lock() else {
                return;
            };
            if x >= 0.0 && y >= 0.0 && guard.engine.touch_down(x, y) {
                guard.rev += 1;
                guard.encode_snapshot()
            } else {
                "UNCHANGED\n".to_string()
            }
        }
        "/text" => {
            let value = params.get("value").cloned().unwrap_or_default();
            let Ok(mut guard) = state.lock() else {
                return;
            };
            if !value.is_empty() && guard.engine.text_input(&value) {
                guard.rev += 1;
                guard.encode_snapshot()
            } else {
                "UNCHANGED\n".to_string()
            }
        }
        "/key" => {
            let code = params.get("code").cloned().unwrap_or_default();
            let Ok(mut guard) = state.lock() else {
                return;
            };
            if !code.is_empty() && guard.engine.key_down(&code) {
                guard.rev += 1;
                guard.encode_snapshot()
            } else {
                "UNCHANGED\n".to_string()
            }
        }
        "/scroll" => {
            let dy = params
                .get("dy")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(0.0);
            let Ok(mut guard) = state.lock() else {
                return;
            };
            if guard.engine.scroll_by(dy) {
                guard.rev += 1;
                guard.encode_snapshot()
            } else {
                "UNCHANGED\n".to_string()
            }
        }
        "/asset" => {
            let rel = params
                .get("path")
                .map(|p| pingnative_runtime::normalize_public_asset_rel(p))
                .unwrap_or_default();
            let public_root = {
                let Ok(guard) = state.lock() else {
                    return;
                };
                guard.app_dir.join("public")
            };
            let candidate = public_root.join(&rel);
            let bytes = if !rel.is_empty() {
                if let (Ok(canon_root), Ok(canon_file)) =
                    (public_root.canonicalize(), candidate.canonicalize())
                {
                    if canon_file.starts_with(&canon_root) && canon_file.is_file() {
                        fs::read(&canon_file).ok()
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(data) = bytes {
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                let _ = stream.write_all(hdr.as_bytes());
                let _ = stream.write_all(&data);
                let _ = stream.flush();
            } else {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                let _ = stream.flush();
            }
            return;
        }
        _ => "PINGNATIVE_DEV\n".to_string(),
    };

    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn file_mtime(path: &Path) -> SystemTime {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn rgba_to_argb(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn parse_hex_argb(hex: &str, fallback: u32) -> u32 {
    let trimmed = hex.trim().trim_start_matches('#');
    match trimmed.len() {
        6 => u32::from_str_radix(trimmed, 16)
            .map(|rgb| 0xFF00_0000 | rgb)
            .unwrap_or(fallback),
        8 => u32::from_str_radix(trimmed, 16).unwrap_or(fallback),
        _ => fallback,
    }
}

fn parse_query(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.insert(percent_decode(k), percent_decode(v));
    }
    map
}

fn percent_decode(s: &str) -> String {
    let mut bytes = Vec::with_capacity(s.len());
    let raw = s.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        match raw[i] {
            b'+' => {
                bytes.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < raw.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(raw[i + 1]), hex_val(raw[i + 2])) {
                    bytes.push((hi << 4) | lo);
                    i += 3;
                } else {
                    bytes.push(raw[i]);
                    i += 1;
                }
            }
            b => {
                bytes.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_live_server_encodes_snapshot_with_android_os_rules() {
        let temp_dir = std::env::temp_dir().join(format!(
            "pingnative_android_dev_snap_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(temp_dir.join("app")).unwrap();
        fs::create_dir_all(temp_dir.join("components")).unwrap();
        fs::write(
            temp_dir.join("components/Navbar.tsx"),
            r#"
import { os } from "@pingnative/core";
export function Navbar() {
  const { isAndroid } = os;
  return <header className="bg-white"><span>{isAndroid ? "AndroidBrand" : "OtherBrand"}</span></header>;
}
"#,
        )
        .unwrap();
        fs::write(
            temp_dir.join("app/page.tsx"),
            r#"
import { useState } from "react";
export default function Home() {
  const [count, setCount] = useState(0);
  return <div><h1>Counter: {count}</h1></div>;
}
"#,
        )
        .unwrap();

        let mut live = LiveDevState::new(temp_dir.clone()).expect("init android live dev state");
        let snap = live.encode_snapshot();
        assert!(snap.starts_with("REV 1\nBAR "));
        assert!(snap.contains("AndroidBrand"));
        assert!(!snap.contains("OtherBrand"));
        assert!(snap.contains("Counter: 0"));
        let _ = fs::remove_dir_all(&temp_dir);

        let app_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let mut ex_live = LiveDevState::new(app_dir).expect("init example live dev state");
        let ex_snap = ex_live.encode_snapshot();
        assert!(ex_snap.starts_with("REV 1\nBAR "));
        assert!(ex_snap.contains("Counter: 0"));
    }
}
