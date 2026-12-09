//! Shared ephemeral loopback HTTP server used by external OS system-browser checkout
//! handoffs (`open` on macOS, `xdg-open` on Linux, `cmd /c start` on Windows) without
//! embedding any in-process WebView engine.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct CheckoutServer {
    pub port: u16,
    pub target_url: String,
    pub result_slot: Arc<Mutex<Option<String>>>,
    pub stop_flag: Arc<AtomicBool>,
}

pub fn spawn_loopback_checkout_server<F>(
    html_body: String,
    on_post_cb: F,
) -> std::io::Result<CheckoutServer>
where
    F: FnOnce() + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let _ = listener.set_nonblocking(true);

    let result_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let stop_flag = Arc::new(AtomicBool::new(false));

    let res_bg = Arc::clone(&result_slot);
    let stop_bg = Arc::clone(&stop_flag);
    std::thread::spawn(move || {
        let mut on_post = Some(on_post_cb);
        while !stop_bg.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                    let mut buf = vec![0u8; 64 * 1024];
                    let mut total = 0usize;
                    let mut header_end = None;
                    while total < buf.len() {
                        match stream.read(&mut buf[total..]) {
                            Ok(0) => break,
                            Ok(n) => {
                                total += n;
                                if header_end.is_none() {
                                    if let Some(pos) =
                                        buf[..total].windows(4).position(|w| w == b"\r\n\r\n")
                                    {
                                        header_end = Some(pos + 4);
                                        let head_str = String::from_utf8_lossy(&buf[..pos]);
                                        let content_len = head_str
                                            .lines()
                                            .find_map(|l| {
                                                let (k, v) = l.split_once(':')?;
                                                if k.trim().eq_ignore_ascii_case("content-length") {
                                                    v.trim().parse::<usize>().ok()
                                                } else {
                                                    None
                                                }
                                            })
                                            .unwrap_or(0);
                                        if total >= pos + 4 + content_len {
                                            break;
                                        }
                                    }
                                } else if let Some(he) = header_end {
                                    let head_str = String::from_utf8_lossy(&buf[..he - 4]);
                                    let content_len = head_str
                                        .lines()
                                        .find_map(|l| {
                                            let (k, v) = l.split_once(':')?;
                                            if k.trim().eq_ignore_ascii_case("content-length") {
                                                v.trim().parse::<usize>().ok()
                                            } else {
                                                None
                                            }
                                        })
                                        .unwrap_or(0);
                                    if total >= he + content_len {
                                        break;
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                    }

                    let req_head = header_end
                        .map(|he| String::from_utf8_lossy(&buf[..he]).into_owned())
                        .unwrap_or_else(|| String::from_utf8_lossy(&buf[..total]).into_owned());
                    let first_line = req_head.lines().next().unwrap_or("");

                    if first_line.starts_with("POST /__pn_cb") {
                        let body_bytes = header_end.map(|he| &buf[he..total]).unwrap_or(&[]);
                        let body_str = String::from_utf8_lossy(body_bytes).into_owned();
                        if let Ok(mut guard) = res_bg.lock() {
                            if guard.is_none() {
                                *guard = Some(body_str);
                            }
                        }
                        let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                        stop_bg.store(true, Ordering::Relaxed);
                        if let Some(cb) = on_post.take() {
                            cb();
                        }
                        break;
                    } else if first_line.starts_with("OPTIONS ") {
                        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: POST, GET, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n\r\n";
                        let _ = stream.write_all(resp.as_bytes());
                    } else {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            html_body.len(),
                            html_body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    let _ = stream.flush();
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(_) => break,
            }
        }
    });

    Ok(CheckoutServer {
        port,
        target_url: format!("http://127.0.0.1:{port}/"),
        result_slot,
        stop_flag,
    })
}

/// Launches checkout inside the user's external system browser over `127.0.0.1` loopback HTTP
/// without embedding any in-process WebView or JavaScript engine.
pub fn launch_external_browser_checkout_async<F>(html_body: String, on_done: F)
where
    F: FnOnce(String) + Send + 'static,
{
    std::thread::spawn(move || {
        let Ok(server) = spawn_loopback_checkout_server(html_body, || {}) else {
            on_done(
                r#"{"kind":"failed","data":{"error":{"description":"Could not start local checkout bridge"}}}"#
                    .to_string(),
            );
            return;
        };

        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open")
            .arg(&server.target_url)
            .spawn();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open")
            .arg(&server.target_url)
            .spawn();
        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", &server.target_url])
            .spawn();

        let deadline = std::time::Instant::now() + Duration::from_secs(600);
        while std::time::Instant::now() < deadline {
            if server.result_slot.lock().ok().is_some_and(|g| g.is_some()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        server.stop_flag.store(true, Ordering::Relaxed);
        let payload = server
            .result_slot
            .lock()
            .ok()
            .and_then(|mut g| g.take())
            .unwrap_or_else(|| r#"{"kind":"dismiss"}"#.to_string());
        on_done(payload);
    });
}
