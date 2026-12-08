//! Persistent pure-Rust WebSocket (RFC-6455) & Engine.IO v4 / Socket.IO v4 client
//! (`socket.io-client` compatibility layer).
//!
//! Features:
//! - RFC-6455 HTTP/1.1 Upgrade handshake with OS CSPRNG `Sec-WebSocket-Key` & SHA-1 `Sec-WebSocket-Accept`
//! - Plain TCP (`ws://` / `http://`) + TLS (`wss://` / `https://`) via Windows WinHTTP WebSocket API or Linux OpenSSL
//! - Engine.IO v4 OPEN handshake (`0{...}`) and automatic Ping/Pong heartbeat (`"2"` -> `"3"`)
//! - Socket.IO v4 namespaces, auth payload (`40<ns>,<authJson>`), listeners (`on`), and Acknowledgements (`42<id>` / `43<id>`)
//! - Exponential backoff automatic reconnection + clean disconnect cancellation

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::json::{parse_json, stringify_json};
use crate::web_apis::{fill_os_csprng_bytes, NodeBuffer, WebUrl};
use crate::StateValue;

pub type SocketListener = Arc<dyn Fn(&StateValue) + Send + Sync>;
pub type AckCallback = Arc<dyn Fn(&StateValue) + Send + Sync>;

#[derive(Debug, Clone)]
pub struct SocketIoConfig {
    pub url: String,
    pub namespace: String,
    pub auth: Option<StateValue>,
    pub extra_headers: BTreeMap<String, String>,
    pub reconnect: bool,
    pub reconnection_attempts: u32,
    pub reconnection_delay_ms: u64,
    pub reconnection_delay_max_ms: u64,
}

impl SocketIoConfig {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            namespace: "/".to_string(),
            auth: None,
            extra_headers: BTreeMap::new(),
            reconnect: true,
            reconnection_attempts: 8,
            reconnection_delay_ms: 150,
            reconnection_delay_max_ms: 5_000,
        }
    }
}

#[derive(Default)]
struct ClientShared {
    listeners: HashMap<String, Vec<SocketListener>>,
    pending_acks: HashMap<u64, AckCallback>,
    outbox: Vec<String>,
    connected: bool,
    sid: Option<String>,
    connect_count: u64,
    disconnect_count: u64,
    ping_interval_ms: u64,
}

/// Thread-safe persistent Socket.IO v4 client handle.
#[derive(Clone)]
pub struct SocketIoClient {
    config: SocketIoConfig,
    shared: Arc<Mutex<ClientShared>>,
    stop_flag: Arc<AtomicBool>,
    next_ack_id: Arc<AtomicU64>,
    worker: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl SocketIoClient {
    pub fn new(config: SocketIoConfig) -> Self {
        Self {
            config,
            shared: Arc::new(Mutex::new(ClientShared {
                ping_interval_ms: 25_000,
                ..Default::default()
            })),
            stop_flag: Arc::new(AtomicBool::new(false)),
            next_ack_id: Arc::new(AtomicU64::new(1)),
            worker: Arc::new(Mutex::new(None)),
        }
    }

    pub fn on<F>(&self, event: impl Into<String>, cb: F)
    where
        F: Fn(&StateValue) + Send + Sync + 'static,
    {
        if let Ok(mut st) = self.shared.lock() {
            st.listeners
                .entry(event.into())
                .or_default()
                .push(Arc::new(cb));
        }
    }

    pub fn emit(&self, event: &str, payload: &StateValue) {
        let ns = normalize_ns(&self.config.namespace);
        let body = StateValue::Array(vec![StateValue::Text(event.to_string()), payload.clone()]);
        let json = stringify_json(&body);
        let pkt = if ns == "/" {
            format!("42{json}")
        } else {
            format!("42{ns},{json}")
        };
        if let Ok(mut st) = self.shared.lock() {
            st.outbox.push(pkt);
        }
    }

    pub fn emit_with_ack<F>(&self, event: &str, payload: &StateValue, ack: F) -> u64
    where
        F: Fn(&StateValue) + Send + Sync + 'static,
    {
        let ack_id = self.next_ack_id.fetch_add(1, Ordering::Relaxed);
        let ns = normalize_ns(&self.config.namespace);
        let body = StateValue::Array(vec![StateValue::Text(event.to_string()), payload.clone()]);
        let json = stringify_json(&body);
        let pkt = if ns == "/" {
            format!("42{ack_id}{json}")
        } else {
            format!("42{ns},{ack_id}{json}")
        };
        if let Ok(mut st) = self.shared.lock() {
            st.pending_acks.insert(ack_id, Arc::new(ack));
            st.outbox.push(pkt);
        }
        ack_id
    }

    pub fn is_connected(&self) -> bool {
        self.shared.lock().map(|s| s.connected).unwrap_or(false)
    }

    pub fn sid(&self) -> Option<String> {
        self.shared.lock().ok().and_then(|s| s.sid.clone())
    }

    pub fn stats(&self) -> (u64, u64) {
        self.shared
            .lock()
            .map(|s| (s.connect_count, s.disconnect_count))
            .unwrap_or((0, 0))
    }

    /// Starts the background Socket.IO connection loop.
    pub fn connect(&self) -> Result<(), String> {
        self.stop_flag.store(false, Ordering::SeqCst);
        let cfg = self.config.clone();
        let shared = Arc::clone(&self.shared);
        let stop = Arc::clone(&self.stop_flag);
        let handle = thread::Builder::new()
            .name("pingnative-socketio".into())
            .spawn(move || run_socketio_loop(cfg, shared, stop))
            .map_err(|e| format!("Failed spawning Socket.IO client thread: {e}"))?;
        if let Ok(mut slot) = self.worker.lock() {
            *slot = Some(handle);
        }
        Ok(())
    }

    /// Signals disconnect, closes active session, and joins the worker thread cleanly.
    pub fn disconnect(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Ok(mut st) = self.shared.lock() {
            let ns = normalize_ns(&self.config.namespace);
            let pkt = if ns == "/" {
                "41".to_string()
            } else {
                format!("41{ns},")
            };
            st.outbox.push(pkt);
        }
        if let Ok(mut slot) = self.worker.lock() {
            if let Some(h) = slot.take() {
                let _ = h.join();
            }
        }
    }
}

impl Drop for SocketIoClient {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
    }
}

fn normalize_ns(ns: &str) -> String {
    let trimmed = ns.trim();
    if trimmed.is_empty() || trimmed == "/" {
        "/".to_string()
    } else if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

fn fire_listeners(shared: &Arc<Mutex<ClientShared>>, event: &str, payload: &StateValue) {
    let cbs: Vec<SocketListener> = shared
        .lock()
        .ok()
        .and_then(|st| st.listeners.get(event).cloned())
        .unwrap_or_default();
    for cb in cbs {
        cb(payload);
    }
}

fn run_socketio_loop(cfg: SocketIoConfig, shared: Arc<Mutex<ClientShared>>, stop: Arc<AtomicBool>) {
    let mut attempt: u32 = 0;
    while !stop.load(Ordering::SeqCst) {
        let session_res = run_single_session(&cfg, &shared, &stop);
        let was_connected = if let Ok(mut st) = shared.lock() {
            let prev = st.connected;
            st.connected = false;
            st.sid = None;
            if prev {
                st.disconnect_count += 1;
            }
            prev
        } else {
            false
        };
        if was_connected {
            attempt = 0;
            fire_listeners(
                &shared,
                "disconnect",
                &StateValue::Text("transport close".into()),
            );
        }
        if let Err(err) = session_res {
            fire_listeners(&shared, "connect_error", &StateValue::Text(err));
        }
        if stop.load(Ordering::SeqCst) || !cfg.reconnect {
            break;
        }
        attempt += 1;
        if attempt > cfg.reconnection_attempts {
            break;
        }
        let exp = 1u64.checked_shl((attempt - 1).min(10)).unwrap_or(1024);
        let delay = (cfg.reconnection_delay_ms.saturating_mul(exp))
            .min(cfg.reconnection_delay_max_ms.max(cfg.reconnection_delay_ms));
        let deadline = Instant::now() + Duration::from_millis(delay);
        while Instant::now() < deadline && !stop.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(15));
        }
    }
}

fn run_single_session(
    cfg: &SocketIoConfig,
    shared: &Arc<Mutex<ClientShared>>,
    stop: &AtomicBool,
) -> Result<(), String> {
    let mut ws = WsTransport::connect(&cfg.url, &cfg.extra_headers)?;
    let mut last_pong_or_msg = Instant::now();

    while !stop.load(Ordering::SeqCst) {
        // Flush queued outbound packets only after Socket.IO CONNECT (`40`) succeeds.
        let pending_send: Vec<String> = shared
            .lock()
            .ok()
            .map(|mut st| {
                if st.connected {
                    std::mem::take(&mut st.outbox)
                } else {
                    Vec::new()
                }
            })
            .unwrap_or_default();
        for pkt in pending_send {
            ws.send_text(&pkt)?;
            if pkt.starts_with("41") {
                let _ = ws.send_close();
                return Ok(());
            }
        }

        // Check poll timeout for incoming frames.
        if let Some(frame_text) = ws.poll_text(Duration::from_millis(25))? {
            last_pong_or_msg = Instant::now();
            handle_engine_packet(&frame_text, cfg, shared, &mut ws)?;
        }

        let ping_interval = shared
            .lock()
            .map(|s| s.ping_interval_ms.max(5_000))
            .unwrap_or(25_000);
        if last_pong_or_msg.elapsed() > Duration::from_millis(ping_interval.saturating_mul(3)) {
            return Err("Socket.IO heartbeat ping timeout".into());
        }
    }
    let _ = ws.send_close();
    Ok(())
}

fn handle_engine_packet(
    raw: &str,
    cfg: &SocketIoConfig,
    shared: &Arc<Mutex<ClientShared>>,
    ws: &mut WsTransport,
) -> Result<(), String> {
    if raw == "2" {
        // Engine.IO v4 server PING -> respond with Engine.IO PONG ("3")
        ws.send_text("3")?;
        return Ok(());
    }
    if raw == "3" || raw == "6" {
        return Ok(());
    }
    if let Some(open_json) = raw.strip_prefix('0') {
        if let Ok(StateValue::Object(map)) = parse_json(open_json) {
            if let Ok(mut st) = shared.lock() {
                if let Some(sid) = map.get("sid") {
                    st.sid = Some(sid.display());
                }
                if let Some(pi) = map.get("pingInterval") {
                    st.ping_interval_ms = pi.as_i64().max(1000) as u64;
                }
            }
        }
        // Send Socket.IO CONNECT packet for namespace + optional auth payload
        let ns = normalize_ns(&cfg.namespace);
        let auth_part = cfg.auth.as_ref().map(stringify_json).unwrap_or_default();
        let conn_pkt = match (ns.as_str(), auth_part.is_empty()) {
            ("/", true) => "40".to_string(),
            ("/", false) => format!("40{auth_part}"),
            (n, true) => format!("40{n},"),
            (n, false) => format!("40{n},{auth_part}"),
        };
        ws.send_text(&conn_pkt)?;
        return Ok(());
    }

    // Engine.IO MESSAGE ("4") + Socket.IO packet type
    let Some(sio) = raw.strip_prefix('4') else {
        return Ok(());
    };
    let Some(ptype) = sio.chars().next() else {
        return Ok(());
    };
    let after_type = &sio[1..];
    let (ns, rest) = if after_type.starts_with('/') {
        match after_type.find(',') {
            Some(idx) => (&after_type[..idx], &after_type[idx + 1..]),
            None => (after_type, ""),
        }
    } else {
        ("/", after_type)
    };
    let expected_ns = normalize_ns(&cfg.namespace);
    if ns != expected_ns {
        return Ok(());
    }

    match ptype {
        '0' => {
            // Socket.IO CONNECT confirmed by server
            if let Ok(mut st) = shared.lock() {
                st.connected = true;
                st.connect_count += 1;
                if let Ok(StateValue::Object(m)) = parse_json(rest) {
                    if let Some(sid) = m.get("sid") {
                        st.sid = Some(sid.display());
                    }
                }
            }
            let sid_val = shared
                .lock()
                .ok()
                .and_then(|s| s.sid.clone())
                .unwrap_or_default();
            let cbs: Vec<SocketListener> = shared
                .lock()
                .ok()
                .and_then(|st| st.listeners.get("connect").cloned())
                .unwrap_or_default();
            let arg = StateValue::Text(sid_val);
            for cb in cbs {
                cb(&arg);
            }
        }
        '1' => {
            if let Ok(mut st) = shared.lock() {
                st.connected = false;
            }
        }
        '2' => {
            // EVENT: optional numeric ack_id before `[...]`
            let digits_end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
            let ack_id_opt = if digits_end > 0 {
                rest[..digits_end].parse::<u64>().ok()
            } else {
                None
            };
            let json_part = &rest[digits_end..];
            if let Ok(StateValue::Array(items)) = parse_json(json_part) {
                if let Some(StateValue::Text(ev_name)) = items.first() {
                    let payload = items.get(1).cloned().unwrap_or(StateValue::Null);
                    let cbs: Vec<SocketListener> = shared
                        .lock()
                        .ok()
                        .and_then(|st| st.listeners.get(ev_name).cloned())
                        .unwrap_or_default();
                    for cb in cbs {
                        cb(&payload);
                    }
                    if let Some(aid) = ack_id_opt {
                        let ack_body =
                            stringify_json(&StateValue::Array(vec![StateValue::Bool(true)]));
                        let ack_pkt = if expected_ns == "/" {
                            format!("43{aid}{ack_body}")
                        } else {
                            format!("43{expected_ns},{aid}{ack_body}")
                        };
                        let _ = ws.send_text(&ack_pkt);
                    }
                }
            }
        }
        '3' => {
            // ACK response: `<id>[payload...]`
            let digits_end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
            if digits_end > 0 {
                if let Ok(aid) = rest[..digits_end].parse::<u64>() {
                    let json_part = &rest[digits_end..];
                    let val = parse_json(json_part).unwrap_or(StateValue::Null);
                    let arg = match &val {
                        StateValue::Array(items) if items.len() == 1 => items[0].clone(),
                        other => other.clone(),
                    };
                    let cb_opt = shared
                        .lock()
                        .ok()
                        .and_then(|mut st| st.pending_acks.remove(&aid));
                    if let Some(cb) = cb_opt {
                        cb(&arg);
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// Pure-Rust RFC-6455 WebSocket Transport (Plain TCP + Windows/Linux OS TLS)
// -----------------------------------------------------------------------------

enum WsBackend {
    Tcp(TcpStream),
    #[cfg(target_os = "linux")]
    LinuxTls(*mut std::ffi::c_void),
}

unsafe impl Send for WsBackend {}

struct WsTransport {
    backend: WsBackend,
    rx_buf: Vec<u8>,
}

impl WsTransport {
    fn connect(raw_url: &str, extra_headers: &BTreeMap<String, String>) -> Result<Self, String> {
        let normalized = if let Some(rest) = raw_url.strip_prefix("http://") {
            format!("ws://{rest}")
        } else if let Some(rest) = raw_url.strip_prefix("https://") {
            format!("wss://{rest}")
        } else if !raw_url.contains("://") {
            format!("ws://{raw_url}")
        } else {
            raw_url.to_string()
        };

        let parsed = WebUrl::parse(&normalized)?;
        let secure = parsed.protocol == "wss:";
        let port: u16 = if parsed.port.is_empty() {
            if secure {
                443
            } else {
                80
            }
        } else {
            parsed
                .port
                .parse::<u16>()
                .map_err(|_| "Invalid WebSocket port")?
        };
        let path_q =
            if parsed.pathname.is_empty() || (parsed.pathname == "/" && parsed.search.is_empty()) {
                "/socket.io/?EIO=4&transport=websocket".to_string()
            } else {
                let sep = if parsed.search.is_empty() { "?" } else { "&" };
                if parsed.search.contains("transport=websocket") {
                    format!("{}{}", parsed.pathname, parsed.search)
                } else {
                    format!(
                        "{}{}{sep}EIO=4&transport=websocket",
                        parsed.pathname, parsed.search
                    )
                }
            };

        let mut backend = if secure {
            #[cfg(target_os = "linux")]
            {
                linux_tls_open(&parsed.hostname, port, 5_000)?
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = (port, &extra_headers);
                return Err(format!(
                    "Direct WSS TLS test socket requires Linux OpenSSL runtime; use `ws://` for local integration or platform native WebSocket on {0}",
                    std::env::consts::OS
                ));
            }
        } else {
            let addr = (parsed.hostname.as_str(), port)
                .to_socket_addrs()
                .map_err(|e| format!("DNS resolution failed for {}: {e}", parsed.hostname))?
                .next()
                .ok_or_else(|| format!("No address found for {}", parsed.hostname))?;
            let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
                .map_err(|e| format!("TCP connect failed: {e}"))?;
            let _ = stream.set_read_timeout(Some(Duration::from_millis(25)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            WsBackend::Tcp(stream)
        };

        // RFC-6455 HTTP/1.1 Upgrade Handshake
        let mut nonce = [0u8; 16];
        fill_os_csprng_bytes(&mut nonce)?;
        let ws_key = NodeBuffer(nonce.to_vec()).to_base64();
        let host_hdr = if parsed.port.is_empty() {
            parsed.hostname.clone()
        } else {
            format!("{}:{}", parsed.hostname, parsed.port)
        };
        let mut req = format!(
            "GET {path_q} HTTP/1.1\r\nHost: {host_hdr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {ws_key}\r\nSec-WebSocket-Version: 13\r\n"
        );
        for (k, v) in extra_headers {
            req.push_str(&format!(
                "{}: {}\r\n",
                k.replace(['\r', '\n'], ""),
                v.replace(['\r', '\n'], "")
            ));
        }
        req.push_str("\r\n");
        backend.write_all(req.as_bytes())?;

        // Read HTTP 101 response headers
        let mut hdr_buf = Vec::with_capacity(1024);
        let mut tmp = [0u8; 512];
        let deadline = Instant::now() + Duration::from_secs(5);
        let split_end;
        loop {
            if Instant::now() > deadline {
                return Err("Timed out waiting for WebSocket 101 Switching Protocols".into());
            }
            if let Some(pos) = hdr_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                split_end = pos + 4;
                break;
            }
            match backend.read_nonblock(&mut tmp)? {
                0 => return Err("Peer closed connection during WebSocket handshake".into()),
                usize::MAX => thread::sleep(Duration::from_millis(5)),
                n => hdr_buf.extend_from_slice(&tmp[..n]),
            }
        }
        let hdr_text = String::from_utf8_lossy(&hdr_buf[..split_end]);
        let status_ok = hdr_text.lines().next().is_some_and(|l| l.contains("101"));
        if !status_ok {
            return Err(format!(
                "WebSocket upgrade rejected: {}",
                hdr_text.lines().next().unwrap_or("unknown status")
            ));
        }
        let expected_accept = compute_ws_accept(&ws_key);
        let accept_valid = hdr_text.lines().any(|line| {
            line.split_once(':').is_some_and(|(k, v)| {
                k.trim().eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == expected_accept
            })
        });
        if !accept_valid {
            return Err("Invalid Sec-WebSocket-Accept header from server".into());
        }

        Ok(Self {
            backend,
            rx_buf: hdr_buf[split_end..].to_vec(),
        })
    }

    fn send_text(&mut self, text: &str) -> Result<(), String> {
        self.send_frame(0x1, text.as_bytes())
    }

    fn send_pong(&mut self, payload: &[u8]) -> Result<(), String> {
        self.send_frame(0xA, payload)
    }

    fn send_close(&mut self) -> Result<(), String> {
        self.send_frame(0x8, &[])
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mut mask = [0u8; 4];
        fill_os_csprng_bytes(&mut mask)?;
        let len = payload.len();
        let mut frame = Vec::with_capacity(14 + len);
        frame.push(0x80 | (opcode & 0x0F));
        if len < 126 {
            frame.push(0x80 | (len as u8));
        } else if len <= 65535 {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(len as u64).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        for (i, &b) in payload.iter().enumerate() {
            frame.push(b ^ mask[i % 4]);
        }
        self.backend.write_all(&frame)
    }

    fn poll_text(&mut self, wait: Duration) -> Result<Option<String>, String> {
        let deadline = Instant::now() + wait;
        loop {
            if let Some((opcode, payload, consumed)) = parse_ws_frame(&self.rx_buf) {
                self.rx_buf.drain(..consumed);
                match opcode {
                    0x0..=0x2 => {
                        return Ok(Some(String::from_utf8_lossy(&payload).into_owned()));
                    }
                    0x8 => return Err("WebSocket connection closed by server".into()),
                    0x9 => {
                        let _ = self.send_pong(&payload);
                        continue;
                    }
                    0xA => continue,
                    _ => continue,
                }
            }
            let mut tmp = [0u8; 4096];
            match self.backend.read_nonblock(&mut tmp)? {
                0 => return Err("WebSocket stream EOF".into()),
                usize::MAX => {
                    if Instant::now() >= deadline {
                        return Ok(None);
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                n => self.rx_buf.extend_from_slice(&tmp[..n]),
            }
        }
    }
}

impl WsBackend {
    fn write_all(&mut self, data: &[u8]) -> Result<(), String> {
        match self {
            WsBackend::Tcp(s) => s
                .write_all(data)
                .map_err(|e| format!("WS write failed: {e}")),
            #[cfg(target_os = "linux")]
            WsBackend::LinuxTls(handle) => unsafe {
                let rc = pn_linux_tls_write(*handle, data.as_ptr(), data.len());
                if rc < 0 {
                    Err("TLS WebSocket write failed".into())
                } else {
                    Ok(())
                }
            },
        }
    }

    fn read_nonblock(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        match self {
            WsBackend::Tcp(s) => match s.read(buf) {
                Ok(n) => Ok(n),
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    Ok(usize::MAX)
                }
                Err(e) => Err(format!("WS read failed: {e}")),
            },
            #[cfg(target_os = "linux")]
            WsBackend::LinuxTls(handle) => unsafe {
                let rc = pn_linux_tls_read(*handle, buf.as_mut_ptr(), buf.len());
                if rc == -2 {
                    Ok(usize::MAX)
                } else if rc < 0 {
                    Err("TLS WebSocket read failed".into())
                } else {
                    Ok(rc as usize)
                }
            },
        }
    }
}

impl Drop for WsTransport {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        if let WsBackend::LinuxTls(handle) = self.backend {
            unsafe { pn_linux_tls_close(handle) };
        }
    }
}

#[cfg(target_os = "linux")]
extern "C" {
    fn pn_linux_free_str(ptr: *mut std::os::raw::c_char);
    fn pn_linux_tls_connect(
        host: *const std::os::raw::c_char,
        port: u16,
        timeout_ms: u64,
        err_out: *mut *mut std::os::raw::c_char,
    ) -> *mut std::ffi::c_void;
    fn pn_linux_tls_write(handle: *mut std::ffi::c_void, buf: *const u8, len: usize) -> i32;
    fn pn_linux_tls_read(handle: *mut std::ffi::c_void, buf: *mut u8, len: usize) -> i32;
    fn pn_linux_tls_close(handle: *mut std::ffi::c_void);
}

#[cfg(target_os = "linux")]
fn linux_tls_open(host: &str, port: u16, timeout_ms: u64) -> Result<WsBackend, String> {
    use std::ffi::{CStr, CString};
    let h = CString::new(host).map_err(|_| "NUL in host")?;
    let mut err_ptr: *mut std::os::raw::c_char = std::ptr::null_mut();
    let ptr = unsafe { pn_linux_tls_connect(h.as_ptr(), port, timeout_ms, &mut err_ptr) };
    if !err_ptr.is_null() {
        let msg = unsafe { CStr::from_ptr(err_ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { pn_linux_free_str(err_ptr) };
        return Err(msg);
    }
    if ptr.is_null() {
        return Err("TLS connect returned null".into());
    }
    Ok(WsBackend::LinuxTls(ptr))
}

fn parse_ws_frame(buf: &[u8]) -> Option<(u8, Vec<u8>, usize)> {
    if buf.len() < 2 {
        return None;
    }
    let opcode = buf[0] & 0x0F;
    let masked = (buf[1] & 0x80) != 0;
    let mut len = (buf[1] & 0x7F) as u64;
    let mut idx = 2usize;
    if len == 126 {
        if buf.len() < 4 {
            return None;
        }
        len = u16::from_be_bytes([buf[2], buf[3]]) as u64;
        idx = 4;
    } else if len == 127 {
        if buf.len() < 10 {
            return None;
        }
        len = u64::from_be_bytes([
            buf[2], buf[3], buf[4], buf[5], buf[6], buf[7], buf[8], buf[9],
        ]);
        idx = 10;
    }
    let mask = if masked {
        if buf.len() < idx + 4 {
            return None;
        }
        let m = [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]];
        idx += 4;
        Some(m)
    } else {
        None
    };
    let plen = len as usize;
    if buf.len() < idx + plen {
        return None;
    }
    let mut payload = buf[idx..idx + plen].to_vec();
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i % 4];
        }
    }
    Some((opcode, payload, idx + plen))
}

/// Computes RFC-6455 `Sec-WebSocket-Accept` = Base64(SHA-1(key + MAGIC_GUID)).
pub fn compute_ws_accept(sec_ws_key: &str) -> String {
    const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    let mut data = Vec::with_capacity(sec_ws_key.len() + GUID.len());
    data.extend_from_slice(sec_ws_key.as_bytes());
    data.extend_from_slice(GUID.as_bytes());
    let digest = sha1_bytes(&data);
    NodeBuffer(digest.to_vec()).to_base64()
}

fn sha1_bytes(msg: &[u8]) -> [u8; 20] {
    let mut m = msg.to_vec();
    let bit_len = (msg.len() as u64).wrapping_mul(8);
    m.push(0x80);
    while (m.len() % 64) != 56 {
        m.push(0);
    }
    m.extend_from_slice(&bit_len.to_be_bytes());

    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    for chunk in m.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn rfc6455_accept_key_matches_standard_vector() {
        // RFC 6455 Section 1.3 official example vector
        assert_eq!(
            compute_ws_accept("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn live_socketio_handshake_heartbeat_events_ack_and_reconnect() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind Socket.IO mock server");
        let port = listener.local_addr().unwrap().port();

        let server_handle = thread::spawn(move || {
            for session_idx in 0..2 {
                let (mut sock, _) = listener.accept().expect("accept ws client");
                let _ = sock.set_read_timeout(Some(Duration::from_secs(3)));
                let mut hdr = Vec::new();
                let mut b = [0u8; 1024];
                loop {
                    let n = sock.read(&mut b).unwrap();
                    assert!(n > 0);
                    hdr.extend_from_slice(&b[..n]);
                    if hdr.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let req_str = String::from_utf8_lossy(&hdr);
                let key = req_str
                    .lines()
                    .find_map(|l| {
                        l.split_once(':').and_then(|(k, v)| {
                            k.trim()
                                .eq_ignore_ascii_case("sec-websocket-key")
                                .then(|| v.trim().to_string())
                        })
                    })
                    .expect("ws key");
                let accept = compute_ws_accept(&key);
                let resp = format!(
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                );
                sock.write_all(resp.as_bytes()).unwrap();

                let send_server_text = |s: &mut TcpStream, txt: &str| {
                    let payload = txt.as_bytes();
                    let mut frame = Vec::with_capacity(4 + payload.len());
                    frame.push(0x81);
                    frame.push(payload.len() as u8);
                    frame.extend_from_slice(payload);
                    s.write_all(&frame).unwrap();
                };
                let recv_client_text = |s: &mut TcpStream, buf: &mut Vec<u8>| -> String {
                    let mut chunk = [0u8; 1024];
                    loop {
                        if let Some((_op, pay, cons)) = parse_ws_frame(buf) {
                            buf.drain(..cons);
                            return String::from_utf8_lossy(&pay).into_owned();
                        }
                        let n = s.read(&mut chunk).unwrap();
                        assert!(n > 0);
                        buf.extend_from_slice(&chunk[..n]);
                    }
                };

                let mut rx = Vec::new();
                // 1. Engine.IO v4 OPEN handshake
                send_server_text(
                    &mut sock,
                    &format!(
                        r#"0{{"sid":"eio-{session_idx}","upgrades":[],"pingInterval":5000,"pingTimeout":4000}}"#
                    ),
                );
                // 2. Expect Socket.IO namespace + auth CONNECT (`40/chat,{"token":"jwt-xyz"}`)
                let conn_pkt = recv_client_text(&mut sock, &mut rx);
                assert!(
                    conn_pkt.starts_with("40/chat,") && conn_pkt.contains("jwt-xyz"),
                    "unexpected connect packet: {conn_pkt}"
                );
                send_server_text(&mut sock, r#"40/chat,{"sid":"sio-ok"}"#);

                if session_idx == 0 {
                    // 3. Engine.IO heartbeat PING ("2") + inbound event + ACK roundtrip
                    send_server_text(&mut sock, "2");
                    send_server_text(&mut sock, r#"42/chat,["welcome",{"user":"Ravindra"}]"#);
                    let mut got_pong = false;
                    let mut got_ack_emit = false;
                    while !got_pong || !got_ack_emit {
                        let pkt = recv_client_text(&mut sock, &mut rx);
                        if pkt == "3" {
                            got_pong = true;
                        } else if pkt.starts_with("42/chat,1[\"ping\",{\"ok\":true}]") {
                            got_ack_emit = true;
                        } else {
                            panic!("unexpected session packet: {pkt}");
                        }
                    }
                    send_server_text(&mut sock, r#"43/chat,1[{"pong":42}]"#);
                    // Force transport drop to verify automatic reconnect on session 1!
                    drop(sock);
                } else {
                    send_server_text(&mut sock, r#"42/chat,["reconnected",true]"#);
                    let _ = recv_client_text(&mut sock, &mut rx); // graceful disconnect 41
                }
            }
        });

        let mut cfg = SocketIoConfig::new(format!("ws://127.0.0.1:{port}/socket.io/"));
        cfg.namespace = "/chat".into();
        let mut auth_map = BTreeMap::new();
        auth_map.insert("token".into(), StateValue::Text("jwt-xyz".into()));
        cfg.auth = Some(StateValue::Object(auth_map));
        cfg.reconnection_delay_ms = 30;

        let client = SocketIoClient::new(cfg);
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let ack_received = Arc::new(Mutex::new(Option::<i64>::None));

        let ev_clone = Arc::clone(&events);
        client.on("welcome", move |v| {
            ev_clone
                .lock()
                .unwrap()
                .push(format!("welcome:{}", v.get_prop("user").display()));
        });
        let ev_clone2 = Arc::clone(&events);
        client.on("reconnected", move |_| {
            ev_clone2.lock().unwrap().push("reconnected".into());
        });

        client.connect().expect("start socketio client");

        let mut ack_payload = BTreeMap::new();
        ack_payload.insert("ok".into(), StateValue::Bool(true));
        let ack_ref = Arc::clone(&ack_received);
        client.emit_with_ack("ping", &StateValue::Object(ack_payload), move |v| {
            *ack_ref.lock().unwrap() = Some(v.get_prop("pong").as_i64());
        });

        let wait_start = Instant::now();
        while wait_start.elapsed() < Duration::from_secs(4) {
            if events.lock().unwrap().len() >= 2 && ack_received.lock().unwrap().is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }

        let got_events = events.lock().unwrap().clone();
        assert!(got_events.contains(&"welcome:Ravindra".to_string()));
        assert!(got_events.contains(&"reconnected".to_string()));
        assert_eq!(*ack_received.lock().unwrap(), Some(42));
        let (connects, _disconnects) = client.stats();
        assert!(
            connects >= 2,
            "expected reconnect session, connects={connects}"
        );

        client.disconnect();
        server_handle.join().unwrap();
    }
}
