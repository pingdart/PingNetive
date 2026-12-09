//! PingRuntime: Zero-JS-engine reactive state and RenderNode tree runtime.

pub mod browser;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
pub mod checkout_server;
pub mod dom;
pub mod json;
pub mod native;
pub mod os;
pub mod security;
pub mod socketio;
pub mod stor;
pub mod web_apis;

use std::collections::BTreeMap;

use pingnative_css::{parse_tag_with_classes, Color, Style};

pub use native::{
    get_method_capabilities, get_module_capabilities, http_fetch_arg, http_fetch_bytes,
    is_compile_time_unavailable, is_method_implemented, is_module_available, is_module_implemented,
    json_extract_field, parse_http_request_arg, HttpRequestSpec, NativeCallRequest,
    NativeCapabilities, NativeErrorCode, NativeRuntime, NativeSupportLevel, PendingAsyncCall,
    PermissionState,
};
pub use os::{eval_compile_time_bool, eval_compile_time_string, CompileTarget, OsInfo};
pub use security::{derive_vault_service_id, redact_sensitive_for_log, sha256, sha256_hex};
pub use stor::{default_app_storage_dir, Stor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconStyle {
    Inherit = 0,
    Dark = 1,
    Light = 2,
    Auto = 3,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SystemBarStyle {
    pub top_enabled: Option<bool>,
    pub bottom_enabled: Option<bool>,
    pub top_bg: Option<Color>,
    pub bottom_bg: Option<Color>,
    pub icon_style: Option<IconStyle>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StateValue {
    Null,
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(String),
    Array(Vec<StateValue>),
    Object(BTreeMap<String, StateValue>),
}

impl StateValue {
    pub fn parse_json(input: &str) -> Result<Self, String> {
        json::parse_json(input)
    }

    pub fn to_json(&self) -> String {
        json::stringify_json(self)
    }

    pub fn as_i64(&self) -> i64 {
        match self {
            StateValue::Null => 0,
            StateValue::Int(v) => *v,
            StateValue::Float(v) => *v as i64,
            StateValue::Bool(v) => i64::from(*v),
            StateValue::Text(s) => s.trim().parse().unwrap_or(0),
            StateValue::Array(items) => items.len() as i64,
            StateValue::Object(map) => map.len() as i64,
        }
    }

    pub fn as_f64(&self) -> f64 {
        match self {
            StateValue::Null => 0.0,
            StateValue::Int(v) => *v as f64,
            StateValue::Float(v) => *v,
            StateValue::Bool(v) => {
                if *v {
                    1.0
                } else {
                    0.0
                }
            }
            StateValue::Text(s) => s.trim().parse().unwrap_or(0.0),
            StateValue::Array(items) => items.len() as f64,
            StateValue::Object(map) => map.len() as f64,
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            StateValue::Null => false,
            StateValue::Bool(v) => *v,
            StateValue::Int(v) => *v != 0,
            StateValue::Float(v) => *v != 0.0 && !v.is_nan(),
            StateValue::Text(s) => !s.is_empty(),
            StateValue::Array(_) | StateValue::Object(_) => true,
        }
    }

    pub fn display(&self) -> String {
        match self {
            StateValue::Null => String::new(),
            StateValue::Int(v) => v.to_string(),
            StateValue::Float(v) => v.to_string(),
            StateValue::Bool(v) => v.to_string(),
            StateValue::Text(s) => s.clone(),
            StateValue::Array(_) | StateValue::Object(_) => json::stringify_json(self),
        }
    }

    pub fn len(&self) -> usize {
        match self {
            StateValue::Text(s) => s.chars().count(),
            StateValue::Array(items) => items.len(),
            StateValue::Object(map) => map.len(),
            _ => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get_prop(&self, key: &str) -> StateValue {
        if key == "length" {
            if let StateValue::Object(map) = self {
                if let Some(len) = map.get("length") {
                    return len.clone();
                }
            }
            return StateValue::Int(self.len() as i64);
        }
        match self {
            StateValue::Object(map) => {
                if let Some(v) = map.get(key) {
                    return v.clone();
                }
                if let (Ok(idx), Some(StateValue::Array(bytes))) =
                    (key.parse::<usize>(), map.get("__bytes"))
                {
                    return bytes.get(idx).cloned().unwrap_or(StateValue::Null);
                }
                StateValue::Null
            }
            StateValue::Array(items) => key
                .parse::<usize>()
                .ok()
                .and_then(|idx| items.get(idx).cloned())
                .unwrap_or(StateValue::Null),
            StateValue::Text(raw) => {
                // Backward-compatible transparent lookup when a JSON string sits in a text slot.
                if let Ok(parsed @ StateValue::Object(_)) = json::parse_json(raw) {
                    parsed.get_prop(key)
                } else {
                    StateValue::Null
                }
            }
            _ => StateValue::Null,
        }
    }

    pub fn get_index(&self, idx: usize) -> StateValue {
        match self {
            StateValue::Array(items) => items.get(idx).cloned().unwrap_or(StateValue::Null),
            StateValue::Object(map) => {
                if let Some(StateValue::Array(bytes)) = map.get("__bytes") {
                    bytes.get(idx).cloned().unwrap_or(StateValue::Null)
                } else {
                    map.get(&idx.to_string())
                        .cloned()
                        .unwrap_or(StateValue::Null)
                }
            }
            StateValue::Text(s) => s
                .chars()
                .nth(idx)
                .map(|c| StateValue::Text(c.to_string()))
                .unwrap_or(StateValue::Null),
            _ => StateValue::Null,
        }
    }

    pub fn with_prop(mut self, key: impl Into<String>, value: StateValue) -> StateValue {
        match &mut self {
            StateValue::Object(map) => {
                map.insert(key.into(), value);
                self
            }
            _ => {
                let mut map = BTreeMap::new();
                map.insert(key.into(), value);
                StateValue::Object(map)
            }
        }
    }

    pub fn merge_object(&self, other: &StateValue) -> StateValue {
        let mut merged = match self {
            StateValue::Object(map) => map.clone(),
            _ => BTreeMap::new(),
        };
        if let StateValue::Object(other_map) = other {
            for (k, v) in other_map {
                merged.insert(k.clone(), v.clone());
            }
        }
        StateValue::Object(merged)
    }

    pub fn push_item(&self, item: StateValue) -> StateValue {
        let mut items = match self {
            StateValue::Array(existing) => existing.clone(),
            StateValue::Null => Vec::new(),
            other => vec![other.clone()],
        };
        items.push(item);
        StateValue::Array(items)
    }

    pub fn items(&self) -> &[StateValue] {
        match self {
            StateValue::Array(items) => items.as_slice(),
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EffectSlotState {
    pub mounted: bool,
    pub last_deps: Option<Vec<StateValue>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActiveMotion {
    pub slot: usize,
    pub duration_ms: u32,
    pub elapsed_ms: u32,
}

#[derive(Debug, Clone)]
pub struct StateStore {
    slots: Vec<StateValue>,
    refs: Vec<StateValue>,
    effects: Vec<EffectSlotState>,
    motions: Vec<ActiveMotion>,
    dirty: bool,
    batch_depth: usize,
    pending_dirty: bool,
    batched_commits: u64,
    pub event_text: String,
    pub nav_history: Vec<String>,
    pub nav_params: BTreeMap<String, String>,
    pub search_params: BTreeMap<String, String>,
    pub pending_nav: Option<NavCommand>,
    pub os: OsInfo,
    pub stor: Stor,
    pub native: NativeRuntime,
    pub browser: std::sync::Arc<std::sync::Mutex<browser::BrowserHost>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavCommand {
    Push(String),
    Replace(String),
    Back,
}

impl Default for StateStore {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            refs: Vec::new(),
            effects: Vec::new(),
            motions: Vec::new(),
            dirty: false,
            batch_depth: 0,
            pending_dirty: false,
            batched_commits: 0,
            event_text: String::new(),
            nav_history: vec!["/".to_string()],
            nav_params: BTreeMap::new(),
            search_params: BTreeMap::new(),
            pending_nav: None,
            os: OsInfo::default(),
            stor: Stor::with_default_dir(),
            native: NativeRuntime::default(),
            browser: std::sync::Arc::new(std::sync::Mutex::new(browser::BrowserHost::new())),
        }
    }
}

impl StateStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot_for_render(&self) -> Self {
        Self {
            slots: self.slots.clone(),
            refs: self.refs.clone(),
            effects: Vec::new(),
            motions: Vec::new(),
            dirty: false,
            batch_depth: 0,
            pending_dirty: false,
            batched_commits: 0,
            event_text: self.event_text.clone(),
            nav_history: self.nav_history.clone(),
            nav_params: self.nav_params.clone(),
            search_params: self.search_params.clone(),
            pending_nav: None,
            os: self.os.clone(),
            stor: Stor::with_default_dir(),
            native: NativeRuntime::default(),
            browser: std::sync::Arc::clone(&self.browser),
        }
    }

    pub fn set_storage_dir(&mut self, dir: std::path::PathBuf) {
        self.native.files_root = Some(dir.join("files"));
        self.native.secure_root = Some(dir.join("secure"));
        self.stor.set_dir(dir);
        self.dirty = true;
    }

    pub fn stor_get(&self, key: &str, default: StateValue) -> StateValue {
        self.stor.get_value(key, default)
    }

    pub fn stor_has(&self, key: &str) -> bool {
        self.stor.has(key)
    }

    pub fn stor_set(&mut self, key: &str, value: StateValue) {
        if self.stor.set(key, value) {
            self.dirty = true;
        }
    }

    pub fn stor_remove(&mut self, key: &str) {
        if self.stor.remove(key) {
            self.dirty = true;
        }
    }

    pub fn stor_clear(&mut self) {
        if self.stor.clear() {
            self.dirty = true;
        }
    }

    pub fn native_call(&mut self, module: &str, method: &str, arg: &str) -> StateValue {
        if module == "motion" && method == "start" {
            let mut parts = arg.split(',');
            if let (Some(Ok(slot)), Some(Ok(dur))) = (
                parts.next().map(|s| s.trim().parse::<usize>()),
                parts.next().map(|s| s.trim().parse::<u32>()),
            ) {
                let dur = dur.max(16);
                if let Some(m) = self.motions.iter_mut().find(|m| m.slot == slot) {
                    m.duration_ms = dur;
                    m.elapsed_ms = 0;
                } else {
                    self.motions.push(ActiveMotion {
                        slot,
                        duration_ms: dur,
                        elapsed_ms: 0,
                    });
                }
                return StateValue::Bool(true);
            }
        }
        let val = self.native.call_module(&self.os, module, method, arg);
        self.dirty = true;
        val
    }

    /// Advances all active `framer-motion` UI transitions by `dt_ms` milliseconds, updating progress slots (0..=100).
    pub fn advance_animations(&mut self, dt_ms: u32) -> bool {
        if self.motions.is_empty() {
            return false;
        }
        let mut changed = false;
        let mut next_motions = Vec::with_capacity(self.motions.len());
        let current = std::mem::take(&mut self.motions);
        for mut m in current {
            m.elapsed_ms = m.elapsed_ms.saturating_add(dt_ms);
            let pct =
                ((u64::from(m.elapsed_ms) * 100) / u64::from(m.duration_ms.max(1))).min(100) as i64;
            if self.get_i64(m.slot) != pct {
                self.set(m.slot, StateValue::Int(pct));
                changed = true;
            }
            if pct < 100 {
                next_motions.push(m);
            }
        }
        self.motions = next_motions;
        changed
    }

    pub fn collect_live_fn_ids(&self) -> std::collections::HashSet<usize> {
        let mut out = std::collections::HashSet::new();
        for v in &self.slots {
            browser::collect_fn_ids_from_value(v, &mut out);
        }
        for v in &self.refs {
            browser::collect_fn_ids_from_value(v, &mut out);
        }
        if let Ok(b) = self.browser.lock() {
            b.collect_live_fn_ids(&mut out);
        }
        out
    }

    pub fn native_available(&self, module: &str) -> bool {
        self.native.module_capabilities(&self.os, module).available
    }

    pub fn native_query(&self, module: &str, method: &str, arg: &str) -> StateValue {
        self.native.query_module(&self.os, module, method, arg)
    }

    pub fn native_call_async(
        &mut self,
        module: &str,
        method: &str,
        arg: &str,
        target_slot: usize,
    ) -> u64 {
        self.native_call_async_with_catch(module, method, arg, target_slot, None)
    }

    pub fn native_call_async_with_catch(
        &mut self,
        module: &str,
        method: &str,
        arg: &str,
        target_slot: usize,
        reject_event: Option<u32>,
    ) -> u64 {
        self.native_call_async_chained(module, method, arg, target_slot, None, reject_event)
    }

    pub fn native_call_async_chained(
        &mut self,
        module: &str,
        method: &str,
        arg: &str,
        target_slot: usize,
        resolve_event: Option<u32>,
        reject_event: Option<u32>,
    ) -> u64 {
        let caps = self.native.module_capabilities(&self.os, module);
        if !caps.implemented {
            let msg = format!(
                "UNSUPPORTED: native.{module}.{method} is not implemented on {}",
                caps.platform
            );
            self.native.last_error = Some(msg.clone());
            self.set(target_slot, StateValue::Text(msg));
            if let Some(rej_ev) = reject_event {
                self.native.push_deferred_event(rej_ev);
            }
            return 0;
        }
        let req_id = self.native.enqueue_async_full(
            module,
            method,
            arg,
            Some(target_slot),
            resolve_event,
            reject_event,
        );
        if matches!(
            self.os.target,
            CompileTarget::Windows | CompileTarget::MacOS | CompileTarget::Linux
        ) {
            if module == "fetch" {
                if method == "axios" {
                    let cancelled = json::parse_json(arg)
                        .ok()
                        .and_then(|v| {
                            if v.get_prop("cancelled").as_bool() {
                                Some(())
                            } else {
                                None
                            }
                        })
                        .is_some();
                    if cancelled {
                        let err_obj = crate::web_apis::axios_error_object(
                            0,
                            "",
                            "Request aborted by AbortController / CancelToken",
                        );
                        if let Some((Some(slot), Some(rej_ev), val)) =
                            self.native.resolve_async_full(
                                req_id,
                                false,
                                err_obj,
                                Some("ERR_CANCELED: aborted".into()),
                            )
                        {
                            self.set(slot, val);
                            self.native.push_deferred_event(rej_ev);
                        }
                        self.dirty = true;
                        return req_id;
                    }
                    match native::http_fetch_detailed(arg) {
                        Ok(resp) => {
                            let body_text = String::from_utf8_lossy(&resp.body).into_owned();
                            if resp.status >= 400 {
                                let msg =
                                    format!("Request failed with status code {}", resp.status);
                                let err_obj = crate::web_apis::axios_error_object(
                                    resp.status as i64,
                                    &body_text,
                                    &msg,
                                );
                                if let Some((Some(slot), rej_ev, val)) = self
                                    .native
                                    .resolve_async_full(req_id, false, err_obj, Some(msg.clone()))
                                {
                                    self.set(slot, val);
                                    if let Some(rev) = rej_ev {
                                        self.native.push_deferred_event(rev);
                                    }
                                } else {
                                    self.native.last_error = Some(msg);
                                }
                            } else {
                                let parsed = crate::web_apis::axios_response_with_headers(
                                    resp.status as i64,
                                    &body_text,
                                    resp.headers,
                                );
                                if let Some((Some(slot), res_ev, val)) =
                                    self.native.resolve_async_full(req_id, true, parsed, None)
                                {
                                    self.set(slot, val);
                                    if let Some(ev) = res_ev {
                                        self.native.push_deferred_event(ev);
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            let err_obj = crate::web_apis::axios_error_object(0, "", &e);
                            if let Some((Some(slot), Some(rej_ev), val)) = self
                                .native
                                .resolve_async_full(req_id, false, err_obj, Some(e.clone()))
                            {
                                self.set(slot, val);
                                self.native.push_deferred_event(rej_ev);
                            } else {
                                self.native.last_error = Some(e);
                            }
                        }
                    }
                } else if method == "response" {
                    match native::http_fetch_detailed(arg) {
                        Ok(resp) => {
                            let body_text = String::from_utf8_lossy(&resp.body).into_owned();
                            let parsed_data =
                                json::parse_json(&body_text).unwrap_or(StateValue::Null);
                            let mut obj = BTreeMap::new();
                            obj.insert("__type".into(), StateValue::Text("Response".into()));
                            obj.insert("ok".into(), StateValue::Bool(resp.status < 400));
                            obj.insert("status".into(), StateValue::Int(resp.status as i64));
                            obj.insert("statusText".into(), StateValue::Text(resp.status_text));
                            obj.insert("body".into(), StateValue::Text(body_text));
                            obj.insert("data".into(), parsed_data);
                            let resp_val = StateValue::Object(obj);
                            if let Some((Some(slot), res_ev, val)) =
                                self.native.resolve_async_full(req_id, true, resp_val, None)
                            {
                                self.set(slot, val);
                                if let Some(ev) = res_ev {
                                    self.native.push_deferred_event(ev);
                                }
                            }
                        }
                        Err(e) => {
                            let mut err_obj = BTreeMap::new();
                            err_obj.insert("__type".into(), StateValue::Text("Error".into()));
                            err_obj.insert("message".into(), StateValue::Text(e.clone()));
                            if let Some((Some(slot), Some(rej_ev), val)) =
                                self.native.resolve_async_full(
                                    req_id,
                                    false,
                                    StateValue::Object(err_obj),
                                    Some(e.clone()),
                                )
                            {
                                self.set(slot, val);
                                self.native.push_deferred_event(rej_ev);
                            } else {
                                self.native.last_error = Some(e);
                            }
                        }
                    }
                } else {
                    match http_fetch_arg(arg) {
                        Ok(body) => {
                            let parsed = json::parse_json(&body).unwrap_or(StateValue::Text(body));
                            if let Some((Some(slot), _, val)) =
                                self.native.resolve_async_full(req_id, true, parsed, None)
                            {
                                self.set(slot, val);
                            }
                        }
                        Err(e) => {
                            if let Some((Some(slot), Some(rej_ev), val)) =
                                self.native.resolve_async_full(
                                    req_id,
                                    false,
                                    StateValue::Text(String::new()),
                                    Some(e.clone()),
                                )
                            {
                                self.set(slot, val);
                                self.native.push_deferred_event(rej_ev);
                            } else {
                                self.native.last_error = Some(e);
                            }
                        }
                    }
                }
            } else {
                let sync_val = self.native.call_module(&self.os, module, method, arg);
                if let Some((Some(slot), _, val)) =
                    self.native.resolve_async_full(req_id, true, sync_val, None)
                {
                    self.set(slot, val);
                }
            }
        }
        self.dirty = true;
        req_id
    }

    pub fn resolve_native_async(
        &mut self,
        request_id: u64,
        ok: bool,
        value_text: &str,
        error: Option<&str>,
    ) -> bool {
        self.resolve_native_async_with_catch(request_id, ok, value_text, error)
            .0
    }

    pub fn resolve_native_async_with_catch(
        &mut self,
        request_id: u64,
        ok: bool,
        value_text: &str,
        error: Option<&str>,
    ) -> (bool, Option<EventId>) {
        let entry_meta = self.native.in_flight_entry(request_id);
        if let Some((ref mod_name, ref fn_name)) = entry_meta {
            if mod_name == "webview" && fn_name == "openCheckoutModal" {
                let _ = self.native.resolve_async_full(
                    request_id,
                    ok,
                    StateValue::Null,
                    error.map(str::to_string),
                );
                let parsed = json::parse_json(value_text).unwrap_or(StateValue::Null);
                let kind = if !ok {
                    "failed".to_string()
                } else {
                    let k = parsed.get_prop("kind").display();
                    if k.is_empty() {
                        "dismiss".to_string()
                    } else {
                        k
                    }
                };
                let data = if !ok {
                    let mut err_obj = BTreeMap::new();
                    let mut inner = BTreeMap::new();
                    inner.insert(
                        "description".into(),
                        StateValue::Text(
                            error
                                .filter(|s| !s.is_empty())
                                .unwrap_or("Payment checkout failed.")
                                .to_string(),
                        ),
                    );
                    err_obj.insert("error".into(), StateValue::Object(inner));
                    StateValue::Object(err_obj)
                } else {
                    parsed.get_prop("data")
                };
                if let Ok(mut b) = self.browser.lock() {
                    if let Some(cid) = b.mobile_request_sessions.remove(&request_id) {
                        if let Some(sess) = b.active_mobile_sessions.remove(&cid) {
                            if let Ok(mut q) = b.completed_checkouts.lock() {
                                q.push(browser::CompletedCheckout {
                                    kind,
                                    data,
                                    handler_event: sess.handler_event,
                                    handler_param_slot: sess.handler_param_slot,
                                    ondismiss_event: sess.ondismiss_event,
                                    failed_event: sess.failed_event,
                                    failed_param_slot: sess.failed_param_slot,
                                });
                            }
                        }
                    }
                }
                self.dirty = true;
                return (true, None);
            }
        }

        let is_fetch_response = matches!(
            entry_meta.as_ref(),
            Some((m, f)) if m == "fetch" && f == "response"
        );
        let val = if is_fetch_response {
            if !ok {
                let mut err_obj = BTreeMap::new();
                err_obj.insert("__type".into(), StateValue::Text("Error".into()));
                err_obj.insert(
                    "message".into(),
                    StateValue::Text(
                        error
                            .filter(|s| !s.is_empty())
                            .unwrap_or(value_text)
                            .to_string(),
                    ),
                );
                StateValue::Object(err_obj)
            } else {
                let parsed = json::parse_json(value_text)
                    .unwrap_or_else(|_| StateValue::Text(value_text.to_string()));
                if parsed.get_prop("__type").display() == "Response" {
                    parsed
                } else {
                    let mut obj = BTreeMap::new();
                    obj.insert("__type".into(), StateValue::Text("Response".into()));
                    obj.insert("ok".into(), StateValue::Bool(true));
                    obj.insert("status".into(), StateValue::Int(200));
                    obj.insert("statusText".into(), StateValue::Text("OK".into()));
                    obj.insert("body".into(), StateValue::Text(value_text.to_string()));
                    obj.insert("data".into(), parsed);
                    StateValue::Object(obj)
                }
            }
        } else if ok && (value_text.starts_with('{') || value_text.starts_with('[')) {
            json::parse_json(value_text)
                .unwrap_or_else(|_| StateValue::Text(value_text.to_string()))
        } else {
            StateValue::Text(value_text.to_string())
        };
        if let Some((maybe_slot, reject_ev, resolved_val)) =
            self.native
                .resolve_async_full(request_id, ok, val, error.map(str::to_string))
        {
            if let Some(slot) = maybe_slot {
                self.set(slot, resolved_val);
            }
            self.dirty = true;
            (true, reject_ev.map(EventId))
        } else {
            (false, None)
        }
    }

    pub fn init_ref(&mut self, index: usize, initial: StateValue) {
        if self.refs.len() <= index {
            self.refs.resize(index + 1, StateValue::Null);
            self.refs[index] = initial;
        }
    }

    pub fn get_ref(&self, index: usize) -> StateValue {
        self.refs.get(index).cloned().unwrap_or(StateValue::Null)
    }

    pub fn set_ref(&mut self, index: usize, value: StateValue) {
        if self.refs.len() <= index {
            self.refs.resize(index + 1, StateValue::Null);
        }
        self.refs[index] = value;
    }

    pub fn nav_push(&mut self, url: impl Into<String>) {
        self.pending_nav = Some(NavCommand::Push(url.into()));
        self.dirty = true;
    }

    pub fn nav_replace(&mut self, url: impl Into<String>) {
        self.pending_nav = Some(NavCommand::Replace(url.into()));
        self.dirty = true;
    }

    pub fn nav_back(&mut self) {
        self.pending_nav = Some(NavCommand::Back);
        self.dirty = true;
    }

    pub fn current_pathname(&self) -> &str {
        self.nav_history.last().map(String::as_str).unwrap_or("/")
    }

    pub fn nav_param(&self, key: &str) -> String {
        self.nav_params.get(key).cloned().unwrap_or_default()
    }

    pub fn search_param(&self, key: &str) -> String {
        self.search_params.get(key).cloned().unwrap_or_default()
    }

    pub fn reset_effects(&mut self) {
        self.effects.clear();
    }

    pub fn should_run_effect(&mut self, index: usize, deps: Option<&[StateValue]>) -> bool {
        if self.effects.len() <= index {
            self.effects
                .resize_with(index + 1, EffectSlotState::default);
        }
        let slot = &mut self.effects[index];
        if !slot.mounted {
            slot.mounted = true;
            slot.last_deps = deps.map(|d| d.to_vec());
            return true;
        }
        match (deps, &slot.last_deps) {
            (Some(new_deps), Some(old_deps)) if new_deps != old_deps.as_slice() => {
                slot.last_deps = Some(new_deps.to_vec());
                true
            }
            (Some(new_deps), None) => {
                slot.last_deps = Some(new_deps.to_vec());
                true
            }
            _ => false,
        }
    }

    pub fn mark_effect_unmounted(&mut self, index: usize) -> bool {
        if let Some(slot) = self.effects.get_mut(index) {
            if slot.mounted {
                slot.mounted = false;
                return true;
            }
        }
        false
    }

    pub fn drain_deferred_events(&mut self) -> Vec<EventId> {
        self.native
            .drain_deferred_events()
            .into_iter()
            .map(EventId)
            .collect()
    }

    pub fn drain_native_calls(&mut self) -> Vec<NativeCallRequest> {
        self.native.drain_calls()
    }

    pub fn init_slot(&mut self, index: usize, initial: StateValue) {
        if self.slots.len() <= index {
            self.slots.resize(index + 1, StateValue::Int(0));
        }
        self.slots[index] = initial;
        self.dirty = true;
    }

    pub fn get(&self, index: usize) -> &StateValue {
        &self.slots[index]
    }

    pub fn get_i64(&self, index: usize) -> i64 {
        self.slots.get(index).map(StateValue::as_i64).unwrap_or(0)
    }

    pub fn get_bool(&self, index: usize) -> bool {
        self.slots
            .get(index)
            .map(StateValue::as_bool)
            .unwrap_or(false)
    }

    pub fn get_text(&self, index: usize) -> String {
        self.slots
            .get(index)
            .map(StateValue::display)
            .unwrap_or_default()
    }

    pub fn set(&mut self, index: usize, value: StateValue) {
        if self.slots.get(index) != Some(&value) {
            if self.slots.len() <= index {
                self.slots.resize(index + 1, StateValue::Int(0));
            }
            self.slots[index] = value;
            self.mark_dirty();
        }
    }

    pub fn event_value(&self) -> StateValue {
        StateValue::Text(self.event_text.clone())
    }

    pub fn set_event_text(&mut self, text: impl Into<String>) {
        self.event_text = text.into();
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    pub fn mark_dirty(&mut self) {
        if self.batch_depth > 0 {
            self.pending_dirty = true;
        } else {
            self.dirty = true;
        }
    }

    pub fn begin_batch(&mut self) {
        self.batch_depth += 1;
    }

    pub fn end_batch(&mut self) -> bool {
        if self.batch_depth == 0 {
            return self.dirty;
        }
        self.batch_depth -= 1;
        if self.batch_depth == 0 && self.pending_dirty {
            self.pending_dirty = false;
            self.dirty = true;
            self.batched_commits += 1;
        }
        self.dirty
    }

    pub fn batched_commits(&self) -> u64 {
        self.batched_commits
    }

    pub fn with_batch<F>(&mut self, f: F) -> bool
    where
        F: FnOnce(&mut Self),
    {
        self.begin_batch();
        f(self);
        self.end_batch()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EventId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VirtualKind {
    List,
    Grid,
    SectionList,
}

/// Lazy item factory invoked ONLY for visible rows/cells + overscan inside `PingEngine`.
pub trait VirtualItemBuilder: Send + Sync {
    fn render_item(&self, index: usize) -> RenderNode;

    fn item_key(&self, index: usize) -> String {
        index.to_string()
    }

    fn item_estimated_size(&self, _index: usize) -> Option<f32> {
        None
    }

    fn section_header(&self, _section_idx: usize, title: &str) -> RenderNode {
        RenderNode::element(
            900_000,
            "div",
            "px-3 py-2 bg-slate-100 text-xs font-bold text-slate-700",
        )
        .with_text(title)
    }

    fn render_section_item(
        &self,
        _section_idx: usize,
        _item_idx_in_section: usize,
        flat_idx: usize,
    ) -> RenderNode {
        self.render_item(flat_idx)
    }
}

#[derive(Clone)]
pub struct VirtualSpec {
    pub kind: VirtualKind,
    pub total_count: usize,
    pub estimated_item_size: f32,
    pub overscan: usize,
    pub horizontal: bool,
    pub columns: usize,
    pub gap: f32,
    pub end_reached_threshold: f32,
    pub on_end_reached: Option<EventId>,
    pub scroll_id: u32,
    pub builder_sig: u64,
    pub sections: Vec<(String, usize, usize)>,
    pub builder: std::sync::Arc<dyn VirtualItemBuilder>,
}

impl std::fmt::Debug for VirtualSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirtualSpec")
            .field("kind", &self.kind)
            .field("total_count", &self.total_count)
            .field("estimated_item_size", &self.estimated_item_size)
            .field("overscan", &self.overscan)
            .field("horizontal", &self.horizontal)
            .field("columns", &self.columns)
            .field("scroll_id", &self.scroll_id)
            .field("builder_sig", &self.builder_sig)
            .finish()
    }
}

impl PartialEq for VirtualSpec {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.total_count == other.total_count
            && self.estimated_item_size.to_bits() == other.estimated_item_size.to_bits()
            && self.overscan == other.overscan
            && self.horizontal == other.horizontal
            && self.columns == other.columns
            && self.gap.to_bits() == other.gap.to_bits()
            && self.end_reached_threshold.to_bits() == other.end_reached_threshold.to_bits()
            && self.on_end_reached == other.on_end_reached
            && self.scroll_id == other.scroll_id
            && self.builder_sig == other.builder_sig
            && self.sections == other.sections
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalSpec {
    pub container_id: Option<String>,
    pub kind: String,
    pub layer: i32,
    pub trap_focus: bool,
    pub close_on_escape: bool,
    pub close_on_outside_click: bool,
    pub on_dismiss: Option<EventId>,
}

impl Default for PortalSpec {
    fn default() -> Self {
        Self {
            container_id: None,
            kind: "portal".into(),
            layer: 50,
            trap_focus: true,
            close_on_escape: true,
            close_on_outside_click: true,
            on_dismiss: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderNode {
    pub id: u32,
    pub dom_id: Option<String>,
    pub key: Option<String>,
    pub tag: String,
    pub style: Style,
    pub text: Option<String>,
    pub image_src: Option<String>,
    pub svg_markup: Option<String>,
    pub on_click: Option<EventId>,
    pub on_click_nav: Option<String>,
    pub input_slot: Option<usize>,
    pub on_change: Option<EventId>,
    pub on_submit: Option<EventId>,
    pub is_password: bool,
    pub placeholder: Option<String>,
    pub system_bar: Option<SystemBarStyle>,
    pub portal: Option<PortalSpec>,
    pub virtual_spec: Option<VirtualSpec>,
    pub vnode_listeners: Vec<(String, String)>,
    pub children: Vec<RenderNode>,
}

impl RenderNode {
    pub fn element(id: u32, tag: &str, class_name: &str) -> Self {
        Self {
            id,
            dom_id: None,
            key: None,
            tag: tag.to_string(),
            style: parse_tag_with_classes(tag, class_name),
            text: None,
            image_src: None,
            svg_markup: None,
            on_click: None,
            on_click_nav: None,
            input_slot: None,
            on_change: None,
            on_submit: None,
            is_password: false,
            placeholder: None,
            system_bar: None,
            portal: None,
            virtual_spec: None,
            vnode_listeners: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn portal(id: u32, class_name: &str, spec: PortalSpec) -> Self {
        Self::element(id, "portal", class_name).with_portal(spec)
    }

    pub fn with_dom_id(mut self, dom_id: impl Into<String>) -> Self {
        self.dom_id = Some(dom_id.into());
        self
    }

    pub fn with_portal(mut self, spec: PortalSpec) -> Self {
        self.portal = Some(spec);
        self
    }

    pub fn with_key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn with_image_src(mut self, src: impl Into<String>) -> Self {
        self.image_src = Some(src.into());
        self
    }

    pub fn with_svg_markup(mut self, svg: impl Into<String>) -> Self {
        self.svg_markup = Some(svg.into());
        self
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn with_on_click(mut self, event: EventId) -> Self {
        self.on_click = Some(event);
        self
    }

    pub fn with_on_click_nav(mut self, href: impl Into<String>) -> Self {
        self.on_click_nav = Some(href.into());
        self
    }

    pub fn with_input_slot(mut self, slot: usize) -> Self {
        self.input_slot = Some(slot);
        self
    }

    pub fn with_on_change(mut self, event: EventId) -> Self {
        self.on_change = Some(event);
        self
    }

    pub fn with_on_submit(mut self, event: EventId) -> Self {
        self.on_submit = Some(event);
        self
    }

    pub fn with_password(mut self, is_pw: bool) -> Self {
        self.is_password = is_pw;
        self
    }

    pub fn with_placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = Some(text.into());
        self
    }

    pub fn with_system_bar(mut self, bar: SystemBarStyle) -> Self {
        self.system_bar = Some(bar);
        self
    }

    pub fn with_virtual(mut self, spec: VirtualSpec) -> Self {
        self.virtual_spec = Some(spec);
        self
    }

    pub fn with_children(mut self, children: Vec<RenderNode>) -> Self {
        self.children = children;
        self
    }

    /// Attaches a compiled JS/TS AOT return value as either a native `RenderNode`/portal child
    /// (when `__pn_jsx` VNode metadata is present) or formatted text content.
    pub fn with_vnode_or_text(mut self, base_id: u32, val: StateValue) -> Self {
        let mut nid = base_id.saturating_mul(100).saturating_add(90);
        if let Some(child) = render_node_from_vnode(&val, &mut nid) {
            self.children.push(child);
        } else {
            let txt = val.display();
            if !txt.is_empty() {
                self.text = Some(txt);
            }
        }
        self
    }
}

pub fn find_system_bar(node: &RenderNode) -> Option<SystemBarStyle> {
    let mut active = node.system_bar.clone();
    for child in &node.children {
        if let Some(child_bar) = find_system_bar(child) {
            active = Some(child_bar);
        }
    }
    active
}

/// Trait implemented by AOT-compiled PingNative applications.
pub trait NativeApp {
    fn init_state(&self, state: &mut StateStore);
    fn render(&self, state: &StateStore) -> RenderNode;
    fn dispatch(&mut self, event: EventId, state: &mut StateStore);
    fn sync_effects(&mut self, _state: &mut StateStore) {}
    fn unmount_effects(&mut self, _state: &mut StateStore) {}
    fn poll_reload(&mut self, _state: &mut StateStore) -> bool {
        false
    }
}

/// Stateful host driving a compiled `NativeApp`.
pub struct RuntimeHost<A: NativeApp> {
    pub app: A,
    pub state: StateStore,
    cached_tree: Option<RenderNode>,
}

impl<A: NativeApp> RuntimeHost<A> {
    pub fn new(mut app: A) -> Self {
        let mut state = StateStore::new();
        {
            let _scope = browser::BrowserContextScope::enter(std::sync::Arc::clone(&state.browser));
            app.init_state(&mut state);
            app.sync_effects(&mut state);
        }
        Self {
            app,
            state,
            cached_tree: None,
        }
    }

    pub fn set_storage_dir(&mut self, dir: std::path::PathBuf) {
        let _scope =
            browser::BrowserContextScope::enter(std::sync::Arc::clone(&self.state.browser));
        self.app.unmount_effects(&mut self.state);
        self.state.native.cancel_all_async();
        self.state.reset_effects();
        self.state.set_storage_dir(dir);
        self.app.init_state(&mut self.state);
        self.app.sync_effects(&mut self.state);
        self.pump_deferred();
        self.cached_tree = None;
    }

    pub fn sweep_expired_async(&mut self, now_ms: u64) -> usize {
        let expired = self.state.native.sweep_expired_async(now_ms);
        let count = expired.len();
        for (_id, maybe_slot, _rej_ev, msg) in expired {
            if let Some(slot) = maybe_slot {
                self.state.set(slot, StateValue::Text(msg));
            }
        }
        if count > 0 {
            self.state.dirty = true;
            self.pump_deferred();
        }
        count
    }

    fn drain_browser_checkout_queues(&mut self) -> bool {
        let (mobile_modals, checkouts) = self
            .state
            .browser
            .lock()
            .map(|mut b| {
                (
                    b.take_pending_mobile_checkouts(),
                    b.take_completed_checkouts(),
                )
            })
            .unwrap_or_default();

        for m in mobile_modals {
            let mut payload = BTreeMap::new();
            payload.insert("sessionId".into(), StateValue::Int(m.id));
            payload.insert("title".into(), StateValue::Text(m.title));
            payload.insert("html".into(), StateValue::Text(m.html));
            let arg = json::stringify_json(&StateValue::Object(payload));
            let req_id = self.state.native.enqueue_async_full(
                "webview",
                "openCheckoutModal",
                &arg,
                None,
                None,
                None,
            );
            if let Ok(mut b) = self.state.browser.lock() {
                b.mobile_request_sessions.insert(req_id, m.id);
            }
            self.state.dirty = true;
        }

        let mut checkout_changed = false;
        for c in checkouts {
            checkout_changed = true;
            match c.kind.as_str() {
                "success" => {
                    if let Some(slot) = c.handler_param_slot {
                        self.state.set(slot, c.data);
                    }
                    if let Some(ev) = c.handler_event {
                        self.state.native.push_deferred_event(ev);
                    }
                }
                "failed" => {
                    if let Some(slot) = c.failed_param_slot {
                        self.state.set(slot, c.data);
                    }
                    if let Some(ev) = c.failed_event {
                        self.state.native.push_deferred_event(ev);
                    }
                }
                _ => {
                    if let Some(ev) = c.ondismiss_event {
                        self.state.native.push_deferred_event(ev);
                    }
                }
            }
        }
        checkout_changed
    }

    pub fn pump_deferred(&mut self) {
        let _scope =
            browser::BrowserContextScope::enter(std::sync::Arc::clone(&self.state.browser));
        let _roots = browser::StateRootsScope::enter(self.state.collect_live_fn_ids());
        if let Ok(mut b) = self.state.browser.lock() {
            b.target_platform = self.state.os.target;
        }
        for _ in 0..32 {
            let _ = self.drain_browser_checkout_queues();
            let (dom_evs, dom_payloads) = self
                .state
                .browser
                .lock()
                .map(|mut b| {
                    (
                        b.take_pending_dom_events(),
                        b.take_pending_dom_event_payloads(),
                    )
                })
                .unwrap_or_default();
            let mut pending = self.state.drain_deferred_events();
            pending.extend(dom_evs.into_iter().map(EventId));
            if pending.is_empty() && dom_payloads.is_empty() {
                break;
            }
            for ev in pending {
                self.app.dispatch(ev, &mut self.state);
            }
            for (ev_id, param_slot, arg0) in dom_payloads {
                if let Some(slot) = param_slot {
                    self.state.set(slot, arg0);
                }
                self.app.dispatch(EventId(ev_id), &mut self.state);
            }
        }
        let _ = self.drain_browser_checkout_queues();
    }

    pub fn invalidate_tree(&mut self) {
        self.cached_tree = None;
        self.state.dirty = true;
    }

    pub fn tree(&mut self) -> &RenderNode {
        let _scope =
            browser::BrowserContextScope::enter(std::sync::Arc::clone(&self.state.browser));
        let _roots = browser::StateRootsScope::enter(self.state.collect_live_fn_ids());
        self.pump_deferred();
        self.app.sync_effects(&mut self.state);
        self.pump_deferred();
        if self.cached_tree.is_none() || self.state.is_dirty() {
            self.cached_tree = Some(self.app.render(&self.state));
            self.state.clear_dirty();
        }
        self.cached_tree.as_ref().expect("tree initialized")
    }

    pub fn trigger(&mut self, event: EventId) -> bool {
        let _scope =
            browser::BrowserContextScope::enter(std::sync::Arc::clone(&self.state.browser));
        let _roots = browser::StateRootsScope::enter(self.state.collect_live_fn_ids());
        if let Ok(mut b) = self.state.browser.lock() {
            b.target_platform = self.state.os.target;
        }
        self.state.begin_batch();
        self.app.dispatch(event, &mut self.state);
        self.pump_deferred();
        self.app.sync_effects(&mut self.state);
        self.pump_deferred();
        self.state.end_batch()
    }

    pub fn advance_animations(&mut self, dt_ms: u32) -> bool {
        let _scope =
            browser::BrowserContextScope::enter(std::sync::Arc::clone(&self.state.browser));
        if self.state.advance_animations(dt_ms) {
            self.cached_tree = None;
            return true;
        }
        false
    }

    /// Executes due `requestAnimationFrame` & layout/media observer callbacks for
    /// one native frame tick and advances active UI transitions.
    pub fn step_frame(&mut self, now_ms: f64, dt_ms: u32) -> bool {
        let _scope =
            browser::BrowserContextScope::enter(std::sync::Arc::clone(&self.state.browser));
        let _roots = browser::StateRootsScope::enter(self.state.collect_live_fn_ids());
        let mut changed = false;
        if browser::step_host_frame(&self.state.browser, now_ms) > 0 {
            self.pump_deferred();
            self.app.sync_effects(&mut self.state);
            self.pump_deferred();
            self.state.dirty = true;
            self.cached_tree = None;
            changed = true;
        }
        if self.state.advance_animations(dt_ms) {
            self.cached_tree = None;
            changed = true;
        }
        changed
    }

    pub fn has_pending_frames(&self) -> bool {
        if !self.state.motions.is_empty() {
            return true;
        }
        self.state
            .browser
            .lock()
            .map(|b| b.pending_raf_count() > 0 || b.pending_callback_count() > 0)
            .unwrap_or(false)
    }

    /// Dispatches a W3C 3-phase DOM event into the active `BrowserHost` and syncs any
    /// reactive state / effects triggered by event listeners.
    pub fn dispatch_browser_event(
        &mut self,
        target_id: i64,
        ctor: &str,
        event_type: &str,
        init: std::collections::BTreeMap<String, StateValue>,
    ) -> (bool, bool) {
        let _scope =
            browser::BrowserContextScope::enter(std::sync::Arc::clone(&self.state.browser));
        let _roots = browser::StateRootsScope::enter(self.state.collect_live_fn_ids());
        let ev = browser::aot_new_dom_event(
            ctor,
            &StateValue::Text(event_type.to_string()),
            &StateValue::Object(init),
        );
        let not_canceled = browser::dispatch_event_on_host(&self.state.browser, target_id, &ev);
        self.pump_deferred();
        self.app.sync_effects(&mut self.state);
        self.pump_deferred();
        let mutated = self.state.is_dirty() || browser::aot_react_take_dirty();
        if mutated {
            self.state.dirty = true;
            self.cached_tree = None;
        }
        (not_canceled, mutated)
    }

    pub fn flush_microtasks(&mut self) -> bool {
        let _scope =
            browser::BrowserContextScope::enter(std::sync::Arc::clone(&self.state.browser));
        let _roots = browser::StateRootsScope::enter(self.state.collect_live_fn_ids());
        if browser::flush_host_microtasks(&self.state.browser) > 0 {
            self.pump_deferred();
            self.app.sync_effects(&mut self.state);
            self.pump_deferred();
            self.state.dirty = true;
            self.cached_tree = None;
            return true;
        }
        false
    }

    pub fn collect_live_fn_ids(&self) -> std::collections::HashSet<usize> {
        self.state.collect_live_fn_ids()
    }

    pub fn unmount(&mut self) {
        let _scope =
            browser::BrowserContextScope::enter(std::sync::Arc::clone(&self.state.browser));
        self.app.unmount_effects(&mut self.state);
        self.state.native.cancel_all_async();
        self.state.reset_effects();
        self.cached_tree = None;
    }

    pub fn poll_reload(&mut self) -> bool {
        let _scope =
            browser::BrowserContextScope::enter(std::sync::Arc::clone(&self.state.browser));
        let now_ms = browser::monotonic_now_ms();
        let stepped = self.step_frame(now_ms, 16);
        let checkout_changed = self.drain_browser_checkout_queues();
        let has_dom_evs = self
            .state
            .browser
            .lock()
            .map(|b| !b.pending_dom_events.is_empty() || !b.pending_dom_event_payloads.is_empty())
            .unwrap_or(false)
            || browser::aot_react_take_dirty();
        if checkout_changed || has_dom_evs {
            self.pump_deferred();
            self.app.sync_effects(&mut self.state);
            self.pump_deferred();
            self.cached_tree = None;
        }
        if self.app.poll_reload(&mut self.state) || stepped || checkout_changed || has_dom_evs {
            self.cached_tree = None;
            return true;
        }
        false
    }
}

/// Converts a JSX/Portal `StateValue` VNode produced by compiled AOT JavaScript
/// helpers (`createPortal(...)` / `React.createElement(...)`) into a native `RenderNode`.
pub fn render_node_from_vnode(val: &StateValue, next_id: &mut u32) -> Option<RenderNode> {
    let StateValue::Object(m) = val else {
        return None;
    };
    if !m.get("__pn_jsx").is_some_and(StateValue::as_bool) {
        return None;
    }
    let id = *next_id;
    *next_id = next_id.saturating_add(1);
    let is_portal = m.get("__pn_portal").is_some_and(StateValue::as_bool);
    let props = m.get("props").unwrap_or(&StateValue::Null);
    let cls = props.get_prop("className").display();
    let raw_tag = m
        .get("type")
        .map(StateValue::display)
        .unwrap_or_else(|| "div".into());
    let tag = if is_portal {
        "portal"
    } else if raw_tag.is_empty()
        || raw_tag == "__pn_builtin:React.Fragment"
        || raw_tag == "__pn_sym:react.fragment"
        || raw_tag == "Fragment"
    {
        "div"
    } else {
        raw_tag.as_str()
    };
    let mut node = RenderNode::element(id, tag, &cls);
    let mut did = props.get_prop("id").display();
    for (react_ev, dom_ev) in [
        ("onClick", "click"),
        ("onMouseDown", "mousedown"),
        ("onMouseUp", "mouseup"),
        ("onMouseEnter", "mouseenter"),
        ("onMouseOver", "mouseover"),
        ("onMouseMove", "mousemove"),
        ("onTouchEnd", "touchend"),
        ("onKeyDown", "keydown"),
        ("onKeyUp", "keyup"),
        ("onInput", "input"),
        ("onChange", "change"),
        ("onFocus", "focus"),
        ("onBlur", "blur"),
    ] {
        let cb = props.get_prop(react_ev).display();
        if cb.starts_with("__ping_fn__:") || cb.starts_with("__pn_fn:") {
            node.vnode_listeners.push((dom_ev.to_string(), cb));
        }
    }
    if !node.vnode_listeners.is_empty() && std::env::var("PN_TRACE_VNODE").is_ok() {
        eprintln!(
            "[PN_TRACE_VN_NODE] id={id} tag={tag} did={did:?} listeners={:?}",
            node.vnode_listeners
        );
    }
    if did.is_empty() && (!node.vnode_listeners.is_empty() || tag == "input") {
        did = format!("__pn_vn_{id}");
    }
    if !did.is_empty() {
        node = node.with_dom_id(did);
    }
    if tag == "input" {
        let val_str = props.get_prop("value").display();
        if !val_str.is_empty() {
            node = node.with_text(val_str);
        }
    }
    if is_portal {
        let layer = match props.get_prop("__portal_layer") {
            StateValue::Int(n) => n as i32,
            _ => 50,
        };
        let kind = {
            let k = props.get_prop("__portal_kind").display();
            if k.is_empty() {
                "portal".into()
            } else {
                k
            }
        };
        let container_id = {
            let cid = props.get_prop("__portal_target").get_prop("id").display();
            if cid.is_empty() {
                None
            } else {
                Some(cid)
            }
        };
        let trap_focus = !matches!(props.get_prop("trapFocus"), StateValue::Bool(false));
        let close_on_escape = !matches!(props.get_prop("closeOnEscape"), StateValue::Bool(false));
        let close_on_outside_click = !matches!(
            props.get_prop("closeOnOutsideClick"),
            StateValue::Bool(false)
        );
        node = node.with_portal(PortalSpec {
            container_id,
            kind,
            layer,
            trap_focus,
            close_on_escape,
            close_on_outside_click,
            on_dismiss: None,
        });
    }
    let mut children = Vec::new();
    let mut text_parts = Vec::new();
    if let Some(StateValue::Array(ch)) = m.get("children") {
        fn push_vnode_item(
            item: &StateValue,
            next_id: &mut u32,
            children: &mut Vec<RenderNode>,
            text_parts: &mut Vec<String>,
        ) {
            if let StateValue::Array(sub) = item {
                for s in sub {
                    push_vnode_item(s, next_id, children, text_parts);
                }
            } else if let Some(child_node) = render_node_from_vnode(item, next_id) {
                children.push(child_node);
            } else if !matches!(
                item,
                StateValue::Object(_) | StateValue::Null | StateValue::Bool(_)
            ) {
                let s = item.display();
                if !s.is_empty() {
                    text_parts.push(s);
                }
            }
        }
        for item in ch {
            push_vnode_item(item, next_id, &mut children, &mut text_parts);
        }
    }
    if !text_parts.is_empty() {
        node = node.with_text(text_parts.join(""));
    }
    if !children.is_empty() {
        node = node.with_children(children);
    }
    Some(node)
}

/// Normalizes a Web `public/` path or relative JSX image path (`"/images/x.png"`,
/// `"./public/images/x.png"`, `"../public/images/x.png"`, `"public/images/x.png"`) into the
/// canonical relative path inside the bundled `public/` directory (`"images/x.png"`).
pub fn normalize_public_asset_rel(src: &str) -> String {
    let mut s = src.trim().replace('\\', "/");
    loop {
        let trimmed = if let Some(rest) = s.strip_prefix('/') {
            rest.to_string()
        } else if let Some(rest) = s.strip_prefix("./") {
            rest.to_string()
        } else if let Some(rest) = s.strip_prefix("../") {
            rest.to_string()
        } else if s.len() >= 7 && s[..7].eq_ignore_ascii_case("public/") {
            s[7..].to_string()
        } else {
            break;
        };
        s = trimmed;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    struct CounterApp;

    impl NativeApp for CounterApp {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
        }

        fn render(&self, state: &StateStore) -> RenderNode {
            let count = state.get_i64(0);
            RenderNode::element(1, "div", "flex items-center p-4").with_children(vec![
                RenderNode::element(2, "h1", "").with_text(format!("Counter: {count}")),
                RenderNode::element(3, "button", "bg-blue-500 text-white p-4")
                    .with_text("Increment")
                    .with_on_click(EventId(1)),
            ])
        }

        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                let next = state.get_i64(0) + 1;
                state.set(0, StateValue::Int(next));
            }
        }
    }

    #[test]
    fn reactive_state_updates_render_tree() {
        let mut host = RuntimeHost::new(CounterApp);
        assert_eq!(host.tree().children[0].text.as_deref(), Some("Counter: 0"));
        assert!(host.trigger(EventId(1)));
        assert_eq!(host.tree().children[0].text.as_deref(), Some("Counter: 1"));
    }

    #[test]
    fn state_store_batching_coalesces_multiple_updates() {
        let mut store = StateStore::new();
        store.init_slot(0, StateValue::Int(0));
        store.init_slot(1, StateValue::Text("a".into()));
        store.clear_dirty();

        let became_dirty = store.with_batch(|s| {
            s.set(0, StateValue::Int(42));
            s.set(1, StateValue::Text("b".into()));
            assert!(!s.is_dirty(), "dirty stays deferred until batch commits");
        });
        assert!(became_dirty);
        assert!(store.is_dirty());
        assert_eq!(store.batched_commits(), 1);
        assert_eq!(store.get_i64(0), 42);
        assert_eq!(store.get_text(1), "b");
    }

    #[test]
    fn normalizes_web_and_relative_public_asset_paths() {
        assert_eq!(
            normalize_public_asset_rel("/images/test.png"),
            "images/test.png"
        );
        assert_eq!(
            normalize_public_asset_rel("../public/images/test.png"),
            "images/test.png"
        );
        assert_eq!(
            normalize_public_asset_rel("./public/images/test.png"),
            "images/test.png"
        );
        assert_eq!(
            normalize_public_asset_rel("public/images/test.png"),
            "images/test.png"
        );
        assert_eq!(
            normalize_public_asset_rel("images/test.png"),
            "images/test.png"
        );
    }
}
