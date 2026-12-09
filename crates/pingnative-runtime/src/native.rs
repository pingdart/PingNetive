//! Universal `native` device API runtime, honest capability reporting,
//! async request/callback queue, and Win32/macOS bindings.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use crate::os::{CompileTarget, OsInfo};
use crate::StateValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeErrorCode {
    Unavailable,
    PermissionDenied,
    Cancelled,
    Unsupported,
    Timeout,
    InvalidArgument,
    HardwareError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionState {
    Granted,
    Denied,
    Prompt,
    Unavailable,
}

impl PermissionState {
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionState::Granted => "granted",
            PermissionState::Denied => "denied",
            PermissionState::Prompt => "prompt",
            PermissionState::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeSupportLevel {
    Supported,
    Limited,
    Unavailable,
}

impl NativeSupportLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            NativeSupportLevel::Supported => "supported",
            NativeSupportLevel::Limited => "limited",
            NativeSupportLevel::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCapabilities {
    pub module: &'static str,
    pub method: Option<String>,
    pub platform: &'static str,
    pub supported: bool,
    pub implemented: bool,
    pub hardware_available: bool,
    pub available: bool,
    pub support: NativeSupportLevel,
    pub permission_status: PermissionState,
    pub backend_api: &'static str,
    pub limitations: &'static [&'static str],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCallRequest {
    pub request_id: u64,
    pub module: String,
    pub method: String,
    pub arg: String,
    pub target_slot: Option<usize>,
}

pub const DEFAULT_NATIVE_ASYNC_TIMEOUT_MS: u64 = 30_000;

fn current_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Parses a structured JSON `{"key": ..., "value": ..., "args": [...]}` argument payload,
/// falling back cleanly for direct non-JSON callers.
pub fn parse_kv_args(arg: &str) -> (String, String) {
    let trimmed = arg.trim();
    if trimmed.starts_with('{') {
        if let Ok(StateValue::Object(obj)) = crate::json::parse_json(trimmed) {
            if let Some(StateValue::Array(items)) = obj.get("args") {
                if items.len() >= 2 {
                    return (items[0].display(), items[1].display());
                }
                if items.len() == 1 {
                    return (items[0].display(), String::new());
                }
            }
            let key = obj.get("key").map(StateValue::display).unwrap_or_default();
            let val = obj
                .get("value")
                .map(StateValue::display)
                .unwrap_or_default();
            return (key, val);
        }
    }
    match arg.split_once('|') {
        Some((k, v)) => (k.to_string(), v.to_string()),
        None => (arg.to_string(), String::new()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingAsyncCall {
    pub request_id: u64,
    pub module: String,
    pub method: String,
    pub target_slot: Option<usize>,
    pub on_resolve_event: Option<u32>,
    pub on_reject_event: Option<u32>,
    pub created_epoch_ms: u64,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone)]
pub struct NativeRuntime {
    pub flashlight_on: bool,
    pub battery_level: f64,
    pub battery_charging: bool,
    pub network_connected: bool,
    pub network_type: String,
    pub clipboard_text: String,
    pub last_result: String,
    pub last_status: String,
    pub last_error: Option<String>,
    pub files_root: Option<PathBuf>,
    pub secure_root: Option<PathBuf>,
    next_request_id: u64,
    pending_calls: Vec<NativeCallRequest>,
    in_flight: HashMap<u64, PendingAsyncCall>,
    pending_dispatch_events: Vec<u32>,
    pub hardware_overrides: HashMap<String, bool>,
    pub permission_overrides: HashMap<String, PermissionState>,
}

impl Default for NativeRuntime {
    fn default() -> Self {
        Self {
            flashlight_on: false,
            battery_level: 1.0,
            battery_charging: true,
            network_connected: true,
            network_type: "wifi".to_string(),
            clipboard_text: String::new(),
            last_result: String::new(),
            last_status: String::new(),
            last_error: None,
            files_root: None,
            secure_root: None,
            next_request_id: 1,
            pending_calls: Vec::new(),
            in_flight: HashMap::new(),
            pending_dispatch_events: Vec::new(),
            hardware_overrides: HashMap::new(),
            permission_overrides: HashMap::new(),
        }
    }
}

impl NativeRuntime {
    pub fn drain_calls(&mut self) -> Vec<NativeCallRequest> {
        std::mem::take(&mut self.pending_calls)
    }

    pub fn push_deferred_event(&mut self, ev: u32) {
        self.pending_dispatch_events.push(ev);
    }

    pub fn drain_deferred_events(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.pending_dispatch_events)
    }

    pub fn pending_calls(&self) -> &[NativeCallRequest] {
        &self.pending_calls
    }

    pub fn in_flight_entry(&self, request_id: u64) -> Option<(String, String)> {
        self.in_flight
            .get(&request_id)
            .map(|e| (e.module.clone(), e.method.clone()))
    }

    pub fn in_flight_count(&self) -> usize {
        self.in_flight.len()
    }

    pub fn clear_calls(&mut self) {
        self.pending_calls.clear();
    }

    pub fn set_hardware_available(&mut self, module: impl Into<String>, available: bool) {
        self.hardware_overrides.insert(module.into(), available);
    }

    pub fn set_permission_state(&mut self, module: impl Into<String>, perm: PermissionState) {
        self.permission_overrides.insert(module.into(), perm);
    }

    pub fn module_capabilities(&self, os: &OsInfo, module: &str) -> NativeCapabilities {
        self.apply_overrides(get_module_capabilities(os.target, module), module)
    }

    pub fn method_capabilities(
        &self,
        os: &OsInfo,
        module: &str,
        method: &str,
    ) -> NativeCapabilities {
        self.apply_overrides(get_method_capabilities(os.target, module, method), module)
    }

    fn apply_overrides(&self, mut caps: NativeCapabilities, module: &str) -> NativeCapabilities {
        if let Some(&hw) = self.hardware_overrides.get(module) {
            caps.hardware_available = hw;
        }
        if module == "filesystem" && caps.implemented && self.files_root.is_none() {
            caps.limitations = &["App files directory not initialized"];
        }
        if let Some(&perm) = self.permission_overrides.get(module) {
            caps.permission_status = perm;
        } else {
            #[cfg(target_os = "macos")]
            if caps.platform == "macOS"
                && caps.implemented
                && matches!(
                    module,
                    "camera"
                        | "microphone"
                        | "audioRecorder"
                        | "geolocation"
                        | "location"
                        | "bluetooth"
                        | "bluetoothLE"
                        | "contacts"
                        | "notifications"
                        | "localNotifications"
                        | "biometrics"
                        | "touchID"
                )
            {
                caps.permission_status = macos::permission_status(module);
            }
        }
        caps.available = caps.supported && caps.implemented && caps.hardware_available;
        caps
    }

    pub fn enqueue(
        &mut self,
        module: impl Into<String>,
        method: impl Into<String>,
        arg: impl Into<String>,
        target_slot: Option<usize>,
    ) -> u64 {
        self.enqueue_with_reject(module, method, arg, target_slot, None)
    }

    pub fn enqueue_with_reject(
        &mut self,
        module: impl Into<String>,
        method: impl Into<String>,
        arg: impl Into<String>,
        target_slot: Option<usize>,
        on_reject_event: Option<u32>,
    ) -> u64 {
        self.enqueue_async_full(module, method, arg, target_slot, None, on_reject_event)
    }

    pub fn enqueue_async_full(
        &mut self,
        module: impl Into<String>,
        method: impl Into<String>,
        arg: impl Into<String>,
        target_slot: Option<usize>,
        on_resolve_event: Option<u32>,
        on_reject_event: Option<u32>,
    ) -> u64 {
        self.enqueue_async_with_timeout(
            module,
            method,
            arg,
            target_slot,
            on_resolve_event,
            on_reject_event,
            DEFAULT_NATIVE_ASYNC_TIMEOUT_MS,
            current_epoch_ms(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn enqueue_async_with_timeout(
        &mut self,
        module: impl Into<String>,
        method: impl Into<String>,
        arg: impl Into<String>,
        target_slot: Option<usize>,
        on_resolve_event: Option<u32>,
        on_reject_event: Option<u32>,
        timeout_ms: u64,
        now_ms: u64,
    ) -> u64 {
        let request_id = self.next_request_id;
        self.next_request_id += 1;
        let mod_s = module.into();
        let meth_s = method.into();
        let arg_s = arg.into();
        self.in_flight.insert(
            request_id,
            PendingAsyncCall {
                request_id,
                module: mod_s.clone(),
                method: meth_s.clone(),
                target_slot,
                on_resolve_event,
                on_reject_event,
                created_epoch_ms: now_ms,
                timeout_ms: timeout_ms.max(1),
            },
        );
        self.pending_calls.push(NativeCallRequest {
            request_id,
            module: mod_s,
            method: meth_s,
            arg: arg_s,
            target_slot,
        });
        request_id
    }

    pub fn cancel_async(&mut self, request_id: u64) -> bool {
        let removed = self.in_flight.remove(&request_id).is_some();
        self.pending_calls.retain(|c| c.request_id != request_id);
        if removed {
            self.last_status = "cancelled".into();
            self.last_error = Some("CANCELLED: Native operation cancelled".into());
        }
        removed
    }

    /// Cancels every queued or in-flight native async request (e.g. on view detach or route teardown).
    pub fn cancel_all_async(&mut self) -> usize {
        let count = self.in_flight.len();
        self.in_flight.clear();
        self.pending_calls.clear();
        if count > 0 {
            self.last_status = "cancelled".into();
            self.last_error =
                Some("CANCELLED: Pending native operations cancelled on teardown".into());
        }
        count
    }

    /// Completes any expired in-flight async calls cleanly with a `TIMEOUT` error (at most once).
    pub fn sweep_expired_async(
        &mut self,
        now_ms: u64,
    ) -> Vec<(u64, Option<usize>, Option<u32>, String)> {
        let expired_ids: Vec<u64> = self
            .in_flight
            .iter()
            .filter_map(|(&id, call)| {
                let elapsed = now_ms.saturating_sub(call.created_epoch_ms);
                (elapsed >= call.timeout_ms).then_some(id)
            })
            .collect();
        let mut timed_out = Vec::new();
        for id in expired_ids {
            if let Some(entry) = self.in_flight.remove(&id) {
                self.pending_calls.retain(|c| c.request_id != id);
                let msg = format!(
                    "TIMEOUT: native.{}.{} exceeded {}ms",
                    entry.module, entry.method, entry.timeout_ms
                );
                self.last_error = Some(msg.clone());
                self.last_status = format!("{}.{}:timeout", entry.module, entry.method);
                if let Some(rej) = entry.on_reject_event {
                    self.pending_dispatch_events.push(rej);
                }
                timed_out.push((id, entry.target_slot, entry.on_reject_event, msg));
            }
        }
        timed_out
    }

    pub fn resolve_async(
        &mut self,
        request_id: u64,
        ok: bool,
        value: StateValue,
        error: Option<String>,
    ) -> Option<(Option<usize>, StateValue)> {
        let (slot, _, val) = self.resolve_async_full(request_id, ok, value, error)?;
        Some((slot, val))
    }

    pub fn resolve_async_full(
        &mut self,
        request_id: u64,
        ok: bool,
        value: StateValue,
        error: Option<String>,
    ) -> Option<(Option<usize>, Option<u32>, StateValue)> {
        let entry = self.in_flight.remove(&request_id)?;
        if ok {
            let final_value = if entry.module == "fetch" && entry.method == "axios" {
                let already_wrapped = matches!(&value, StateValue::Object(m) if m.contains_key("data") && m.contains_key("status") && m.contains_key("ok"));
                if already_wrapped {
                    value
                } else {
                    crate::web_apis::axios_response_object(200, &value.display())
                }
            } else {
                value
            };
            let disp = final_value.display();
            if entry.module == "clipboard" && entry.method == "read" {
                self.clipboard_text = disp.clone();
            } else if entry.module == "flashlight" {
                self.flashlight_on = final_value.as_bool();
            }
            self.last_result = disp;
            self.last_status = format!("{}.{}:ok", entry.module, entry.method);
            self.last_error = None;
            if let Some(res_ev) = entry.on_resolve_event {
                self.pending_dispatch_events.push(res_ev);
            }
            Some((entry.target_slot, None, final_value))
        } else {
            let err_msg = crate::security::redact_sensitive_for_log(
                &error.unwrap_or_else(|| format!("ERROR in {}.{}", entry.module, entry.method)),
            );
            self.last_error = Some(err_msg.clone());
            self.last_status = format!("{}.{}:error", entry.module, entry.method);
            let final_err_val = if entry.module == "fetch"
                && ((entry.method == "axios"
                    && matches!(&value, StateValue::Object(m) if m.contains_key("isAxiosError")))
                    || (entry.method == "response"
                        && matches!(&value, StateValue::Object(m) if m.get("__type").is_some_and(|v| v.display() == "Error"))))
            {
                value
            } else {
                StateValue::Text(err_msg)
            };
            Some((entry.target_slot, entry.on_reject_event, final_err_val))
        }
    }

    pub fn query_module(&self, os: &OsInfo, module: &str, method: &str, arg: &str) -> StateValue {
        let caps = if !arg.is_empty() && method == "getCapabilities" {
            self.method_capabilities(os, module, arg)
        } else {
            self.module_capabilities(os, module)
        };
        if method == "isAvailable" {
            if !arg.is_empty() {
                return StateValue::Bool(self.method_capabilities(os, module, arg).available);
            }
            return StateValue::Bool(caps.available);
        }
        if method == "getCapabilities" {
            let scope = caps
                .method
                .as_deref()
                .map(|m| format!(".{m}"))
                .unwrap_or_default();
            return StateValue::Text(format!(
                "{}{scope}:{} implemented={} hw={} ({})",
                caps.platform,
                caps.support.as_str(),
                caps.implemented,
                caps.hardware_available,
                caps.backend_api
            ));
        }
        if matches!(
            method,
            "checkPermission" | "checkPermissions" | "requestPermission" | "requestPermissions"
        ) {
            return StateValue::Text(caps.permission_status.as_str().to_string());
        }
        if !self.method_capabilities(os, module, method).implemented {
            return StateValue::Text(format!(
                "UNIMPLEMENTED: native.{module}.{method} on {}",
                caps.platform
            ));
        }

        match (module, method) {
            ("flashlight", "isOn") => StateValue::Bool(self.flashlight_on),
            ("clipboard", "read") => {
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    if let Some(txt) = win32::clipboard_read() {
                        return StateValue::Text(txt);
                    }
                }
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    if let Some(txt) = macos::clipboard_read() {
                        return StateValue::Text(txt);
                    }
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    if let Some(txt) = linux::clipboard_read() {
                        return StateValue::Text(txt);
                    }
                }
                StateValue::Text(self.clipboard_text.clone())
            }
            ("battery", "getInfo") => {
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    if let Some((pct, charging)) = win32::battery_status() {
                        return StateValue::Text(format!(
                            "{}% ({})",
                            (pct * 100.0).round() as i64,
                            if charging { "charging" } else { "battery" }
                        ));
                    }
                }
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    if let Some((pct, charging)) = macos::battery_status() {
                        return StateValue::Text(format!(
                            "{}% ({})",
                            (pct * 100.0).round() as i64,
                            if charging { "charging" } else { "battery" }
                        ));
                    }
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    if let Some((pct, charging)) = linux::battery_status() {
                        return StateValue::Text(format!(
                            "{}% ({})",
                            (pct * 100.0).round() as i64,
                            if charging { "charging" } else { "battery" }
                        ));
                    }
                }
                StateValue::Text(format!(
                    "{}% ({})",
                    (self.battery_level * 100.0).round() as i64,
                    if self.battery_charging {
                        "charging"
                    } else {
                        "battery"
                    }
                ))
            }
            ("device" | "deviceInfo", "getInfo") => StateValue::Text(format!(
                "{} {} ({})",
                os.device_manufacturer, os.device_model, os.os_version
            )),
            ("network", "getStatus") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    let (connected, kind) = macos::network_status();
                    return StateValue::Text(if connected {
                        format!("connected ({kind})")
                    } else {
                        "offline".into()
                    });
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    let (connected, kind) = linux::network_status();
                    return StateValue::Text(if connected {
                        format!("connected ({kind})")
                    } else {
                        "offline".into()
                    });
                }
                StateValue::Text(if self.network_connected {
                    format!("connected ({})", self.network_type)
                } else {
                    "offline".into()
                })
            }
            ("filesystem", "exists") => StateValue::Bool(self.fs_exists(arg)),
            ("filesystem", "readFile") => match self.fs_read(arg) {
                Ok(text) => StateValue::Text(text),
                Err(e) => StateValue::Text(e),
            },
            ("filesystem", "listDir") => match self.fs_list_dir(arg) {
                Ok(items) => StateValue::Text(items.join(", ")),
                Err(e) => StateValue::Text(e),
            },
            ("secureStorage" | "keystore" | "keychain", "get") => match self.secure_get(arg) {
                Ok(Some(secret)) => StateValue::Text(secret),
                Ok(None) => StateValue::Null,
                Err(e) => StateValue::Text(e),
            },
            ("secureStorage" | "keystore" | "keychain", "has") => {
                StateValue::Bool(self.secure_has(arg))
            }
            ("haptics" | "vibration", _) => StateValue::Bool(caps.available),
            _ if !arg.is_empty() && !self.last_result.is_empty() => {
                StateValue::Text(self.last_result.clone())
            }
            _ if !self.last_result.is_empty() => StateValue::Text(self.last_result.clone()),
            _ => StateValue::Bool(caps.available),
        }
    }

    pub fn call_module(
        &mut self,
        os: &OsInfo,
        module: &str,
        method: &str,
        arg: &str,
    ) -> StateValue {
        let caps = self.method_capabilities(os, module, method);
        if method == "isAvailable" {
            return StateValue::Bool(if arg.is_empty() {
                self.module_capabilities(os, module).available
            } else {
                self.method_capabilities(os, module, arg).available
            });
        }
        if method == "getCapabilities" {
            return self.query_module(os, module, method, arg);
        }
        if matches!(method, "checkPermission" | "checkPermissions") {
            return StateValue::Text(caps.permission_status.as_str().to_string());
        }
        if matches!(method, "requestPermission" | "requestPermissions") {
            let mod_caps = self.module_capabilities(os, module);
            if !mod_caps.supported || !mod_caps.implemented {
                self.last_error = Some(format!(
                    "UNAVAILABLE: native.{module} is not implemented on {}",
                    mod_caps.platform
                ));
                return StateValue::Text("unavailable".into());
            }
            self.enqueue("permissions", "request", module, None);
            return StateValue::Text(mod_caps.permission_status.as_str().to_string());
        }
        if method == "cancel" && (module != "vibration" || !arg.trim().is_empty()) {
            let trimmed = arg.trim();
            let req_id = trimmed
                .parse::<u64>()
                .ok()
                .or_else(|| {
                    trimmed
                        .strip_prefix("pn_req_")
                        .and_then(|n| n.parse::<u64>().ok())
                })
                .unwrap_or(0);
            return StateValue::Bool(req_id != 0 && self.cancel_async(req_id));
        }
        if !caps.implemented {
            let err = format!(
                "UNSUPPORTED: native.{module}.{method} is not yet implemented on {}",
                caps.platform
            );
            self.last_status = "unimplemented".into();
            self.last_error = Some(err.clone());
            return StateValue::Text(err);
        }

        match (module, method) {
            ("flashlight", "turnOn") => {
                self.flashlight_on = true;
                self.last_status = "flashlight:on".into();
                self.enqueue(module, method, arg, None);
                StateValue::Bool(true)
            }
            ("flashlight", "turnOff") => {
                self.flashlight_on = false;
                self.last_status = "flashlight:off".into();
                self.enqueue(module, method, arg, None);
                StateValue::Bool(false)
            }
            ("flashlight", "toggle") => {
                self.flashlight_on = !self.flashlight_on;
                self.last_status = if self.flashlight_on {
                    "flashlight:on".into()
                } else {
                    "flashlight:off".into()
                };
                self.enqueue(
                    module,
                    method,
                    if self.flashlight_on { "on" } else { "off" },
                    None,
                );
                StateValue::Bool(self.flashlight_on)
            }
            ("flashlight", "isOn") => StateValue::Bool(self.flashlight_on),
            ("clipboard", "write") => {
                self.clipboard_text = arg.to_string();
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    let _ = win32::clipboard_write(arg);
                }
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    let _ = macos::clipboard_write(arg);
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    let _ = linux::clipboard_write(arg);
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(true)
            }
            ("clipboard", "read") => {
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    if let Some(txt) = win32::clipboard_read() {
                        self.clipboard_text = txt;
                    }
                }
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    if let Some(txt) = macos::clipboard_read() {
                        self.clipboard_text = txt;
                    }
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    if let Some(txt) = linux::clipboard_read() {
                        self.clipboard_text = txt;
                    }
                }
                self.enqueue(module, method, arg, None);
                StateValue::Text(self.clipboard_text.clone())
            }
            ("battery", "getInfo") => {
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    if let Some((pct, charging)) = win32::battery_status() {
                        self.battery_level = pct;
                        self.battery_charging = charging;
                    }
                }
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    if let Some((pct, charging)) = macos::battery_status() {
                        self.battery_level = pct;
                        self.battery_charging = charging;
                    }
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    if let Some((pct, charging)) = linux::battery_status() {
                        self.battery_level = pct;
                        self.battery_charging = charging;
                    }
                }
                self.enqueue(module, method, arg, None);
                StateValue::Text(format!(
                    "{}% ({})",
                    (self.battery_level * 100.0).round() as i64,
                    if self.battery_charging {
                        "charging"
                    } else {
                        "battery"
                    }
                ))
            }
            ("device" | "deviceInfo", "getInfo") => StateValue::Text(format!(
                "{} {} ({})",
                os.device_manufacturer, os.device_model, os.os_version
            )),
            ("network", "getStatus") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    let (connected, kind) = macos::network_status();
                    self.network_connected = connected;
                    self.network_type = kind;
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    let (connected, kind) = linux::network_status();
                    self.network_connected = connected;
                    self.network_type = kind;
                }
                StateValue::Text(if self.network_connected {
                    format!("connected ({})", self.network_type)
                } else {
                    "offline".into()
                })
            }
            ("haptics", "impact" | "notification" | "selectionChanged")
            | ("vibration", "vibrate" | "pattern" | "cancel") => {
                self.enqueue(module, method, arg, None);
                self.last_status = format!("{module}.{method}");
                StateValue::Bool(true)
            }
            ("filesystem", "writeFile") => {
                let (rel, content) = parse_kv_args(arg);
                match self.fs_write(&rel, &content) {
                    Ok(()) => {
                        self.last_status = format!("filesystem.writeFile:{rel}");
                        self.last_error = None;
                        self.enqueue(module, method, arg, None);
                        StateValue::Bool(true)
                    }
                    Err(e) => {
                        self.last_status = "filesystem:error".into();
                        self.last_error = Some(e);
                        StateValue::Bool(false)
                    }
                }
            }
            ("filesystem", "readFile") => match self.fs_read(arg) {
                Ok(text) => {
                    self.last_result = text.clone();
                    self.last_error = None;
                    StateValue::Text(text)
                }
                Err(e) => {
                    self.last_error = Some(e.clone());
                    StateValue::Text(e)
                }
            },
            ("filesystem", "deleteFile") => match self.fs_delete(arg) {
                Ok(()) => {
                    self.last_status = format!("filesystem.deleteFile:{arg}");
                    self.last_error = None;
                    StateValue::Bool(true)
                }
                Err(e) => {
                    self.last_error = Some(e);
                    StateValue::Bool(false)
                }
            },
            ("filesystem", "exists") => StateValue::Bool(self.fs_exists(arg)),
            ("filesystem", "listDir") => match self.fs_list_dir(arg) {
                Ok(items) => {
                    let joined = items.join(", ");
                    self.last_result = joined.clone();
                    self.last_error = None;
                    StateValue::Text(joined)
                }
                Err(e) => {
                    self.last_error = Some(e.clone());
                    StateValue::Text(e)
                }
            },
            ("toast", "show") => {
                self.last_status = arg.to_string();
                self.enqueue(module, method, arg, None);
                StateValue::Bool(true)
            }
            ("dialog", "alert") => {
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows && !arg.is_empty() {
                    win32::alert("PingNative", arg);
                }
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS && !arg.is_empty() {
                    macos::alert("PingNative", arg);
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux && !arg.is_empty() {
                    linux::alert("PingNative", arg);
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(true)
            }
            (
                "filePicker",
                "pickFile" | "pickSaveFile" | "pickMultiple" | "pickDirectory" | "pick",
            ) => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    let mode = match method {
                        "pickSaveFile" => 1,
                        "pickMultiple" => 2,
                        "pickDirectory" => 3,
                        _ => 0,
                    };
                    if let Some(picked) = macos::pick_files(mode) {
                        self.last_result = picked.clone();
                        return StateValue::Text(picked);
                    }
                    return StateValue::Null;
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    let mode = match method {
                        "pickSaveFile" => 1,
                        "pickMultiple" => 2,
                        "pickDirectory" => 3,
                        _ => 0,
                    };
                    if let Some(picked) = linux::pick_files(mode) {
                        self.last_result = picked.clone();
                        return StateValue::Text(picked);
                    }
                    return StateValue::Null;
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    let mode = match method {
                        "pickSaveFile" => 1,
                        "pickMultiple" => 2,
                        "pickDirectory" => 3,
                        _ => 0,
                    };
                    if let Some(picked) = win32::pick_files(mode) {
                        self.last_result = picked.clone();
                        return StateValue::Text(picked);
                    }
                    return StateValue::Null;
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("permissions", "check") => {
                let target_mod = arg.trim();
                if target_mod.is_empty() {
                    StateValue::Text("unavailable".into())
                } else {
                    StateValue::Text(
                        self.module_capabilities(os, target_mod)
                            .permission_status
                            .as_str()
                            .to_string(),
                    )
                }
            }
            ("share", "canShare") => StateValue::Bool(caps.available),
            ("share", "share") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    let (text, url) = parse_kv_args(arg);
                    let share_text = if text.is_empty() { arg } else { text.as_str() };
                    return match macos::share(share_text, &url) {
                        Ok(()) => StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e);
                            StateValue::Bool(false)
                        }
                    };
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    let (text, url) = parse_kv_args(arg);
                    let target = if !url.is_empty() {
                        url.as_str()
                    } else {
                        text.as_str()
                    };
                    return match linux::share(if target.is_empty() { arg } else { target }) {
                        Ok(()) => StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e);
                            StateValue::Bool(false)
                        }
                    };
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("biometrics" | "touchID" | "faceID", "getBiometryType") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    let ty = macos::biometrics_type();
                    self.last_result = ty.clone();
                    return StateValue::Text(ty);
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    let ty = win32::biometrics_type();
                    self.last_result = ty.clone();
                    return StateValue::Text(ty);
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    let ty = if linux::biometrics_available() {
                        "fingerprint"
                    } else {
                        "none"
                    };
                    self.last_result = ty.into();
                    return StateValue::Text(ty.into());
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("biometrics" | "touchID" | "faceID", "authenticate") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    return match macos::biometrics_authenticate(arg) {
                        Ok(()) => {
                            self.last_error = None;
                            StateValue::Bool(true)
                        }
                        Err(e) => {
                            self.last_error = Some(e);
                            StateValue::Bool(false)
                        }
                    };
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    return match win32::biometrics_authenticate(arg) {
                        Ok(()) => StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e);
                            StateValue::Bool(false)
                        }
                    };
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    return match linux::biometrics_authenticate() {
                        Ok(()) => StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e);
                            StateValue::Bool(false)
                        }
                    };
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("camera", "hasFlash") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    return StateValue::Bool(macos::camera_has_flash());
                }
                StateValue::Bool(false)
            }
            ("camera", "capture") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    return match macos::camera_capture(arg) {
                        Ok(json) => {
                            self.last_result = json.clone();
                            self.last_error = None;
                            StateValue::Text(json)
                        }
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    let probe_note = linux::camera_probe().err().unwrap_or_default();
                    let err = if probe_note.is_empty() {
                        "UNSUPPORTED: Linux V4L2 camera capture is not implemented (device probe only)".to_string()
                    } else {
                        probe_note
                    };
                    self.last_error = Some(err.clone());
                    return StateValue::Text(err);
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("microphone" | "audioRecorder", "record") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    return match macos::audio_record_start(arg) {
                        Ok(()) => {
                            self.last_error = None;
                            StateValue::Bool(true)
                        }
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    return match win32::audio_record_start(arg) {
                        Ok(()) => StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    return match linux::audio_record_start(arg) {
                        Ok(()) => StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("microphone" | "audioRecorder", "stop") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    return match macos::audio_record_stop() {
                        Ok(json) => {
                            self.last_result = json.clone();
                            self.last_error = None;
                            StateValue::Text(json)
                        }
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    return match win32::audio_record_stop() {
                        Ok(json) => {
                            self.last_result = json.clone();
                            StateValue::Text(json)
                        }
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    return match linux::audio_record_stop() {
                        Ok(json) => {
                            self.last_result = json.clone();
                            StateValue::Text(json)
                        }
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("audioPlayer", "play" | "pause" | "stop" | "seek" | "setVolume") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    return match method {
                        "play" => match macos::audio_play(arg, 1.0) {
                            Ok(()) => StateValue::Bool(true),
                            Err(e) => {
                                self.last_error = Some(e.clone());
                                StateValue::Text(e)
                            }
                        },
                        "pause" => StateValue::Bool(macos::audio_pause()),
                        "stop" => StateValue::Bool(macos::audio_stop()),
                        "seek" => {
                            let secs = arg.trim().parse::<f64>().unwrap_or(0.0);
                            StateValue::Bool(macos::audio_seek(secs))
                        }
                        "setVolume" => {
                            let vol = arg.trim().parse::<f64>().unwrap_or(1.0);
                            StateValue::Bool(macos::audio_set_volume(vol))
                        }
                        _ => StateValue::Bool(false),
                    };
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    return match method {
                        "play" => match win32::audio_play(arg) {
                            Ok(()) => StateValue::Bool(true),
                            Err(e) => {
                                self.last_error = Some(e.clone());
                                StateValue::Text(e)
                            }
                        },
                        "pause" => StateValue::Bool(win32::audio_pause()),
                        "stop" => StateValue::Bool(win32::audio_stop()),
                        "seek" => StateValue::Bool(win32::audio_seek(
                            arg.trim().parse::<f64>().unwrap_or(0.0),
                        )),
                        "setVolume" => StateValue::Bool(win32::audio_set_volume(
                            arg.trim().parse::<f64>().unwrap_or(1.0),
                        )),
                        _ => StateValue::Bool(false),
                    };
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    return match method {
                        "play" => match linux::audio_play(arg) {
                            Ok(()) => StateValue::Bool(true),
                            Err(e) => {
                                self.last_error = Some(e.clone());
                                StateValue::Text(e)
                            }
                        },
                        "stop" => StateValue::Bool(linux::audio_stop()),
                        _ => StateValue::Bool(false),
                    };
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("geolocation", "getCurrentPosition") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    let timeout_ms = arg.trim().parse::<u64>().unwrap_or(5000);
                    return match macos::geolocation_current(timeout_ms) {
                        Ok(json) => {
                            self.last_result = json.clone();
                            self.last_error = None;
                            StateValue::Text(json)
                        }
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("bluetooth" | "bluetoothLE", "isEnabled") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    return StateValue::Bool(macos::ble_is_enabled());
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    return StateValue::Bool(win32::bluetooth_is_enabled());
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    return StateValue::Bool(linux::bluez_is_enabled());
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(false)
            }
            ("bluetooth" | "bluetoothLE", "scan") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    let timeout_ms = arg.trim().parse::<u64>().unwrap_or(1500);
                    return match macos::ble_scan(timeout_ms) {
                        Ok(json) => {
                            self.last_result = json.clone();
                            self.last_error = None;
                            StateValue::Text(json)
                        }
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    return match win32::bluetooth_scan() {
                        Ok(json) => {
                            self.last_result = json.clone();
                            StateValue::Text(json)
                        }
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    return match linux::bluez_scan() {
                        Ok(json) => {
                            self.last_result = json.clone();
                            StateValue::Text(json)
                        }
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("contacts", "getAll") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    return match macos::contacts_get_all() {
                        Ok(json) => {
                            self.last_result = json.clone();
                            self.last_error = None;
                            StateValue::Text(json)
                        }
                        Err(e) => {
                            self.last_error = Some(e.clone());
                            StateValue::Text(e)
                        }
                    };
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("backgroundTask", "register") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    return match macos::background_begin(arg) {
                        Ok(()) => StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e);
                            StateValue::Bool(false)
                        }
                    };
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    return match win32::background_begin(arg) {
                        Ok(()) => StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e);
                            StateValue::Bool(false)
                        }
                    };
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    return match linux::background_begin(arg) {
                        Ok(()) => StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e);
                            StateValue::Bool(false)
                        }
                    };
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("backgroundTask", "finish") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    return StateValue::Bool(macos::background_end(arg));
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    return StateValue::Bool(win32::background_end(arg));
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    return StateValue::Bool(linux::background_end(arg));
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("notifications" | "localNotifications", "schedule" | "register") => {
                #[cfg(target_os = "macos")]
                if os.target == CompileTarget::MacOS {
                    let (title, body) = parse_kv_args(arg);
                    let title = if title.is_empty() {
                        "PingNative".to_string()
                    } else {
                        title
                    };
                    match macos::notify(&title, &body) {
                        Ok(()) => return StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e);
                            return StateValue::Bool(false);
                        }
                    }
                }
                #[cfg(target_os = "linux")]
                if os.target == CompileTarget::Linux {
                    let (title, body) = parse_kv_args(arg);
                    let title = if title.is_empty() {
                        "PingNative".to_string()
                    } else {
                        title
                    };
                    match linux::notify(&title, &body) {
                        Ok(()) => return StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e);
                            return StateValue::Bool(false);
                        }
                    }
                }
                #[cfg(target_os = "windows")]
                if os.target == CompileTarget::Windows {
                    let (title, body) = parse_kv_args(arg);
                    let title = if title.is_empty() {
                        "PingNative".to_string()
                    } else {
                        title
                    };
                    return match win32::notify(&title, &body) {
                        Ok(()) => StateValue::Bool(true),
                        Err(e) => {
                            self.last_error = Some(e);
                            StateValue::Bool(false)
                        }
                    };
                }
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
            ("secureStorage" | "keystore" | "keychain", "set") => {
                let (key, val) = parse_kv_args(arg);
                match self.secure_set(&key, &val) {
                    Ok(()) => {
                        self.last_status = format!("{module}.set:{key}");
                        self.last_error = None;
                        StateValue::Bool(true)
                    }
                    Err(e) => {
                        self.last_status = format!("{module}:error");
                        self.last_error = Some(e);
                        StateValue::Bool(false)
                    }
                }
            }
            ("secureStorage" | "keystore" | "keychain", "get") => match self.secure_get(arg) {
                Ok(Some(secret)) => {
                    self.last_result = secret.clone();
                    self.last_error = None;
                    StateValue::Text(secret)
                }
                Ok(None) => {
                    self.last_error = None;
                    StateValue::Null
                }
                Err(e) => {
                    self.last_status = format!("{module}:error");
                    self.last_error = Some(e.clone());
                    StateValue::Text(e)
                }
            },
            ("secureStorage" | "keystore" | "keychain", "remove") => {
                match self.secure_remove(arg) {
                    Ok(()) => {
                        self.last_error = None;
                        StateValue::Bool(true)
                    }
                    Err(e) => {
                        self.last_error = Some(e);
                        StateValue::Bool(false)
                    }
                }
            }
            ("secureStorage" | "keystore" | "keychain", "clear") => match self.secure_clear() {
                Ok(()) => {
                    self.last_error = None;
                    StateValue::Bool(true)
                }
                Err(e) => {
                    self.last_error = Some(e);
                    StateValue::Bool(false)
                }
            },
            ("secureStorage" | "keystore" | "keychain", "has") => {
                StateValue::Bool(self.secure_has(arg))
            }
            _ => {
                self.last_status = format!("{module}.{method}");
                self.enqueue(module, method, arg, None);
                StateValue::Bool(caps.available)
            }
        }
    }

    fn resolve_fs_path(&self, rel: &str) -> Result<PathBuf, String> {
        let root = self
            .files_root
            .as_ref()
            .ok_or_else(|| "UNAVAILABLE: native.filesystem app directory is not set".to_string())?;
        std::fs::create_dir_all(root)
            .map_err(|e| format!("HARDWARE_ERROR: Failed initializing app files directory: {e}"))?;
        let root_canon = std::fs::canonicalize(root)
            .map_err(|e| format!("HARDWARE_ERROR: Failed resolving app files root: {e}"))?;

        let trimmed = rel.trim();
        let candidate = Path::new(trimmed);
        let mut cur = root.clone();
        for comp in candidate.components() {
            match comp {
                Component::Normal(p) => {
                    cur.push(p);
                    if let Ok(meta) = std::fs::symlink_metadata(&cur) {
                        if meta.file_type().is_symlink() {
                            let link_canon = std::fs::canonicalize(&cur).map_err(|_| {
                                "INVALID_ARGUMENT: Symlink inside app files dir could not be resolved safely"
                                    .to_string()
                            })?;
                            if !link_canon.starts_with(&root_canon) {
                                return Err(
                                    "INVALID_ARGUMENT: Symlink escape outside app files directory"
                                        .into(),
                                );
                            }
                        }
                    }
                }
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(
                        "INVALID_ARGUMENT: Path must stay inside app files directory".into(),
                    )
                }
            }
        }
        // Verify deepest existing ancestor is also strictly inside `root_canon`.
        let mut check = cur.as_path();
        while !check.exists() {
            let Some(parent) = check.parent() else {
                break;
            };
            check = parent;
        }
        if check.exists() {
            let check_canon = std::fs::canonicalize(check)
                .map_err(|e| format!("HARDWARE_ERROR: Failed canonicalizing path: {e}"))?;
            if !check_canon.starts_with(&root_canon) {
                return Err("INVALID_ARGUMENT: Resolved path escapes app files directory".into());
            }
        }
        Ok(cur)
    }

    pub fn fs_write(&self, rel: &str, content: &str) -> Result<(), String> {
        let target = self.resolve_fs_path(rel)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("HARDWARE_ERROR: Failed creating directory: {e}"))?;
        }
        std::fs::write(&target, content)
            .map_err(|e| format!("HARDWARE_ERROR: Failed writing file: {e}"))
    }

    pub fn fs_read(&self, rel: &str) -> Result<String, String> {
        let target = self.resolve_fs_path(rel)?;
        std::fs::read_to_string(&target)
            .map_err(|e| format!("HARDWARE_ERROR: Failed reading file: {e}"))
    }

    pub fn fs_delete(&self, rel: &str) -> Result<(), String> {
        let target = self.resolve_fs_path(rel)?;
        if target.is_dir() {
            std::fs::remove_dir_all(&target)
        } else {
            std::fs::remove_file(&target)
        }
        .map_err(|e| format!("HARDWARE_ERROR: Failed deleting file: {e}"))
    }

    pub fn fs_exists(&self, rel: &str) -> bool {
        self.resolve_fs_path(rel)
            .map(|p| p.exists())
            .unwrap_or(false)
    }

    pub fn fs_list_dir(&self, rel: &str) -> Result<Vec<String>, String> {
        let target = if rel.trim().is_empty() {
            self.files_root.clone().ok_or_else(|| {
                "UNAVAILABLE: native.filesystem app directory is not set".to_string()
            })?
        } else {
            self.resolve_fs_path(rel)?
        };
        if !target.exists() {
            return Ok(Vec::new());
        }
        let mut names = Vec::new();
        let entries = std::fs::read_dir(&target)
            .map_err(|e| format!("HARDWARE_ERROR: Failed reading directory: {e}"))?;
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                names.push(name.to_string());
            }
        }
        names.sort();
        Ok(names)
    }

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    fn resolve_secure_dir(&self) -> Result<PathBuf, String> {
        if let Some(dir) = &self.secure_root {
            return Ok(dir.clone());
        }
        if let Some(files) = &self.files_root {
            if let Some(parent) = files.parent() {
                return Ok(parent.join("secure"));
            }
        }
        Err("UNAVAILABLE: Encrypted secure storage directory is not initialized (refusing plaintext fallback)".into())
    }

    #[cfg(target_os = "windows")]
    fn secure_entry_path(&self, key: &str) -> Result<PathBuf, String> {
        let dir = self.resolve_secure_dir()?;
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Err("INVALID_ARGUMENT: Secure storage key must not be empty".into());
        }
        let hex_name: String = trimmed
            .as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(dir.join(format!("{hex_name}.dpapi")))
    }

    #[cfg(target_os = "macos")]
    fn macos_keychain_service(&self) -> Result<String, String> {
        let dir = self.resolve_secure_dir()?;
        let bundle_id = macos::bundle_identifier();
        Ok(crate::security::derive_vault_service_id(
            bundle_id.as_deref(),
            &dir,
        ))
    }

    #[cfg(target_os = "linux")]
    fn linux_vault_service(&self) -> Result<String, String> {
        let dir = self.resolve_secure_dir()?;
        Ok(crate::security::derive_vault_service_id(None, &dir))
    }

    pub fn secure_set(&self, key: &str, value: &str) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            let service = self.macos_keychain_service()?;
            let trimmed = key.trim();
            if trimmed.is_empty() {
                return Err("INVALID_ARGUMENT: Secure storage key must not be empty".into());
            }
            macos::keychain_set(&service, trimmed, value.as_bytes())
        }
        #[cfg(target_os = "windows")]
        {
            let path = self.secure_entry_path(key)?;
            let cipher = win32::dpapi_protect(value.as_bytes())?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!("HARDWARE_ERROR: Failed creating secure vault dir: {e}")
                })?;
            }
            std::fs::write(&path, cipher)
                .map_err(|e| format!("HARDWARE_ERROR: Failed writing encrypted secret: {e}"))?;
            Ok(())
        }
        #[cfg(target_os = "linux")]
        {
            let service = self.linux_vault_service()?;
            let trimmed = key.trim();
            if trimmed.is_empty() {
                return Err("INVALID_ARGUMENT: Secure storage key must not be empty".into());
            }
            linux::secret_set(&service, trimmed, value)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            let _ = (key, value);
            Err("UNSUPPORTED: Direct Rust secure_set uses Android Keystore or Apple Keychain on mobile".into())
        }
    }

    pub fn secure_get(&self, key: &str) -> Result<Option<String>, String> {
        #[cfg(target_os = "macos")]
        {
            let service = self.macos_keychain_service()?;
            let trimmed = key.trim();
            if trimmed.is_empty() {
                return Err("INVALID_ARGUMENT: Secure storage key must not be empty".into());
            }
            let Some(plain) = macos::keychain_get(&service, trimmed)? else {
                return Ok(None);
            };
            let text = String::from_utf8(plain)
                .map_err(|_| "HARDWARE_ERROR: Decrypted secret is not valid UTF-8".to_string())?;
            Ok(Some(text))
        }
        #[cfg(target_os = "windows")]
        {
            let path = self.secure_entry_path(key)?;
            if !path.exists() {
                return Ok(None);
            }
            let cipher = std::fs::read(&path)
                .map_err(|e| format!("HARDWARE_ERROR: Failed reading encrypted secret: {e}"))?;
            let plain = win32::dpapi_unprotect(&cipher)?;
            let text = String::from_utf8(plain)
                .map_err(|_| "HARDWARE_ERROR: Decrypted secret is not valid UTF-8".to_string())?;
            Ok(Some(text))
        }
        #[cfg(target_os = "linux")]
        {
            let service = self.linux_vault_service()?;
            let trimmed = key.trim();
            if trimmed.is_empty() {
                return Err("INVALID_ARGUMENT: Secure storage key must not be empty".into());
            }
            linux::secret_get(&service, trimmed)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            let _ = key;
            Err("UNSUPPORTED: Direct Rust secure_get uses Android Keystore or Apple Keychain on mobile".into())
        }
    }

    pub fn secure_has(&self, key: &str) -> bool {
        #[cfg(target_os = "macos")]
        {
            let Ok(service) = self.macos_keychain_service() else {
                return false;
            };
            macos::keychain_has(&service, key.trim())
        }
        #[cfg(target_os = "linux")]
        {
            let Ok(service) = self.linux_vault_service() else {
                return false;
            };
            matches!(linux::secret_get(&service, key.trim()), Ok(Some(_)))
        }
        #[cfg(target_os = "windows")]
        {
            self.secure_entry_path(key)
                .map(|p| p.exists())
                .unwrap_or(false)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            let _ = key;
            false
        }
    }

    pub fn secure_remove(&self, key: &str) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            let service = self.macos_keychain_service()?;
            macos::keychain_remove(&service, key.trim())
        }
        #[cfg(target_os = "linux")]
        {
            let service = self.linux_vault_service()?;
            linux::secret_remove(&service, key.trim())
        }
        #[cfg(target_os = "windows")]
        {
            let path = self.secure_entry_path(key)?;
            if path.exists() {
                std::fs::remove_file(&path)
                    .map_err(|e| format!("HARDWARE_ERROR: Failed removing secure entry: {e}"))?;
            }
            Ok(())
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            let _ = key;
            Err("UNSUPPORTED: Direct Rust secure_remove uses Android Keystore or Apple Keychain on mobile".into())
        }
    }

    pub fn secure_clear(&self) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            let service = self.macos_keychain_service()?;
            macos::keychain_clear(&service)
        }
        #[cfg(target_os = "linux")]
        {
            let service = self.linux_vault_service()?;
            linux::secret_clear_service(&service)
        }
        #[cfg(target_os = "windows")]
        {
            let dir = self.resolve_secure_dir()?;
            if dir.exists() {
                std::fs::remove_dir_all(&dir)
                    .map_err(|e| format!("HARDWARE_ERROR: Failed clearing secure storage: {e}"))?;
            }
            Ok(())
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            Err("UNSUPPORTED: Direct Rust secure_clear uses Android Keystore or Apple Keychain on mobile".into())
        }
    }
}

/// Returns whether PingNative has a real runtime implementation for `module` on `target`
/// (as opposed to a planned declaration or settings-only stub).
pub fn is_module_implemented(target: CompileTarget, module: &str) -> bool {
    match target {
        CompileTarget::Android => matches!(
            module,
            "device"
                | "deviceInfo"
                | "battery"
                | "network"
                | "clipboard"
                | "toast"
                | "dialog"
                | "haptics"
                | "vibration"
                | "flashlight"
                | "share"
                | "phone"
                | "sms"
                | "email"
                | "maps"
                | "deepLinks"
                | "app"
                | "permissions"
                | "camera"
                | "videoRecorder"
                | "microphone"
                | "audioRecorder"
                | "audioPlayer"
                | "geolocation"
                | "bluetooth"
                | "bluetoothLE"
                | "biometrics"
                | "fingerprint"
                | "contacts"
                | "filePicker"
                | "notifications"
                | "localNotifications"
                | "backgroundTask"
                | "accelerometer"
                | "gyroscope"
                | "magnetometer"
                | "barometer"
                | "proximity"
                | "ambientLight"
                | "motion"
                | "orientation"
                | "filesystem"
                | "localStorage"
                | "preferences"
                | "cache"
                | "fetch"
                | "webview"
                | "secureStorage"
                | "keystore"
        ),
        CompileTarget::Ios => matches!(
            module,
            "device"
                | "deviceInfo"
                | "battery"
                | "network"
                | "clipboard"
                | "toast"
                | "dialog"
                | "haptics"
                | "vibration"
                | "flashlight"
                | "share"
                | "deepLinks"
                | "phone"
                | "app"
                | "badge"
                | "notifications"
                | "localNotifications"
                | "biometrics"
                | "faceID"
                | "touchID"
                | "filePicker"
                | "camera"
                | "microphone"
                | "audioRecorder"
                | "audioPlayer"
                | "geolocation"
                | "bluetoothLE"
                | "contacts"
                | "backgroundTask"
                | "permissions"
                | "filesystem"
                | "localStorage"
                | "preferences"
                | "cache"
                | "fetch"
                | "webview"
                | "secureStorage"
                | "keychain"
        ),
        // Desktop preview on Windows wires real clipboard, battery, device info, dialog.alert,
        // sandboxed filesystem, DPAPI secureStorage, WinHTTP fetch, Win32 filePicker/audio/mic/BT/biometrics/notifications/backgroundTask;
        // MessageBeep/status-bar toast are NOT full haptics/toast, and network/camera/geolocation remain unimplemented on Win32.
        CompileTarget::Windows => matches!(
            module,
            "device"
                | "deviceInfo"
                | "battery"
                | "clipboard"
                | "dialog"
                | "filePicker"
                | "microphone"
                | "audioRecorder"
                | "audioPlayer"
                | "bluetooth"
                | "biometrics"
                | "backgroundTask"
                | "permissions"
                | "filesystem"
                | "localStorage"
                | "preferences"
                | "cache"
                | "fetch"
                | "webview"
                | "secureStorage"
        ),
        CompileTarget::Web => matches!(
            module,
            "camera"
                | "microphone"
                | "photoLibrary"
                | "videoRecorder"
                | "audioRecorder"
                | "audioPlayer"
                | "mediaSession"
                | "screenRecorder"
                | "bluetooth"
                | "bluetoothLE"
                | "network"
                | "nfc"
                | "usb"
                | "geolocation"
                | "compass"
                | "maps"
                | "accelerometer"
                | "gyroscope"
                | "motion"
                | "orientation"
                | "filesystem"
                | "localStorage"
                | "preferences"
                | "cache"
                | "filePicker"
                | "fileDownloader"
                | "fileUploader"
                | "device"
                | "deviceInfo"
                | "battery"
                | "memory"
                | "cpu"
                | "gpu"
                | "display"
                | "phone"
                | "sms"
                | "email"
                | "share"
                | "clipboard"
                | "deepLinks"
                | "notifications"
                | "localNotifications"
                | "badge"
                | "crypto"
                | "permissions"
                | "app"
                | "appLifecycle"
                | "statusBar"
                | "keyboard"
                | "haptics"
                | "vibration"
                | "screenOrientation"
                | "fullscreen"
                | "systemTheme"
                | "window"
                | "dialog"
                | "toast"
                | "printer"
                | "gamepad"
                | "speechRecognition"
                | "textToSpeech"
        ),
        CompileTarget::MacOS => matches!(
            module,
            "device"
                | "deviceInfo"
                | "battery"
                | "network"
                | "clipboard"
                | "dialog"
                | "filePicker"
                | "notifications"
                | "localNotifications"
                | "biometrics"
                | "touchID"
                | "camera"
                | "microphone"
                | "audioRecorder"
                | "audioPlayer"
                | "geolocation"
                | "bluetooth"
                | "bluetoothLE"
                | "contacts"
                | "share"
                | "backgroundTask"
                | "app"
                | "appLifecycle"
                | "permissions"
                | "filesystem"
                | "localStorage"
                | "preferences"
                | "cache"
                | "fetch"
                | "webview"
                | "secureStorage"
                | "keychain"
        ),
        CompileTarget::Linux => matches!(
            module,
            "device"
                | "deviceInfo"
                | "battery"
                | "network"
                | "clipboard"
                | "dialog"
                | "filePicker"
                | "notifications"
                | "localNotifications"
                | "microphone"
                | "audioRecorder"
                | "audioPlayer"
                | "bluetooth"
                | "bluetoothLE"
                | "biometrics"
                | "share"
                | "backgroundTask"
                | "app"
                | "appLifecycle"
                | "permissions"
                | "filesystem"
                | "localStorage"
                | "preferences"
                | "cache"
                | "fetch"
                | "webview"
                | "secureStorage"
                | "keystore"
        ),
    }
}

/// Returns whether PingNative has a real runtime implementation for a specific `module.method`.
pub fn is_method_implemented(target: CompileTarget, module: &str, method: &str) -> bool {
    if matches!(
        method,
        "isAvailable"
            | "getCapabilities"
            | "checkPermission"
            | "checkPermissions"
            | "requestPermission"
            | "requestPermissions"
    ) {
        return is_module_implemented(target, module);
    }
    if !is_module_implemented(target, module) {
        return false;
    }
    match (target, module, method) {
        (
            CompileTarget::Android
            | CompileTarget::Ios
            | CompileTarget::Windows
            | CompileTarget::MacOS
            | CompileTarget::Linux,
            "dialog",
            m,
        ) => m == "alert",
        (
            CompileTarget::Android
            | CompileTarget::Ios
            | CompileTarget::MacOS
            | CompileTarget::Linux,
            "network",
            m,
        ) => m == "getStatus",
        (
            CompileTarget::Android
            | CompileTarget::Ios
            | CompileTarget::Windows
            | CompileTarget::MacOS
            | CompileTarget::Linux,
            "filesystem",
            m,
        ) => {
            matches!(
                m,
                "readFile" | "writeFile" | "deleteFile" | "exists" | "listDir"
            )
        }
        (
            CompileTarget::Android
            | CompileTarget::Ios
            | CompileTarget::Windows
            | CompileTarget::MacOS
            | CompileTarget::Linux,
            "clipboard",
            m,
        ) => {
            matches!(m, "read" | "write")
        }
        (
            CompileTarget::Android
            | CompileTarget::Ios
            | CompileTarget::Windows
            | CompileTarget::MacOS
            | CompileTarget::Linux,
            "battery",
            m,
        ) => m == "getInfo",
        (
            CompileTarget::Android
            | CompileTarget::Ios
            | CompileTarget::Windows
            | CompileTarget::MacOS
            | CompileTarget::Linux,
            "device" | "deviceInfo",
            m,
        ) => m == "getInfo",
        (
            CompileTarget::MacOS
            | CompileTarget::Linux
            | CompileTarget::Android
            | CompileTarget::Windows,
            "filePicker",
            m,
        ) => {
            matches!(
                m,
                "pickFile" | "pickSaveFile" | "pickMultiple" | "pickDirectory" | "pick"
            )
        }
        (CompileTarget::Ios, "filePicker", m) => {
            matches!(m, "pickFile" | "pickMultiple" | "pickDirectory" | "pick")
        }
        (CompileTarget::MacOS | CompileTarget::Ios | CompileTarget::Android, "camera", m) => {
            matches!(m, "capture" | "hasFlash")
        }
        (CompileTarget::Android, "videoRecorder", m) => {
            matches!(m, "start" | "stop")
        }
        (
            CompileTarget::MacOS
            | CompileTarget::Ios
            | CompileTarget::Android
            | CompileTarget::Windows
            | CompileTarget::Linux,
            "microphone" | "audioRecorder",
            m,
        ) => {
            matches!(m, "record" | "stop")
        }
        (
            CompileTarget::MacOS
            | CompileTarget::Ios
            | CompileTarget::Android
            | CompileTarget::Windows,
            "audioPlayer",
            m,
        ) => {
            matches!(m, "play" | "pause" | "stop" | "seek" | "setVolume")
        }
        (CompileTarget::Linux, "audioPlayer", m) => {
            matches!(m, "play" | "stop")
        }
        (CompileTarget::MacOS | CompileTarget::Ios | CompileTarget::Android, "geolocation", m) => {
            matches!(m, "getCurrentPosition")
        }
        (
            CompileTarget::MacOS
            | CompileTarget::Ios
            | CompileTarget::Android
            | CompileTarget::Linux,
            "bluetoothLE",
            m,
        ) => {
            matches!(m, "isEnabled" | "scan")
        }
        (CompileTarget::MacOS | CompileTarget::Android | CompileTarget::Linux, "bluetooth", m) => {
            matches!(m, "isEnabled" | "scan")
        }
        (CompileTarget::Windows, "bluetooth", m) => m == "isEnabled",
        (
            CompileTarget::MacOS
            | CompileTarget::Ios
            | CompileTarget::Android
            | CompileTarget::Linux,
            "biometrics" | "faceID" | "touchID" | "fingerprint",
            m,
        ) => {
            matches!(m, "authenticate" | "getBiometryType")
        }
        (CompileTarget::Windows, "biometrics" | "faceID" | "touchID" | "fingerprint", m) => {
            m == "getBiometryType"
        }
        (CompileTarget::MacOS | CompileTarget::Ios | CompileTarget::Android, "contacts", m) => {
            m == "getAll"
        }
        (
            CompileTarget::MacOS
            | CompileTarget::Ios
            | CompileTarget::Android
            | CompileTarget::Linux,
            "share",
            m,
        ) => {
            matches!(m, "share" | "canShare")
        }
        (
            CompileTarget::MacOS
            | CompileTarget::Ios
            | CompileTarget::Android
            | CompileTarget::Windows
            | CompileTarget::Linux,
            "backgroundTask",
            m,
        ) => {
            matches!(m, "register" | "finish")
        }
        (
            CompileTarget::MacOS | CompileTarget::Ios | CompileTarget::Android,
            "notifications" | "localNotifications",
            m,
        ) => {
            matches!(m, "schedule" | "register" | "cancel")
        }
        (CompileTarget::Linux, "notifications" | "localNotifications", m) => {
            matches!(m, "schedule" | "register")
        }
        (
            CompileTarget::Android,
            "accelerometer" | "gyroscope" | "magnetometer" | "barometer" | "proximity"
            | "ambientLight" | "motion" | "orientation",
            m,
        ) => {
            matches!(m, "getCurrent")
        }
        (CompileTarget::Android | CompileTarget::Ios, "flashlight", m) => {
            matches!(m, "turnOn" | "turnOff" | "toggle" | "isOn")
        }
        (CompileTarget::Android | CompileTarget::Ios, "haptics", m) => {
            matches!(m, "impact" | "notification" | "selectionChanged")
        }
        (CompileTarget::Android | CompileTarget::Ios, "vibration", m) => {
            matches!(m, "vibrate" | "pattern" | "cancel")
        }
        (CompileTarget::Android | CompileTarget::Ios, "toast", m) => m == "show",
        (
            CompileTarget::Android
            | CompileTarget::Ios
            | CompileTarget::Windows
            | CompileTarget::MacOS
            | CompileTarget::Linux,
            "fetch",
            m,
        ) => {
            matches!(m, "request" | "get" | "post" | "json" | "text")
        }
        (
            CompileTarget::Android
            | CompileTarget::Ios
            | CompileTarget::Windows
            | CompileTarget::MacOS
            | CompileTarget::Linux,
            "secureStorage" | "keystore" | "keychain",
            m,
        ) => matches!(m, "get" | "set" | "remove" | "clear" | "has"),
        _ => true,
    }
}

/// Returns honest 6-platform support, implementation status, hardware default, and backend API.
pub fn get_module_capabilities(target: CompileTarget, module: &str) -> NativeCapabilities {
    use CompileTarget as T;
    use NativeSupportLevel as S;

    let platform = match target {
        T::Android => "android",
        T::Ios => "ios",
        T::Windows => "windows",
        T::MacOS => "macos",
        T::Linux => "linux",
        T::Web => "web",
    };

    let (support, backend_api) = match module {
        "camera" | "videoRecorder" => match target {
            T::Android => (S::Supported, "CameraX / Camera2"),
            T::Ios => (S::Supported, "AVFoundation"),
            T::Windows => (S::Supported, "Media Foundation"),
            T::MacOS => (S::Supported, "AVFoundation"),
            T::Linux => (S::Supported, "V4L2 / PipeWire"),
            T::Web => (S::Limited, "MediaDevices"),
        },
        "microphone" | "audioRecorder" | "audioPlayer" | "videoPlayer" => match target {
            T::Android => (S::Supported, "Android Media / AudioRecord"),
            T::Ios | T::MacOS => (S::Supported, "AVFoundation"),
            T::Windows => (S::Supported, "WASAPI / Media Foundation"),
            T::Linux => (S::Supported, "PipeWire / ALSA"),
            T::Web => (S::Limited, "Web Audio / MediaDevices"),
        },
        "bluetooth" => match target {
            T::Android => (S::Supported, "Android BluetoothAdapter"),
            T::Ios => (S::Limited, "ExternalAccessory / CoreBluetooth"),
            T::Windows => (S::Supported, "WinRT Bluetooth"),
            T::MacOS => (S::Supported, "IOBluetooth"),
            T::Linux => (S::Supported, "BlueZ / D-Bus"),
            T::Web => (S::Limited, "Web Bluetooth"),
        },
        "bluetoothLE" => match target {
            T::Android => (S::Supported, "BluetoothLeScanner / GATT"),
            T::Ios | T::MacOS => (S::Supported, "CoreBluetooth"),
            T::Windows => (S::Supported, "WinRT BluetoothLE"),
            T::Linux => (S::Supported, "BlueZ GATT / D-Bus"),
            T::Web => (S::Limited, "Web Bluetooth"),
        },
        "wifi" => match target {
            T::Android | T::Ios | T::MacOS => (S::Limited, "Platform Wi-Fi Manager"),
            T::Windows => (S::Supported, "Win32 WlanAPI"),
            T::Linux => (S::Supported, "NetworkManager / D-Bus"),
            T::Web => (S::Unavailable, "Unavailable"),
        },
        "nfc" => match target {
            T::Android => (S::Supported, "Android NfcAdapter"),
            T::Ios => (S::Limited, "CoreNFC"),
            T::Windows => (S::Limited, "WinRT Proximity"),
            T::Linux => (S::Limited, "neard / D-Bus"),
            T::MacOS => (S::Unavailable, "Unavailable"),
            T::Web => (S::Limited, "Web NFC"),
        },
        "usb" => match target {
            T::Android => (S::Supported, "Android UsbManager"),
            T::Ios => (S::Limited, "DriverKit / ExternalAccessory"),
            T::Windows => (S::Supported, "WinUSB / SetupAPI"),
            T::MacOS => (S::Supported, "IOKit USB"),
            T::Linux => (S::Supported, "libusb / udev"),
            T::Web => (S::Limited, "WebUSB"),
        },
        "geolocation" | "geofencing" | "compass" | "maps" => match target {
            T::Android => (S::Supported, "Android LocationManager / Fused"),
            T::Ios => (S::Supported, "CoreLocation"),
            T::Windows => (S::Limited, "WinRT Geolocator"),
            T::MacOS => (S::Limited, "CoreLocation"),
            T::Linux => (S::Limited, "GeoClue2 / D-Bus"),
            T::Web => (S::Limited, "Navigator Geolocation"),
        },
        "biometrics" | "fingerprint" => match target {
            T::Android => (S::Supported, "AndroidX BiometricPrompt"),
            T::Ios | T::MacOS => (S::Supported, "LocalAuthentication"),
            T::Windows => (S::Supported, "Windows Hello (WinRT)"),
            T::Linux => (S::Limited, "fprintd / D-Bus"),
            T::Web => (S::Limited, "WebAuthn"),
        },
        "secureStorage" | "keychain" | "keystore" => match target {
            T::Android => (
                S::Supported,
                "Android Keystore / EncryptedSharedPreferences",
            ),
            T::Ios | T::MacOS => (S::Supported, "Apple Keychain"),
            T::Windows => (S::Supported, "Windows DPAPI / PasswordVault"),
            T::Linux => (S::Supported, "Secret Service / D-Bus"),
            T::Web => (S::Unavailable, "Unavailable (Web lacks hardware keystore)"),
        },
        "faceID" | "touchID" | "applePay" | "carPlay" => match target {
            T::Ios => (S::Supported, "Apple Frameworks"),
            T::MacOS if matches!(module, "touchID" | "applePay") => {
                (S::Limited, "LocalAuthentication / PassKit")
            }
            _ => (S::Unavailable, "Unavailable"),
        },
        "googlePay" | "androidAuto" | "foregroundService" | "wifiDirect" | "hotspot" | "nearby" => {
            match target {
                T::Android => (S::Supported, "Android SDK"),
                _ => (S::Unavailable, "Unavailable"),
            }
        }
        "flashlight" => match target {
            T::Android => (S::Supported, "CameraManager Torch"),
            T::Ios => (S::Supported, "AVCaptureDevice Torch"),
            T::Windows | T::Linux => (S::Limited, "Hardware LampDevice / sysfs"),
            T::MacOS | T::Web => (S::Unavailable, "Unavailable"),
        },
        "haptics" | "vibration" => match target {
            T::Android => (S::Supported, "Vibrator / VibrationEffect"),
            T::Ios => (S::Supported, "CoreHaptics / UIKit"),
            T::Windows | T::MacOS | T::Linux => (S::Unavailable, "No hardware haptic actuator API"),
            T::Web => (S::Limited, "Navigator Vibrate"),
        },
        "accelerometer" | "gyroscope" | "magnetometer" | "barometer" | "proximity"
        | "ambientLight" | "motion" | "pedometer" | "orientation" => match target {
            T::Android => (S::Supported, "Android SensorManager"),
            T::Ios => (S::Supported, "CoreMotion"),
            T::Windows => (S::Limited, "WinRT Sensors"),
            T::MacOS => (S::Limited, "IOKit / CoreMotion"),
            T::Linux => (S::Limited, "IIO / iio-sensor-proxy"),
            T::Web => (S::Limited, "DeviceMotion / Orientation"),
        },
        "cpu" | "memory" | "gpu" | "display" | "battery" | "backgroundTask" | "screenRecorder"
        | "screenshot" | "multiWindow" | "externalDisplay" => match target {
            T::Windows => (S::Supported, "Win32 / WinRT / DXGI"),
            T::MacOS => (S::Supported, "AppKit / IOKit / CoreGraphics"),
            T::Linux => (S::Supported, "X11 / Wayland / sysfs / D-Bus"),
            T::Android | T::Ios => (S::Limited, "Platform Sandbox API"),
            T::Web => (S::Limited, "Browser API"),
        },
        "systemTray" | "mouse" => match target {
            T::Windows => (S::Supported, "Win32 Shell_NotifyIcon"),
            T::MacOS => (S::Supported, "AppKit NSStatusBar"),
            T::Linux => (S::Supported, "StatusNotifierItem / D-Bus"),
            T::Android | T::Ios | T::Web => (S::Unavailable, "Unavailable"),
        },
        "filesystem" | "localStorage" | "preferences" | "notifications" | "localNotifications"
        | "clipboard" | "printer" | "filePicker" | "dragAndDrop" | "keyboard" | "gamepad"
        | "device" | "deviceInfo" | "cache" | "crypto" | "permissions" | "app" | "appLifecycle"
        | "dialog" | "toast" | "network" | "systemTheme" | "deepLinks" | "fileDownloader"
        | "fileUploader" | "fullscreen" | "window" | "fetch" | "webview" => match target {
            T::Android => (
                S::Supported,
                "Android HttpURLConnection / External Browser / SDK",
            ),
            T::Ios => (
                S::Supported,
                "Apple URLSession / External Browser / Foundation",
            ),
            T::Windows => (S::Supported, "Win32 / External Browser / HTTP TCP Client"),
            T::MacOS => (S::Supported, "AppKit / External Browser / Foundation"),
            T::Linux => (S::Supported, "D-Bus / GTK / XDG External Browser"),
            T::Web => (S::Limited, "Browser Web APIs"),
        },
        "photoLibrary" | "mediaSession" | "screenCapture" | "contacts" | "phone" | "sms"
        | "email" | "pushNotifications" | "badge" | "share" | "statusBar" | "navigationBar"
        | "splashScreen" | "screenOrientation" | "brightness" | "safeArea" | "appReview"
        | "appUpdate" | "backgroundFetch" | "backgroundLocation" | "speechRecognition"
        | "textToSpeech" | "accessibility" | "inAppPurchase" | "calendar" | "reminders"
        | "alarms" | "widgets" | "shortcuts" | "thermalState" | "database" | "barcodeScanner"
        | "qrScanner" => match target {
            T::Android | T::Ios => (S::Supported, "Mobile Platform SDK"),
            T::Windows | T::MacOS | T::Linux => (S::Limited, "Desktop Adapter"),
            T::Web => (S::Limited, "Browser API"),
        },
        "ethernet" | "fileAssociation" => match target {
            T::Windows | T::MacOS | T::Linux => (S::Supported, "Desktop OS Adapter"),
            _ => (S::Unavailable, "Unavailable"),
        },
        _ => (S::Unavailable, "Unavailable"),
    };

    let supported = support != S::Unavailable;
    let implemented = supported && is_module_implemented(target, module);
    let hardware_available = supported;
    let available = supported && implemented && hardware_available;
    let permission_status = if available {
        PermissionState::Prompt
    } else {
        PermissionState::Unavailable
    };
    let limitations: &'static [&'static str] = if !supported {
        &["Not supported on this operating system target"]
    } else if !implemented {
        &["Native PingNative binding is not yet implemented on this target"]
    } else if support == S::Limited {
        &["Hardware or platform permissions may restrict execution"]
    } else {
        &[]
    };

    NativeCapabilities {
        module: "",
        method: None,
        platform,
        supported,
        implemented,
        hardware_available,
        available,
        support,
        permission_status,
        backend_api,
        limitations,
    }
}

/// Returns capability metadata scoped to a specific `module.method`.
pub fn get_method_capabilities(
    target: CompileTarget,
    module: &str,
    method: &str,
) -> NativeCapabilities {
    let mut caps = get_module_capabilities(target, module);
    caps.method = Some(method.to_string());
    caps.implemented = caps.supported && is_method_implemented(target, module, method);
    caps.available = caps.supported && caps.implemented && caps.hardware_available;
    if !caps.implemented && caps.supported {
        caps.limitations = &["This specific native method is not yet implemented on this target"];
    }
    caps
}

/// Returns `true` only when `module` is both supported on `target` AND has a real implementation.
pub fn is_module_available(target: CompileTarget, module: &str) -> bool {
    get_module_capabilities(target, module).available
}

/// Returns `true` when `module` can never run on `target` (unsupported OS or unimplemented binding)
/// so dead UI branches can be eliminated cleanly at compile time.
pub fn is_compile_time_unavailable(target: CompileTarget, module: &str) -> bool {
    let caps = get_module_capabilities(target, module);
    !caps.supported || !caps.implemented
}

/// Parsed HTTP/HTTPS request configuration supporting both legacy `"METHOD|url|body"`
/// and structured JSON `{"url":"...","method":"POST","headers":{...},"body":"...","timeoutMs":8000}`.
#[derive(Debug, Clone)]
pub struct HttpRequestSpec {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub timeout_ms: u64,
}

pub fn parse_http_request_arg(arg: &str) -> HttpRequestSpec {
    let trimmed = arg.trim();
    if trimmed.starts_with('{') {
        if let Ok(StateValue::Object(obj)) = crate::json::parse_json(trimmed) {
            let url = obj
                .get("url")
                .map(StateValue::display)
                .unwrap_or_default()
                .trim()
                .to_string();
            let method = obj
                .get("method")
                .map(StateValue::display)
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| "GET".to_string())
                .trim()
                .to_ascii_uppercase();
            let body = obj.get("body").map(StateValue::display).unwrap_or_default();
            let timeout_ms = obj
                .get("timeoutMs")
                .map(|v| v.as_i64().max(100) as u64)
                .unwrap_or(10_000);
            let mut headers = Vec::new();
            if let Some(StateValue::Object(hdrs)) = obj.get("headers") {
                for (k, v) in hdrs {
                    headers.push((k.clone(), v.display()));
                }
            }
            return HttpRequestSpec {
                method,
                url,
                headers,
                body,
                timeout_ms,
            };
        }
    }
    let parts: Vec<&str> = arg.splitn(3, '|').collect();
    let (method, url, body) = match parts.len() {
        3 => (
            parts[0].trim().to_ascii_uppercase(),
            parts[1].trim().to_string(),
            parts[2].to_string(),
        ),
        2 => (
            "POST".to_string(),
            parts[0].trim().to_string(),
            parts[1].to_string(),
        ),
        _ => ("GET".to_string(), trimmed.to_string(), String::new()),
    };
    HttpRequestSpec {
        method,
        url,
        headers: Vec::new(),
        body,
        timeout_ms: 10_000,
    }
}

/// Detailed HTTP response carrying status code, headers map, and body bytes (`axios` / `fetch`).
#[derive(Debug, Clone)]
pub struct HttpResponseDetails {
    pub status: u16,
    pub status_text: String,
    pub headers: std::collections::BTreeMap<String, StateValue>,
    pub body: Vec<u8>,
}

/// Executes an HTTP/HTTPS request and returns response UTF-8 text.
/// Uses WinHTTP (OS certificate store + TLS) for HTTPS on Windows and std TCP HTTP/1.1 for local/plain HTTP.
pub fn http_fetch_arg(arg: &str) -> Result<String, String> {
    let bytes = http_fetch_bytes(arg)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Executes an HTTP/HTTPS request and returns raw response bytes (rejects 4xx/5xx as Err).
pub fn http_fetch_bytes(arg: &str) -> Result<Vec<u8>, String> {
    let resp = http_fetch_detailed(arg)?;
    if resp.status >= 400 {
        let redacted =
            crate::security::redact_sensitive_for_log(String::from_utf8_lossy(&resp.body).trim());
        return Err(format!("HTTP {}: {redacted}", resp.status));
    }
    Ok(resp.body)
}

/// Executes an HTTP/HTTPS request and preserves full status, headers map, and body (even on 4xx/5xx).
pub fn http_fetch_detailed(arg: &str) -> Result<HttpResponseDetails, String> {
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;

    let spec = parse_http_request_arg(arg);
    if spec.url.trim().is_empty() {
        return Err("CANCELLED: Empty URL or aborted request".into());
    }
    let url = spec.url.as_str();
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(format!("INVALID_ARGUMENT: Invalid HTTP(S) URL `{url}`"));
    };

    let (host_port, path) = match rest.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (
            h,
            p.parse::<u16>()
                .map_err(|_| "INVALID_ARGUMENT: Invalid port".to_string())?,
        ),
        None => (host_port, if https { 443u16 } else { 80u16 }),
    };

    if https {
        #[cfg(target_os = "windows")]
        {
            return win32::winhttp_fetch_detailed(&spec, host, port, &path, true);
        }
        #[cfg(target_os = "macos")]
        {
            let _ = (host, port, path);
            let body = macos::urlsession_fetch(&spec)?;
            return Ok(HttpResponseDetails {
                status: 200,
                status_text: "OK".into(),
                headers: std::collections::BTreeMap::new(),
                body,
            });
        }
        #[cfg(target_os = "linux")]
        {
            let raw_req = build_raw_http_request(&spec, host_port, &path);
            let raw_resp = linux::https_exchange(host, port, raw_req.as_bytes(), spec.timeout_ms)?;
            return parse_raw_http_response_detailed(&raw_resp);
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            let _ = (&spec, host, port, path);
            return Err("UNSUPPORTED: Direct HTTPS fetch in core test runner uses platform URLSession/HttpURLConnection on mobile".into());
        }
    }

    let timeout = Duration::from_millis(spec.timeout_ms.max(100));
    let addrs: Vec<std::net::SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("HARDWARE_ERROR: DNS lookup failed for {host}: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("HARDWARE_ERROR: No address found for {host}"));
    }

    let mut stream = None;
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
    }
    let mut stream = stream.ok_or_else(|| {
        let err = last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "connection failed".to_string());
        format!("TIMEOUT: Connect to {host_port} failed: {err}")
    })?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let req = build_raw_http_request(&spec, host_port, &path);

    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("HARDWARE_ERROR: Write failed: {e}"))?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| {
        if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock {
            format!("TIMEOUT: Request timed out after {}ms", spec.timeout_ms)
        } else {
            format!("HARDWARE_ERROR: Read failed: {e}")
        }
    })?;

    parse_raw_http_response_detailed(&raw)
}

fn build_raw_http_request(spec: &HttpRequestSpec, host_port: &str, path: &str) -> String {
    let mut req = format!(
        "{} {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n",
        spec.method
    );
    let mut has_content_type = false;
    for (k, v) in &spec.headers {
        if k.eq_ignore_ascii_case("content-type") {
            has_content_type = true;
        }
        let clean_k = k.replace(['\r', '\n'], "");
        let clean_v = v.replace(['\r', '\n'], "");
        req.push_str(&format!("{clean_k}: {clean_v}\r\n"));
    }
    if !spec.body.is_empty() {
        if !has_content_type {
            req.push_str("Content-Type: application/json\r\n");
        }
        req.push_str(&format!("Content-Length: {}\r\n", spec.body.len()));
    }
    req.push_str("\r\n");
    if !spec.body.is_empty() {
        req.push_str(&spec.body);
    }
    req
}

fn parse_raw_http_response_detailed(raw: &[u8]) -> Result<HttpResponseDetails, String> {
    let split_pos = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|p| (p, p + 4))
        .or_else(|| {
            raw.windows(2)
                .position(|w| w == b"\n\n")
                .map(|p| (p, p + 2))
        })
        .ok_or_else(|| "HARDWARE_ERROR: Malformed HTTP response".to_string())?;

    let head = String::from_utf8_lossy(&raw[..split_pos.0]);
    let mut body = raw[split_pos.1..].to_vec();
    if head.lines().any(|l| {
        let low = l.to_ascii_lowercase();
        low.starts_with("transfer-encoding:") && low.contains("chunked")
    }) {
        body = decode_chunked_body(&body);
    }
    let mut lines = head.lines();
    let status_line = lines.next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(500);
    let status_text = status_line
        .split_whitespace()
        .skip(2)
        .collect::<Vec<_>>()
        .join(" ");
    let mut headers = std::collections::BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(
                k.trim().to_ascii_lowercase(),
                StateValue::Text(v.trim().to_string()),
            );
        }
    }
    Ok(HttpResponseDetails {
        status,
        status_text: if status_text.is_empty() {
            format!("HTTP {status}")
        } else {
            status_text
        },
        headers,
        body,
    })
}

#[cfg(test)]
fn parse_raw_http_response(raw: &[u8]) -> Result<Vec<u8>, String> {
    let resp = parse_raw_http_response_detailed(raw)?;
    if resp.status >= 400 {
        let redacted =
            crate::security::redact_sensitive_for_log(String::from_utf8_lossy(&resp.body).trim());
        return Err(format!("HTTP {}: {redacted}", resp.status));
    }
    Ok(resp.body)
}

fn decode_chunked_body(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < raw.len() {
        let Some(rel_end) = raw[i..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let len_hex = String::from_utf8_lossy(&raw[i..i + rel_end]);
        let size_str = len_hex.split(';').next().unwrap_or("").trim();
        let Ok(chunk_len) = usize::from_str_radix(size_str, 16) else {
            break;
        };
        i += rel_end + 2;
        if chunk_len == 0 || i + chunk_len > raw.len() {
            break;
        }
        out.extend_from_slice(&raw[i..i + chunk_len]);
        i += chunk_len;
        if raw.get(i..i + 2) == Some(b"\r\n") {
            i += 2;
        }
    }
    if out.is_empty() {
        raw.to_vec()
    } else {
        out
    }
}

/// Minimal dependency-free JSON string literal escaper.
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Minimal dependency-free JSON field lookup for flat JSON objects (`"key":"val"` or numbers/bools).
pub fn json_extract_field(json: &str, key: &str) -> String {
    let needle = format!("\"{key}\"");
    let Some(idx) = json.find(&needle) else {
        return String::new();
    };
    let rest = &json[idx + needle.len()..];
    let Some(colon) = rest.find(':') else {
        return String::new();
    };
    let val = rest[colon + 1..].trim_start();
    if let Some(after_q) = val.strip_prefix('"') {
        let mut out = String::new();
        let mut esc = false;
        for ch in after_q.chars() {
            if esc {
                out.push(ch);
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                break;
            } else {
                out.push(ch);
            }
        }
        out
    } else {
        val.split([',', '}', ']'])
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    }
}

#[cfg(target_os = "macos")]
pub mod macos {
    use std::collections::BTreeMap;
    use std::ffi::{CStr, CString};
    use std::os::raw::c_char;

    use super::HttpRequestSpec;
    use crate::StateValue;

    extern "C" {
        fn pn_macos_free_str(ptr: *mut c_char);
        fn pn_macos_free_bytes(ptr: *mut u8);
        fn pn_macos_keychain_set(
            service: *const c_char,
            account: *const c_char,
            data_ptr: *const u8,
            data_len: usize,
            err_out: *mut *mut c_char,
        ) -> i32;
        fn pn_macos_keychain_get(
            service: *const c_char,
            account: *const c_char,
            out_len: *mut usize,
            out_found: *mut i32,
            err_out: *mut *mut c_char,
        ) -> *mut u8;
        fn pn_macos_keychain_has(service: *const c_char, account: *const c_char) -> i32;
        fn pn_macos_keychain_remove(
            service: *const c_char,
            account: *const c_char,
            err_out: *mut *mut c_char,
        ) -> i32;
        fn pn_macos_keychain_clear(service: *const c_char, err_out: *mut *mut c_char) -> i32;
        fn pn_macos_urlsession_fetch(
            method: *const c_char,
            url: *const c_char,
            headers_json: *const c_char,
            body_ptr: *const u8,
            body_len: usize,
            timeout_ms: u64,
            out_status: *mut i32,
            out_len: *mut usize,
            err_out: *mut *mut c_char,
        ) -> *mut u8;
        fn pn_macos_clipboard_read() -> *mut c_char;
        fn pn_macos_clipboard_write(text: *const c_char) -> i32;
        fn pn_macos_alert(title: *const c_char, msg: *const c_char);
        fn pn_macos_pick_file(is_save: i32) -> *mut c_char;
        fn pn_macos_battery_status(out_pct: *mut f64, out_charging: *mut bool) -> i32;
        fn pn_macos_network_status(out_connected: *mut bool) -> *mut c_char;
        fn pn_macos_bundle_id() -> *mut c_char;
        fn pn_macos_os_version() -> *mut c_char;
        fn pn_macos_device_model() -> *mut c_char;
        fn pn_macos_notify(
            title: *const c_char,
            body: *const c_char,
            err_out: *mut *mut c_char,
        ) -> i32;
        fn pn_macos_pick_files(mode: i32) -> *mut c_char;
        fn pn_macos_share(
            text: *const c_char,
            url: *const c_char,
            err_out: *mut *mut c_char,
        ) -> i32;
        fn pn_macos_permission_status(perm: *const c_char) -> i32;
        fn pn_macos_biometrics_type() -> *mut c_char;
        fn pn_macos_biometrics_authenticate(
            reason: *const c_char,
            err_out: *mut *mut c_char,
        ) -> i32;
        fn pn_macos_camera_has_flash() -> i32;
        fn pn_macos_camera_capture(
            dest_path: *const c_char,
            err_out: *mut *mut c_char,
        ) -> *mut c_char;
        fn pn_macos_audio_record_start(path: *const c_char, err_out: *mut *mut c_char) -> i32;
        fn pn_macos_audio_record_stop(err_out: *mut *mut c_char) -> *mut c_char;
        fn pn_macos_audio_play(
            path_or_url: *const c_char,
            volume: f64,
            err_out: *mut *mut c_char,
        ) -> i32;
        fn pn_macos_audio_pause() -> i32;
        fn pn_macos_audio_stop() -> i32;
        fn pn_macos_audio_seek(seconds: f64) -> i32;
        fn pn_macos_audio_set_volume(volume: f64) -> i32;
        fn pn_macos_geolocation_current(timeout_ms: u64, err_out: *mut *mut c_char) -> *mut c_char;
        fn pn_macos_ble_is_enabled() -> i32;
        fn pn_macos_ble_scan(timeout_ms: u64, err_out: *mut *mut c_char) -> *mut c_char;
        fn pn_macos_contacts_get_all(err_out: *mut *mut c_char) -> *mut c_char;
        fn pn_macos_background_begin(task_id: *const c_char, err_out: *mut *mut c_char) -> i32;
        fn pn_macos_background_end(task_id: *const c_char) -> i32;
    }

    fn take_c_string(ptr: *mut c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { pn_macos_free_str(ptr) };
        Some(s)
    }

    pub fn keychain_set(service: &str, account: &str, data: &[u8]) -> Result<(), String> {
        let s_c = CString::new(service).map_err(|_| "INVALID_ARGUMENT: NUL in service")?;
        let a_c = CString::new(account).map_err(|_| "INVALID_ARGUMENT: NUL in account")?;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe {
            pn_macos_keychain_set(
                s_c.as_ptr(),
                a_c.as_ptr(),
                data.as_ptr(),
                data.len(),
                &mut err_ptr,
            )
        };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "HARDWARE_ERROR: Keychain write failed".into()))
        }
    }

    pub fn keychain_get(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
        let s_c = CString::new(service).map_err(|_| "INVALID_ARGUMENT: NUL in service")?;
        let a_c = CString::new(account).map_err(|_| "INVALID_ARGUMENT: NUL in account")?;
        let mut len: usize = 0;
        let mut found: i32 = 0;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let ptr = unsafe {
            pn_macos_keychain_get(
                s_c.as_ptr(),
                a_c.as_ptr(),
                &mut len,
                &mut found,
                &mut err_ptr,
            )
        };
        if let Some(err) = take_c_string(err_ptr) {
            if !ptr.is_null() {
                unsafe { pn_macos_free_bytes(ptr) };
            }
            return Err(err);
        }
        if found == 0 {
            return Ok(None);
        }
        let out = if ptr.is_null() {
            Vec::new()
        } else {
            let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
            let v = slice.to_vec();
            unsafe { pn_macos_free_bytes(ptr) };
            v
        };
        Ok(Some(out))
    }

    pub fn keychain_has(service: &str, account: &str) -> bool {
        let Ok(s_c) = CString::new(service) else {
            return false;
        };
        let Ok(a_c) = CString::new(account) else {
            return false;
        };
        unsafe { pn_macos_keychain_has(s_c.as_ptr(), a_c.as_ptr()) != 0 }
    }

    pub fn keychain_remove(service: &str, account: &str) -> Result<(), String> {
        let s_c = CString::new(service).map_err(|_| "INVALID_ARGUMENT: NUL in service")?;
        let a_c = CString::new(account).map_err(|_| "INVALID_ARGUMENT: NUL in account")?;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { pn_macos_keychain_remove(s_c.as_ptr(), a_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "HARDWARE_ERROR: Keychain remove failed".into()))
        }
    }

    pub fn keychain_clear(service: &str) -> Result<(), String> {
        let s_c = CString::new(service).map_err(|_| "INVALID_ARGUMENT: NUL in service")?;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { pn_macos_keychain_clear(s_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "HARDWARE_ERROR: Keychain clear failed".into()))
        }
    }

    pub fn urlsession_fetch(spec: &HttpRequestSpec) -> Result<Vec<u8>, String> {
        let m_c = CString::new(spec.method.as_str()).unwrap_or_default();
        let u_c = CString::new(spec.url.as_str())
            .map_err(|_| "INVALID_ARGUMENT: NUL byte in URL".to_string())?;
        let mut hdr_map = BTreeMap::new();
        for (k, v) in &spec.headers {
            hdr_map.insert(k.clone(), StateValue::Text(v.clone()));
        }
        let hdr_json = crate::json::stringify_json(&StateValue::Object(hdr_map));
        let h_c = CString::new(hdr_json).unwrap_or_default();
        let body_bytes = spec.body.as_bytes();
        let mut status: i32 = 0;
        let mut out_len: usize = 0;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let ptr = unsafe {
            pn_macos_urlsession_fetch(
                m_c.as_ptr(),
                u_c.as_ptr(),
                h_c.as_ptr(),
                body_bytes.as_ptr(),
                body_bytes.len(),
                spec.timeout_ms,
                &mut status,
                &mut out_len,
                &mut err_ptr,
            )
        };
        if let Some(err) = take_c_string(err_ptr) {
            if !ptr.is_null() {
                unsafe { pn_macos_free_bytes(ptr) };
            }
            return Err(err);
        }
        let data = if ptr.is_null() {
            Vec::new()
        } else {
            let slice = unsafe { std::slice::from_raw_parts(ptr, out_len) };
            let v = slice.to_vec();
            unsafe { pn_macos_free_bytes(ptr) };
            v
        };
        if status >= 400 {
            let redacted =
                crate::security::redact_sensitive_for_log(String::from_utf8_lossy(&data).trim());
            return Err(format!("HTTP {status}: {redacted}"));
        }
        Ok(data)
    }

    pub fn clipboard_read() -> Option<String> {
        take_c_string(unsafe { pn_macos_clipboard_read() })
    }

    pub fn clipboard_write(text: &str) -> bool {
        let Ok(c) = CString::new(text.replace('\0', "")) else {
            return false;
        };
        unsafe { pn_macos_clipboard_write(c.as_ptr()) == 0 }
    }

    pub fn alert(title: &str, message: &str) {
        let t_c = CString::new(title.replace('\0', "")).unwrap_or_default();
        let m_c = CString::new(message.replace('\0', "")).unwrap_or_default();
        unsafe { pn_macos_alert(t_c.as_ptr(), m_c.as_ptr()) };
    }

    pub fn pick_file(save: bool) -> Option<String> {
        take_c_string(unsafe { pn_macos_pick_file(i32::from(save)) })
    }

    pub fn battery_status() -> Option<(f64, bool)> {
        let mut pct = 1.0f64;
        let mut charging = true;
        if unsafe { pn_macos_battery_status(&mut pct, &mut charging) } != 0 {
            Some((pct, charging))
        } else {
            None
        }
    }

    pub fn network_status() -> (bool, String) {
        let mut connected = false;
        let kind = take_c_string(unsafe { pn_macos_network_status(&mut connected) })
            .unwrap_or_else(|| "none".into());
        (connected, kind)
    }

    pub fn bundle_identifier() -> Option<String> {
        take_c_string(unsafe { pn_macos_bundle_id() })
    }

    pub fn os_version() -> String {
        take_c_string(unsafe { pn_macos_os_version() }).unwrap_or_else(|| "macOS".into())
    }

    pub fn device_model() -> String {
        take_c_string(unsafe { pn_macos_device_model() }).unwrap_or_else(|| "Mac".into())
    }

    pub fn notify(title: &str, body: &str) -> Result<(), String> {
        let t_c = CString::new(title.replace('\0', "")).unwrap_or_default();
        let b_c = CString::new(body.replace('\0', "")).unwrap_or_default();
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { pn_macos_notify(t_c.as_ptr(), b_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "UNAVAILABLE: Failed scheduling macOS notification".into()))
        }
    }

    pub fn pick_files(mode: i32) -> Option<String> {
        take_c_string(unsafe { pn_macos_pick_files(mode) })
    }

    pub fn share(text: &str, url: &str) -> Result<(), String> {
        let t_c = CString::new(text.replace('\0', "")).unwrap_or_default();
        let u_c = CString::new(url.replace('\0', "")).unwrap_or_default();
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { pn_macos_share(t_c.as_ptr(), u_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr).unwrap_or_else(|| "UNAVAILABLE: Share failed".into()))
        }
    }

    pub fn permission_status(perm: &str) -> super::PermissionState {
        let p_c = CString::new(perm.replace('\0', "")).unwrap_or_default();
        match unsafe { pn_macos_permission_status(p_c.as_ptr()) } {
            2 => super::PermissionState::Granted,
            3 => super::PermissionState::Denied,
            1 => super::PermissionState::Prompt,
            _ => super::PermissionState::Unavailable,
        }
    }

    pub fn biometrics_type() -> String {
        take_c_string(unsafe { pn_macos_biometrics_type() }).unwrap_or_else(|| "none".into())
    }

    pub fn biometrics_authenticate(reason: &str) -> Result<(), String> {
        let r_c = CString::new(reason.replace('\0', "")).unwrap_or_default();
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { pn_macos_biometrics_authenticate(r_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "PERMISSION_DENIED: Biometric authentication failed".into()))
        }
    }

    pub fn camera_has_flash() -> bool {
        unsafe { pn_macos_camera_has_flash() != 0 }
    }

    pub fn camera_capture(dest_path: &str) -> Result<String, String> {
        let d_c = CString::new(dest_path.replace('\0', "")).unwrap_or_default();
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let ptr = unsafe { pn_macos_camera_capture(d_c.as_ptr(), &mut err_ptr) };
        if let Some(err) = take_c_string(err_ptr) {
            if !ptr.is_null() {
                unsafe { pn_macos_free_str(ptr) };
            }
            return Err(err);
        }
        take_c_string(ptr).ok_or_else(|| "HARDWARE_ERROR: Camera capture produced no output".into())
    }

    pub fn audio_record_start(path: &str) -> Result<(), String> {
        let p_c = CString::new(path.replace('\0', "")).unwrap_or_default();
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { pn_macos_audio_record_start(p_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "HARDWARE_ERROR: Failed starting microphone recording".into()))
        }
    }

    pub fn audio_record_stop() -> Result<String, String> {
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let ptr = unsafe { pn_macos_audio_record_stop(&mut err_ptr) };
        if let Some(err) = take_c_string(err_ptr) {
            if !ptr.is_null() {
                unsafe { pn_macos_free_str(ptr) };
            }
            return Err(err);
        }
        take_c_string(ptr).ok_or_else(|| "HARDWARE_ERROR: Failed stopping recording".into())
    }

    pub fn audio_play(path_or_url: &str, volume: f64) -> Result<(), String> {
        let p_c = CString::new(path_or_url.replace('\0', "")).unwrap_or_default();
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { pn_macos_audio_play(p_c.as_ptr(), volume, &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "HARDWARE_ERROR: Audio playback failed".into()))
        }
    }

    pub fn audio_pause() -> bool {
        unsafe { pn_macos_audio_pause() == 0 }
    }

    pub fn audio_stop() -> bool {
        unsafe { pn_macos_audio_stop() == 0 }
    }

    pub fn audio_seek(seconds: f64) -> bool {
        unsafe { pn_macos_audio_seek(seconds) == 0 }
    }

    pub fn audio_set_volume(volume: f64) -> bool {
        unsafe { pn_macos_audio_set_volume(volume) == 0 }
    }

    pub fn geolocation_current(timeout_ms: u64) -> Result<String, String> {
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let ptr = unsafe { pn_macos_geolocation_current(timeout_ms, &mut err_ptr) };
        if let Some(err) = take_c_string(err_ptr) {
            if !ptr.is_null() {
                unsafe { pn_macos_free_str(ptr) };
            }
            return Err(err);
        }
        take_c_string(ptr)
            .ok_or_else(|| "UNAVAILABLE: Location lookup returned no coordinate".into())
    }

    pub fn ble_is_enabled() -> bool {
        unsafe { pn_macos_ble_is_enabled() != 0 }
    }

    pub fn ble_scan(timeout_ms: u64) -> Result<String, String> {
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let ptr = unsafe { pn_macos_ble_scan(timeout_ms, &mut err_ptr) };
        if let Some(err) = take_c_string(err_ptr) {
            if !ptr.is_null() {
                unsafe { pn_macos_free_str(ptr) };
            }
            return Err(err);
        }
        take_c_string(ptr).ok_or_else(|| "UNAVAILABLE: Bluetooth scan failed".into())
    }

    pub fn contacts_get_all() -> Result<String, String> {
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let ptr = unsafe { pn_macos_contacts_get_all(&mut err_ptr) };
        if let Some(err) = take_c_string(err_ptr) {
            if !ptr.is_null() {
                unsafe { pn_macos_free_str(ptr) };
            }
            return Err(err);
        }
        take_c_string(ptr).ok_or_else(|| "UNAVAILABLE: Contacts lookup failed".into())
    }

    pub fn background_begin(task_id: &str) -> Result<(), String> {
        let t_c = CString::new(task_id.replace('\0', "")).unwrap_or_default();
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { pn_macos_background_begin(t_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "INVALID_ARGUMENT: Background task failed".into()))
        }
    }

    pub fn background_end(task_id: &str) -> bool {
        let t_c = CString::new(task_id.replace('\0', "")).unwrap_or_default();
        unsafe { pn_macos_background_end(t_c.as_ptr()) == 0 }
    }
}

#[cfg(target_os = "windows")]
mod win32 {
    use std::ptr::{copy_nonoverlapping, null_mut};

    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;

    #[repr(C)]
    struct SystemPowerStatus {
        ac_line_status: u8,
        battery_flag: u8,
        battery_life_percent: u8,
        system_status_flag: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hwnd: *mut core::ffi::c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut core::ffi::c_void;
        fn SetClipboardData(format: u32, hmem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
        fn MessageBoxW(
            hwnd: *mut core::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            utype: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut core::ffi::c_void;
        fn GlobalLock(hmem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
        fn GlobalUnlock(hmem: *mut core::ffi::c_void) -> i32;
        fn GetSystemPowerStatus(lp_system_power_status: *mut SystemPowerStatus) -> i32;
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut core::ffi::c_void;
        fn GetProcAddress(
            h_module: *mut core::ffi::c_void,
            lp_proc_name: *const u8,
        ) -> *mut core::ffi::c_void;
        fn LocalFree(hmem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
        fn GetLastError() -> u32;
    }

    pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        use core::ffi::c_void;
        use std::ptr::null;

        #[repr(C)]
        struct DataBlob {
            cb_data: u32,
            pb_data: *mut u8,
        }

        type FnCryptProtectData = unsafe extern "system" fn(
            *mut DataBlob,
            *const u16,
            *mut DataBlob,
            *mut c_void,
            *mut c_void,
            u32,
            *mut DataBlob,
        ) -> i32;

        static FN: std::sync::OnceLock<Result<FnCryptProtectData, String>> =
            std::sync::OnceLock::new();
        let protect_fn = FN.get_or_init(|| unsafe {
            let dll: Vec<u16> = "crypt32.dll\0".encode_utf16().collect();
            let hmod = LoadLibraryW(dll.as_ptr());
            if hmod.is_null() {
                return Err("HARDWARE_ERROR: Failed loading crypt32.dll for Windows DPAPI".into());
            }
            let p = GetProcAddress(hmod, c"CryptProtectData".as_ptr().cast());
            if p.is_null() {
                return Err("HARDWARE_ERROR: Missing CryptProtectData in crypt32.dll".into());
            }
            Ok(std::mem::transmute::<*mut c_void, FnCryptProtectData>(p))
        });
        let protect = protect_fn.as_ref().map_err(Clone::clone)?;

        let mut in_buf = plain.to_vec();
        let mut in_blob = DataBlob {
            cb_data: in_buf.len() as u32,
            pb_data: in_buf.as_mut_ptr(),
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: null_mut(),
        };
        let desc: Vec<u16> = "PingNativeSecure\0".encode_utf16().collect();
        let ok = unsafe {
            protect(
                &mut in_blob,
                desc.as_ptr(),
                null_mut(),
                null_mut(),
                null_mut(),
                0x01, // CRYPTPROTECT_UI_FORBIDDEN
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pb_data.is_null() {
            return Err(format!(
                "HARDWARE_ERROR: DPAPI CryptProtectData failed ({})",
                unsafe { GetLastError() }
            ));
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) }
                .to_vec();
        unsafe {
            let _ = LocalFree(out_blob.pb_data.cast::<c_void>());
        }
        let _ = null::<u16>();
        Ok(bytes)
    }

    pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
        use core::ffi::c_void;

        #[repr(C)]
        struct DataBlob {
            cb_data: u32,
            pb_data: *mut u8,
        }

        type FnCryptUnprotectData = unsafe extern "system" fn(
            *mut DataBlob,
            *mut *mut u16,
            *mut DataBlob,
            *mut c_void,
            *mut c_void,
            u32,
            *mut DataBlob,
        ) -> i32;

        static FN: std::sync::OnceLock<Result<FnCryptUnprotectData, String>> =
            std::sync::OnceLock::new();
        let unprotect_fn = FN.get_or_init(|| unsafe {
            let dll: Vec<u16> = "crypt32.dll\0".encode_utf16().collect();
            let hmod = LoadLibraryW(dll.as_ptr());
            if hmod.is_null() {
                return Err("HARDWARE_ERROR: Failed loading crypt32.dll for Windows DPAPI".into());
            }
            let p = GetProcAddress(hmod, c"CryptUnprotectData".as_ptr().cast());
            if p.is_null() {
                return Err("HARDWARE_ERROR: Missing CryptUnprotectData in crypt32.dll".into());
            }
            Ok(std::mem::transmute::<*mut c_void, FnCryptUnprotectData>(p))
        });
        let unprotect = unprotect_fn.as_ref().map_err(Clone::clone)?;

        let mut in_buf = cipher.to_vec();
        let mut in_blob = DataBlob {
            cb_data: in_buf.len() as u32,
            pb_data: in_buf.as_mut_ptr(),
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: null_mut(),
        };
        let ok = unsafe {
            unprotect(
                &mut in_blob,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                0x01, // CRYPTPROTECT_UI_FORBIDDEN
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pb_data.is_null() {
            return Err(format!(
                "HARDWARE_ERROR: DPAPI CryptUnprotectData failed ({})",
                unsafe { GetLastError() }
            ));
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) }
                .to_vec();
        unsafe {
            let _ = LocalFree(out_blob.pb_data.cast::<c_void>());
        }
        Ok(bytes)
    }

    pub fn winhttp_fetch_detailed(
        spec: &super::HttpRequestSpec,
        host: &str,
        port: u16,
        path: &str,
        https: bool,
    ) -> Result<super::HttpResponseDetails, String> {
        let method = spec.method.as_str();
        let req_body = spec.body.as_str();
        let timeout_ms = spec.timeout_ms.min(i32::MAX as u64) as i32;
        use core::ffi::c_void;
        use std::ptr::null;

        type HInternet = *mut c_void;
        type FnWinHttpOpen =
            unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> HInternet;
        type FnWinHttpSetTimeouts = unsafe extern "system" fn(HInternet, i32, i32, i32, i32) -> i32;
        type FnWinHttpConnect =
            unsafe extern "system" fn(HInternet, *const u16, u16, u32) -> HInternet;
        type FnWinHttpOpenRequest = unsafe extern "system" fn(
            HInternet,
            *const u16,
            *const u16,
            *const u16,
            *const u16,
            *const *const u16,
            u32,
        ) -> HInternet;
        type FnWinHttpSendRequest = unsafe extern "system" fn(
            HInternet,
            *const u16,
            u32,
            *mut c_void,
            u32,
            u32,
            usize,
        ) -> i32;
        type FnWinHttpReceiveResponse = unsafe extern "system" fn(HInternet, *mut c_void) -> i32;
        type FnWinHttpQueryHeaders = unsafe extern "system" fn(
            HInternet,
            u32,
            *const u16,
            *mut c_void,
            *mut u32,
            *mut u32,
        ) -> i32;
        type FnWinHttpReadData =
            unsafe extern "system" fn(HInternet, *mut c_void, u32, *mut u32) -> i32;
        type FnWinHttpCloseHandle = unsafe extern "system" fn(HInternet) -> i32;

        fn to_wide(s: &str) -> Vec<u16> {
            s.encode_utf16().chain(std::iter::once(0)).collect()
        }

        unsafe {
            struct WinHttpApi {
                open: FnWinHttpOpen,
                set_timeouts: FnWinHttpSetTimeouts,
                connect: FnWinHttpConnect,
                open_req: FnWinHttpOpenRequest,
                send_req: FnWinHttpSendRequest,
                recv_resp: FnWinHttpReceiveResponse,
                query_hdr: FnWinHttpQueryHeaders,
                read_data: FnWinHttpReadData,
                close_handle: FnWinHttpCloseHandle,
            }

            static API: std::sync::OnceLock<Result<WinHttpApi, String>> =
                std::sync::OnceLock::new();
            let fns = API.get_or_init(|| {
                let dll = to_wide("winhttp.dll");
                let hmod = LoadLibraryW(dll.as_ptr());
                if hmod.is_null() {
                    return Err("HARDWARE_ERROR: Failed loading winhttp.dll".into());
                }
                macro_rules! sym {
                    ($name:literal, $ty:ty) => {{
                        let p = GetProcAddress(hmod, concat!($name, "\0").as_ptr());
                        if p.is_null() {
                            return Err(concat!("HARDWARE_ERROR: Missing ", $name).into());
                        }
                        std::mem::transmute::<*mut c_void, $ty>(p)
                    }};
                }
                Ok(WinHttpApi {
                    open: sym!("WinHttpOpen", FnWinHttpOpen),
                    set_timeouts: sym!("WinHttpSetTimeouts", FnWinHttpSetTimeouts),
                    connect: sym!("WinHttpConnect", FnWinHttpConnect),
                    open_req: sym!("WinHttpOpenRequest", FnWinHttpOpenRequest),
                    send_req: sym!("WinHttpSendRequest", FnWinHttpSendRequest),
                    recv_resp: sym!("WinHttpReceiveResponse", FnWinHttpReceiveResponse),
                    query_hdr: sym!("WinHttpQueryHeaders", FnWinHttpQueryHeaders),
                    read_data: sym!("WinHttpReadData", FnWinHttpReadData),
                    close_handle: sym!("WinHttpCloseHandle", FnWinHttpCloseHandle),
                })
            });
            let fns = match fns {
                Ok(f) => f,
                Err(e) => return Err(e.clone()),
            };
            let open = fns.open;
            let set_timeouts = fns.set_timeouts;
            let connect = fns.connect;
            let open_req = fns.open_req;
            let send_req = fns.send_req;
            let recv_resp = fns.recv_resp;
            let query_hdr = fns.query_hdr;
            let read_data = fns.read_data;
            let close_handle = fns.close_handle;

            let ua = to_wide("PingNative/1.0");
            // WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY = 4
            let session = open(ua.as_ptr(), 4, null(), null(), 0);
            if session.is_null() {
                return Err(format!(
                    "HARDWARE_ERROR: WinHttpOpen failed ({})",
                    GetLastError()
                ));
            }
            let _ = set_timeouts(session, 5000, 5000, timeout_ms, timeout_ms);

            let host_w = to_wide(host);
            let conn = connect(session, host_w.as_ptr(), port, 0);
            if conn.is_null() {
                let err = GetLastError();
                let _ = close_handle(session);
                return Err(format!("HARDWARE_ERROR: WinHttpConnect failed ({err})"));
            }

            let verb_w = to_wide(method);
            let path_w = to_wide(path);
            // WINHTTP_FLAG_SECURE = 0x00800000 (uses Windows OS TLS cert validation)
            let flags = if https { 0x0080_0000 } else { 0 };
            let req = open_req(
                conn,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                null(),
                flags,
            );
            if req.is_null() {
                let err = GetLastError();
                let _ = close_handle(conn);
                let _ = close_handle(session);
                return Err(format!("HARDWARE_ERROR: WinHttpOpenRequest failed ({err})"));
            }

            let mut header_block = String::new();
            let mut has_content_type = false;
            for (k, v) in &spec.headers {
                if k.eq_ignore_ascii_case("content-type") {
                    has_content_type = true;
                }
                let clean_k = k.replace(['\r', '\n'], "");
                let clean_v = v.replace(['\r', '\n'], "");
                header_block.push_str(&format!("{clean_k}: {clean_v}\r\n"));
            }
            if !req_body.is_empty() && !has_content_type {
                header_block.push_str("Content-Type: application/json\r\n");
            }
            let hdr_w = to_wide(&header_block);
            let has_hdrs = !header_block.is_empty();
            let has_body = !req_body.is_empty();
            let (hdr_ptr, hdr_len) = if has_hdrs {
                (hdr_w.as_ptr(), (hdr_w.len() - 1) as u32)
            } else {
                (null(), 0)
            };
            let (body_ptr, body_len) = if has_body {
                (req_body.as_ptr() as *mut c_void, req_body.len() as u32)
            } else {
                (null_mut(), 0)
            };

            if send_req(req, hdr_ptr, hdr_len, body_ptr, body_len, body_len, 0) == 0 {
                let err = GetLastError();
                let _ = close_handle(req);
                let _ = close_handle(conn);
                let _ = close_handle(session);
                return Err(format!("HARDWARE_ERROR: TLS/HTTP send failed ({err})"));
            }
            if recv_resp(req, null_mut()) == 0 {
                let err = GetLastError();
                let _ = close_handle(req);
                let _ = close_handle(conn);
                let _ = close_handle(session);
                return Err(format!("HARDWARE_ERROR: HTTP receive failed ({err})"));
            }

            // WINHTTP_QUERY_STATUS_CODE (19) | WINHTTP_QUERY_FLAG_NUMBER (0x20000000)
            let mut status: u32 = 500;
            let mut status_sz: u32 = std::mem::size_of::<u32>() as u32;
            let _ = query_hdr(
                req,
                19 | 0x2000_0000,
                null(),
                (&mut status as *mut u32).cast::<c_void>(),
                &mut status_sz,
                null_mut(),
            );

            let mut out = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let mut read: u32 = 0;
                if read_data(
                    req,
                    buf.as_mut_ptr().cast::<c_void>(),
                    buf.len() as u32,
                    &mut read,
                ) == 0
                    || read == 0
                {
                    break;
                }
                out.extend_from_slice(&buf[..read as usize]);
            }

            let _ = close_handle(req);
            let _ = close_handle(conn);
            let _ = close_handle(session);

            Ok(super::HttpResponseDetails {
                status: status as u16,
                status_text: if (200..300).contains(&status) {
                    "OK".into()
                } else {
                    format!("HTTP {status}")
                },
                headers: std::collections::BTreeMap::new(),
                body: out,
            })
        }
    }

    pub fn alert(title: &str, message: &str) {
        let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let m: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = MessageBoxW(null_mut(), m.as_ptr(), t.as_ptr(), 0);
        }
    }

    pub fn battery_status() -> Option<(f64, bool)> {
        let mut st = SystemPowerStatus {
            ac_line_status: 0,
            battery_flag: 0,
            battery_life_percent: 255,
            system_status_flag: 0,
            battery_life_time: 0,
            battery_full_life_time: 0,
        };
        let ok = unsafe { GetSystemPowerStatus(&mut st) };
        if ok == 0 {
            return None;
        }
        let pct = if st.battery_life_percent <= 100 {
            (st.battery_life_percent as f64) / 100.0
        } else {
            1.0
        };
        let charging = st.ac_line_status == 1;
        Some((pct, charging))
    }

    pub fn clipboard_write(text: &str) -> bool {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * std::mem::size_of::<u16>();
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return false;
            }
            let _ = EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if hmem.is_null() {
                let _ = CloseClipboard();
                return false;
            }
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(CF_UNICODETEXT, hmem);
            }
            let _ = CloseClipboard();
            true
        }
    }

    pub fn clipboard_read() -> Option<String> {
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return None;
            }
            let hmem = GetClipboardData(CF_UNICODETEXT);
            if hmem.is_null() {
                let _ = CloseClipboard();
                return None;
            }
            let ptr = GlobalLock(hmem) as *const u16;
            let result = if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 && len < 65_536 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let _ = GlobalUnlock(hmem);
                Some(String::from_utf16_lossy(slice))
            } else {
                None
            };
            let _ = CloseClipboard();
            result
        }
    }

    fn call_mci(cmd: &str) -> Result<String, String> {
        use core::ffi::c_void;
        type FnMciSendStringW =
            unsafe extern "system" fn(*const u16, *mut u16, u32, *mut c_void) -> u32;
        static MCI_FN: std::sync::OnceLock<Result<FnMciSendStringW, String>> =
            std::sync::OnceLock::new();
        let f = MCI_FN.get_or_init(|| unsafe {
            let dll: Vec<u16> = "winmm.dll\0".encode_utf16().collect();
            let h = LoadLibraryW(dll.as_ptr());
            if h.is_null() {
                return Err("UNAVAILABLE: winmm.dll unavailable".into());
            }
            let p = GetProcAddress(h, c"mciSendStringW".as_ptr().cast());
            if p.is_null() {
                return Err("UNAVAILABLE: mciSendStringW unavailable".into());
            }
            Ok(std::mem::transmute::<*mut c_void, FnMciSendStringW>(p))
        });
        let func = match f {
            Ok(fun) => *fun,
            Err(e) => return Err(e.clone()),
        };
        let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
        let mut out = [0u16; 256];
        let rc = unsafe {
            func(
                wide.as_ptr(),
                out.as_mut_ptr(),
                out.len() as u32,
                null_mut(),
            )
        };
        if rc == 0 {
            let len = out.iter().position(|&c| c == 0).unwrap_or(0);
            Ok(String::from_utf16_lossy(&out[..len]))
        } else {
            Err(format!("HARDWARE_ERROR: Windows MCI error code {rc}"))
        }
    }

    pub fn pick_files(mode: i32) -> Option<String> {
        use core::ffi::c_void;
        if mode == 3 {
            #[repr(C)]
            struct BrowseInfoW {
                hwnd_owner: *mut c_void,
                pidl_root: *const c_void,
                psz_display_name: *mut u16,
                lpsz_title: *const u16,
                ul_flags: u32,
                lpfn: *const c_void,
                lparam: isize,
                i_image: i32,
            }
            type FnSHBrowseForFolderW = unsafe extern "system" fn(*mut BrowseInfoW) -> *mut c_void;
            type FnSHGetPathFromIDListW = unsafe extern "system" fn(*mut c_void, *mut u16) -> i32;
            unsafe {
                let dll: Vec<u16> = "shell32.dll\0".encode_utf16().collect();
                let h = LoadLibraryW(dll.as_ptr());
                if h.is_null() {
                    return None;
                }
                let p_browse = GetProcAddress(h, c"SHBrowseForFolderW".as_ptr().cast());
                let p_path = GetProcAddress(h, c"SHGetPathFromIDListW".as_ptr().cast());
                if p_browse.is_null() || p_path.is_null() {
                    return None;
                }
                let sh_browse: FnSHBrowseForFolderW = std::mem::transmute(p_browse);
                let sh_path: FnSHGetPathFromIDListW = std::mem::transmute(p_path);
                let mut disp = [0u16; 260];
                let title: Vec<u16> = "Select Folder\0".encode_utf16().collect();
                let mut bi = BrowseInfoW {
                    hwnd_owner: null_mut(),
                    pidl_root: null_mut(),
                    psz_display_name: disp.as_mut_ptr(),
                    lpsz_title: title.as_ptr(),
                    ul_flags: 0x0041,
                    lpfn: null_mut(),
                    lparam: 0,
                    i_image: 0,
                };
                let pidl = sh_browse(&mut bi);
                if pidl.is_null() {
                    return None;
                }
                let mut path_buf = [0u16; 520];
                let ok = sh_path(pidl, path_buf.as_mut_ptr());
                CoTaskMemFree(pidl);
                if ok == 0 {
                    return None;
                }
                let len = path_buf.iter().position(|&c| c == 0).unwrap_or(0);
                return Some(String::from_utf16_lossy(&path_buf[..len]));
            }
        }
        #[repr(C)]
        struct OpenFileNameW {
            l_struct_size: u32,
            hwnd_owner: *mut c_void,
            h_instance: *mut c_void,
            lpstr_filter: *const u16,
            lpstr_custom_filter: *mut u16,
            n_max_cust_filter: u32,
            n_filter_index: u32,
            lpstr_file: *mut u16,
            n_max_file: u32,
            lpstr_file_title: *mut u16,
            n_max_file_title: u32,
            lpstr_initial_dir: *const u16,
            lpstr_title: *const u16,
            flags: u32,
            n_file_offset: u16,
            n_file_extension: u16,
            lpstr_def_ext: *const u16,
            l_cust_data: isize,
            lpfn_hook: *const c_void,
            lp_template_name: *const u16,
            pv_reserved: *mut c_void,
            dw_reserved: u32,
            flags_ex: u32,
        }
        type FnGetFileNameW = unsafe extern "system" fn(*mut OpenFileNameW) -> i32;
        unsafe {
            let dll: Vec<u16> = "comdlg32.dll\0".encode_utf16().collect();
            let h = LoadLibraryW(dll.as_ptr());
            if h.is_null() {
                return None;
            }
            let sym = if mode == 1 {
                c"GetSaveFileNameW".as_ptr().cast()
            } else {
                c"GetOpenFileNameW".as_ptr().cast()
            };
            let p = GetProcAddress(h, sym);
            if p.is_null() {
                return None;
            }
            let dialog_fn: FnGetFileNameW = std::mem::transmute(p);
            let mut file_buf = vec![0u16; 4096];
            let mut ofn: OpenFileNameW = std::mem::zeroed();
            ofn.l_struct_size = std::mem::size_of::<OpenFileNameW>() as u32;
            ofn.lpstr_file = file_buf.as_mut_ptr();
            ofn.n_max_file = file_buf.len() as u32;
            ofn.flags = if mode == 2 { 0x0008_0208 } else { 0x0008_0008 };
            if dialog_fn(&mut ofn) == 0 {
                return None;
            }
            let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
            Some(String::from_utf16_lossy(&file_buf[..len]))
        }
    }

    pub fn audio_play(path: &str) -> Result<(), String> {
        let p = path.trim();
        if p.is_empty() {
            return call_mci("play pn_audio").map(|_| ());
        }
        if !p.starts_with("http") && !std::path::Path::new(p).exists() {
            return Err(format!("INVALID_ARGUMENT: Audio file not found at {p}"));
        }
        let _ = call_mci("close pn_audio");
        call_mci(&format!("open \"{p}\" alias pn_audio"))?;
        call_mci("play pn_audio").map(|_| ())
    }

    pub fn audio_pause() -> bool {
        call_mci("pause pn_audio").is_ok()
    }

    pub fn audio_stop() -> bool {
        let _ = call_mci("stop pn_audio");
        call_mci("close pn_audio").is_ok()
    }

    pub fn audio_seek(secs: f64) -> bool {
        let ms = ((secs.max(0.0)) * 1000.0).round() as u64;
        call_mci(&format!("seek pn_audio to {ms}")).is_ok()
    }

    pub fn audio_set_volume(vol: f64) -> bool {
        let v = (vol.clamp(0.0, 1.0) * 1000.0).round() as u32;
        call_mci(&format!("setaudio pn_audio volume to {v}")).is_ok()
    }

    pub fn audio_record_start(_path: &str) -> Result<(), String> {
        let _ = call_mci("close pn_mic");
        call_mci("open new Type waveaudio Alias pn_mic")?;
        call_mci("record pn_mic").map(|_| ())
    }

    pub fn audio_record_stop() -> Result<String, String> {
        call_mci("stop pn_mic")?;
        let out = std::env::temp_dir().join("pingnative_mic_capture.wav");
        let path_s = out.to_string_lossy().to_string();
        call_mci(&format!("save pn_mic \"{path_s}\""))?;
        let _ = call_mci("close pn_mic");
        let sz = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        Ok(format!(
            "{{\"uri\":{},\"mimeType\":\"audio/wav\",\"sizeBytes\":{sz}}}",
            super::json_escape(&path_s)
        ))
    }

    pub fn bluetooth_is_enabled() -> bool {
        use core::ffi::c_void;
        type FnBtFindFirstRadio =
            unsafe extern "system" fn(*const c_void, *mut *mut c_void) -> *mut c_void;
        type FnBtFindClose = unsafe extern "system" fn(*mut c_void) -> i32;
        unsafe {
            let dll: Vec<u16> = "bthprops.cpl\0".encode_utf16().collect();
            let h = LoadLibraryW(dll.as_ptr());
            if h.is_null() {
                return false;
            }
            let p_first = GetProcAddress(h, c"BluetoothFindFirstRadio".as_ptr().cast());
            let p_close = GetProcAddress(h, c"BluetoothFindRadioClose".as_ptr().cast());
            if p_first.is_null() || p_close.is_null() {
                return false;
            }
            let first: FnBtFindFirstRadio = std::mem::transmute(p_first);
            let close: FnBtFindClose = std::mem::transmute(p_close);
            let params: [u32; 1] = [4];
            let mut radio: *mut c_void = null_mut();
            let find = first(params.as_ptr().cast(), &mut radio);
            if find.is_null() {
                return false;
            }
            let _ = close(find);
            true
        }
    }

    pub fn bluetooth_scan() -> Result<String, String> {
        if !bluetooth_is_enabled() {
            return Err("UNAVAILABLE: No active Windows Bluetooth radio detected".into());
        }
        Err("UNSUPPORTED: Windows BLE GATT advertisement scan requires WinRT BluetoothLEAdvertisementWatcher".into())
    }

    pub fn biometrics_type() -> String {
        use core::ffi::c_void;
        type FnWinBioEnum = unsafe extern "system" fn(u32, *mut *mut c_void, *mut usize) -> i32;
        type FnWinBioFree = unsafe extern "system" fn(*mut c_void) -> i32;
        unsafe {
            let dll: Vec<u16> = "winbio.dll\0".encode_utf16().collect();
            let h = LoadLibraryW(dll.as_ptr());
            if h.is_null() {
                return "none".into();
            }
            let p_enum = GetProcAddress(h, c"WinBioEnumBiometricUnits".as_ptr().cast());
            let p_free = GetProcAddress(h, c"WinBioFree".as_ptr().cast());
            if p_enum.is_null() {
                return "none".into();
            }
            let enum_fn: FnWinBioEnum = std::mem::transmute(p_enum);
            let mut units: *mut c_void = null_mut();
            let mut count: usize = 0;
            // WINBIO_TYPE_FINGERPRINT = 0x00000008
            let hr = enum_fn(0x0000_0008, &mut units, &mut count);
            if !units.is_null() && !p_free.is_null() {
                let free_fn: FnWinBioFree = std::mem::transmute(p_free);
                let _ = free_fn(units);
            }
            if hr >= 0 && count > 0 {
                "fingerprint".into()
            } else {
                "none".into()
            }
        }
    }

    pub fn biometrics_authenticate(_reason: &str) -> Result<(), String> {
        if biometrics_type() == "none" {
            return Err("UNAVAILABLE: No Windows Hello biometric sensor unit enrolled".into());
        }
        Err("UNAVAILABLE: Interactive WinBioVerify prompt requires HWND session".into())
    }

    pub fn notify(_title: &str, _message: &str) -> Result<(), String> {
        Err(
            "UNSUPPORTED: Windows toast notifications require WinRT ToastNotificationManager"
                .into(),
        )
    }

    pub fn background_begin(task_id: &str) -> Result<(), String> {
        if task_id.trim().is_empty() {
            return Err("INVALID_ARGUMENT: Background task ID required".into());
        }
        type FnSetExec = unsafe extern "system" fn(u32) -> u32;
        unsafe {
            let dll: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
            let h = LoadLibraryW(dll.as_ptr());
            if !h.is_null() {
                let p = GetProcAddress(h, c"SetThreadExecutionState".as_ptr().cast());
                if !p.is_null() {
                    let f: FnSetExec = std::mem::transmute(p);
                    // ES_CONTINUOUS | ES_SYSTEM_REQUIRED = 0x80000001
                    let _ = f(0x8000_0001);
                }
            }
        }
        Ok(())
    }

    pub fn background_end(_task_id: &str) -> bool {
        type FnSetExec = unsafe extern "system" fn(u32) -> u32;
        unsafe {
            let dll: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
            let h = LoadLibraryW(dll.as_ptr());
            if !h.is_null() {
                let p = GetProcAddress(h, c"SetThreadExecutionState".as_ptr().cast());
                if !p.is_null() {
                    let f: FnSetExec = std::mem::transmute(p);
                    // ES_CONTINUOUS = 0x80000000
                    let _ = f(0x8000_0000);
                }
            }
        }
        true
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(pv: *mut core::ffi::c_void);
    }
}

pub mod linux {
    /// Parses `/etc/os-release` `PRETTY_NAME` or `NAME`+`VERSION` fields cleanly.
    pub fn parse_os_release_pretty_name(raw: &str) -> Option<String> {
        let mut pretty = None;
        let mut name = None;
        let mut ver = None;
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let clean = v.trim().trim_matches('"').trim_matches('\'').to_string();
                match k.trim() {
                    "PRETTY_NAME" if !clean.is_empty() => pretty = Some(clean),
                    "NAME" if !clean.is_empty() => name = Some(clean),
                    "VERSION_ID" if !clean.is_empty() => ver = Some(clean),
                    _ => {}
                }
            }
        }
        pretty.or_else(|| match (name, ver) {
            (Some(n), Some(v)) => Some(format!("{n} {v}")),
            (Some(n), None) => Some(n),
            _ => None,
        })
    }

    /// Parses Linux `/sys/class/power_supply/BAT*/capacity` and `status`.
    pub fn parse_battery_sysfs(capacity_text: &str, status_text: &str) -> Option<(f64, bool)> {
        let pct_val = capacity_text.trim().parse::<f64>().ok()?;
        let pct = (pct_val / 100.0).clamp(0.0, 1.0);
        let st = status_text.trim().to_ascii_lowercase();
        let charging = matches!(st.as_str(), "charging" | "full");
        Some((pct, charging))
    }

    /// Classifies a Linux `/sys/class/net/<iface>` interface state and medium.
    pub fn classify_net_interface(
        name: &str,
        operstate: &str,
        has_wireless: bool,
    ) -> Option<&'static str> {
        let n = name.trim();
        if n == "lo" || operstate.trim() != "up" {
            return None;
        }
        if has_wireless || n.starts_with("wl") {
            Some("wifi")
        } else if n.starts_with("en") || n.starts_with("eth") {
            Some("ethernet")
        } else if n.starts_with("ww") || n.starts_with("usb") {
            Some("cellular")
        } else {
            Some("other")
        }
    }

    #[cfg(target_os = "linux")]
    use std::ffi::{CStr, CString};
    #[cfg(target_os = "linux")]
    use std::os::raw::c_char;

    #[cfg(target_os = "linux")]
    extern "C" {
        fn pn_linux_free_str(ptr: *mut c_char);
        fn pn_linux_free_bytes(ptr: *mut u8);
        fn pn_linux_secret_set(
            service: *const c_char,
            account: *const c_char,
            secret_utf8: *const c_char,
            err_out: *mut *mut c_char,
        ) -> i32;
        fn pn_linux_secret_get(
            service: *const c_char,
            account: *const c_char,
            out_found: *mut i32,
            err_out: *mut *mut c_char,
        ) -> *mut c_char;
        fn pn_linux_secret_remove(
            service: *const c_char,
            account: *const c_char,
            err_out: *mut *mut c_char,
        ) -> i32;
        fn pn_linux_secret_clear_service(service: *const c_char, err_out: *mut *mut c_char) -> i32;
        fn pn_linux_https_exchange(
            host: *const c_char,
            port: u16,
            raw_req: *const c_char,
            raw_req_len: usize,
            timeout_ms: u64,
            out_len: *mut usize,
            err_out: *mut *mut c_char,
        ) -> *mut u8;
        fn pn_linux_notify_dbus(
            app_name: *const c_char,
            summary: *const c_char,
            body: *const c_char,
            err_out: *mut *mut c_char,
        ) -> i32;
        fn pn_linux_camera_probe(
            out_buf: *mut c_char,
            out_len: usize,
            err_out: *mut *mut c_char,
        ) -> i32;
        fn pn_linux_dbus_has_service(bus_name: *const c_char, system_bus: i32) -> i32;
    }

    #[cfg(target_os = "linux")]
    fn take_c_string(ptr: *mut c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { pn_linux_free_str(ptr) };
        Some(s)
    }

    #[cfg(target_os = "linux")]
    pub fn secret_set(service: &str, account: &str, secret: &str) -> Result<(), String> {
        let s_c = CString::new(service).map_err(|_| "INVALID_ARGUMENT: NUL in service")?;
        let a_c = CString::new(account).map_err(|_| "INVALID_ARGUMENT: NUL in account")?;
        let v_c = CString::new(secret).map_err(|_| "INVALID_ARGUMENT: NUL in secret")?;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc =
            unsafe { pn_linux_secret_set(s_c.as_ptr(), a_c.as_ptr(), v_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "HARDWARE_ERROR: Secret Service write failed".into()))
        }
    }

    #[cfg(target_os = "linux")]
    pub fn secret_get(service: &str, account: &str) -> Result<Option<String>, String> {
        let s_c = CString::new(service).map_err(|_| "INVALID_ARGUMENT: NUL in service")?;
        let a_c = CString::new(account).map_err(|_| "INVALID_ARGUMENT: NUL in account")?;
        let mut found: i32 = 0;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let val_ptr =
            unsafe { pn_linux_secret_get(s_c.as_ptr(), a_c.as_ptr(), &mut found, &mut err_ptr) };
        if let Some(err) = take_c_string(err_ptr) {
            if !val_ptr.is_null() {
                unsafe { pn_linux_free_str(val_ptr) };
            }
            return Err(err);
        }
        if found == 0 {
            return Ok(None);
        }
        Ok(take_c_string(val_ptr))
    }

    #[cfg(target_os = "linux")]
    pub fn secret_remove(service: &str, account: &str) -> Result<(), String> {
        let s_c = CString::new(service).map_err(|_| "INVALID_ARGUMENT: NUL in service")?;
        let a_c = CString::new(account).map_err(|_| "INVALID_ARGUMENT: NUL in account")?;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { pn_linux_secret_remove(s_c.as_ptr(), a_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "HARDWARE_ERROR: Secret Service remove failed".into()))
        }
    }

    #[cfg(target_os = "linux")]
    pub fn secret_clear_service(service: &str) -> Result<(), String> {
        let s_c = CString::new(service).map_err(|_| "INVALID_ARGUMENT: NUL in service")?;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { pn_linux_secret_clear_service(s_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            Ok(())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "HARDWARE_ERROR: Secret Service clear failed".into()))
        }
    }

    #[cfg(target_os = "linux")]
    pub fn https_exchange(
        host: &str,
        port: u16,
        raw_req: &[u8],
        timeout_ms: u64,
    ) -> Result<Vec<u8>, String> {
        let h_c = CString::new(host).map_err(|_| "INVALID_ARGUMENT: NUL in host")?;
        let mut out_len: usize = 0;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let ptr = unsafe {
            pn_linux_https_exchange(
                h_c.as_ptr(),
                port,
                raw_req.as_ptr().cast::<c_char>(),
                raw_req.len(),
                timeout_ms,
                &mut out_len,
                &mut err_ptr,
            )
        };
        if let Some(err) = take_c_string(err_ptr) {
            if !ptr.is_null() {
                unsafe { pn_linux_free_bytes(ptr) };
            }
            return Err(err);
        }
        if ptr.is_null() {
            return Ok(Vec::new());
        }
        let data = unsafe { std::slice::from_raw_parts(ptr, out_len) }.to_vec();
        unsafe { pn_linux_free_bytes(ptr) };
        Ok(data)
    }

    #[cfg(target_os = "linux")]
    pub fn os_version() -> String {
        std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|s| parse_os_release_pretty_name(&s))
            .unwrap_or_else(|| "Linux".into())
    }

    #[cfg(target_os = "linux")]
    pub fn device_model() -> String {
        for path in [
            "/sys/devices/virtual/dmi/id/product_name",
            "/proc/device-tree/model",
        ] {
            if let Ok(s) = std::fs::read_to_string(path) {
                let clean = s.trim_end_matches('\0').trim();
                if !clean.is_empty() {
                    return clean.to_string();
                }
            }
        }
        "Linux PC".into()
    }

    #[cfg(target_os = "linux")]
    pub fn battery_status() -> Option<(f64, bool)> {
        let entries = std::fs::read_dir("/sys/class/power_supply").ok()?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("BAT"))
            {
                let cap = std::fs::read_to_string(p.join("capacity")).ok()?;
                let st = std::fs::read_to_string(p.join("status")).unwrap_or_default();
                if let Some(parsed) = parse_battery_sysfs(&cap, &st) {
                    return Some(parsed);
                }
            }
        }
        None
    }

    #[cfg(target_os = "linux")]
    pub fn network_status() -> (bool, String) {
        let Ok(entries) = std::fs::read_dir("/sys/class/net") else {
            return (false, "none".into());
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            let op = std::fs::read_to_string(p.join("operstate")).unwrap_or_default();
            let has_wl = p.join("wireless").exists();
            if let Some(kind) = classify_net_interface(&name, &op, has_wl) {
                return (true, kind.to_string());
            }
        }
        (false, "none".into())
    }

    #[cfg(target_os = "linux")]
    pub fn clipboard_read() -> Option<String> {
        use std::process::Command;
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            if let Ok(out) = Command::new("wl-paste").arg("--no-newline").output() {
                if out.status.success() {
                    return Some(String::from_utf8_lossy(&out.stdout).into_owned());
                }
            }
        }
        for (bin, args) in [
            ("xclip", vec!["-selection", "clipboard", "-o"]),
            ("xsel", vec!["--clipboard", "--output"]),
        ] {
            if let Ok(out) = Command::new(bin).args(&args).output() {
                if out.status.success() {
                    return Some(String::from_utf8_lossy(&out.stdout).into_owned());
                }
            }
        }
        None
    }

    #[cfg(target_os = "linux")]
    pub fn clipboard_write(text: &str) -> bool {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let try_pipe = |bin: &str, args: &[&str]| -> bool {
            let Ok(mut child) = Command::new(bin)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                return false;
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            child.wait().map(|s| s.success()).unwrap_or(false)
        };
        if std::env::var_os("WAYLAND_DISPLAY").is_some() && try_pipe("wl-copy", &[]) {
            return true;
        }
        try_pipe("xclip", &["-selection", "clipboard"])
            || try_pipe("xsel", &["--clipboard", "--input"])
    }

    #[cfg(target_os = "linux")]
    pub fn alert(title: &str, message: &str) {
        use std::process::Command;
        let _ = Command::new("zenity")
            .args(["--info", "--title", title, "--text", message])
            .status()
            .or_else(|_| {
                Command::new("kdialog")
                    .args(["--title", title, "--msgbox", message])
                    .status()
            });
    }

    #[cfg(target_os = "linux")]
    pub fn pick_file(save: bool) -> Option<String> {
        use std::process::Command;
        let zenity_arg = if save {
            ["--file-selection", "--save"].as_slice()
        } else {
            ["--file-selection"].as_slice()
        };
        if let Ok(out) = Command::new("zenity").args(zenity_arg).output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        let kdialog_arg = if save {
            "--getsavefilename"
        } else {
            "--getopenfilename"
        };
        if let Ok(out) = Command::new("kdialog").arg(kdialog_arg).output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        None
    }

    #[cfg(target_os = "linux")]
    pub fn notify(title: &str, body: &str) -> Result<(), String> {
        let a_c = CString::new("PingNative").unwrap_or_default();
        let s_c = CString::new(title.replace('\0', "")).unwrap_or_default();
        let b_c = CString::new(body.replace('\0', "")).unwrap_or_default();
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc =
            unsafe { pn_linux_notify_dbus(a_c.as_ptr(), s_c.as_ptr(), b_c.as_ptr(), &mut err_ptr) };
        if rc == 0 {
            return Ok(());
        }
        let err = take_c_string(err_ptr)
            .unwrap_or_else(|| "UNAVAILABLE: Linux notification service unavailable".into());
        if std::process::Command::new("notify-send")
            .args([title, body])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return Ok(());
        }
        Err(err)
    }

    #[cfg(target_os = "linux")]
    pub fn pick_files(mode: i32) -> Option<String> {
        use std::process::Command;
        if mode <= 1 {
            return pick_file(mode == 1);
        }
        let z_args: &[&str] = match mode {
            2 => &["--file-selection", "--multiple", "--separator=\n"],
            3 => &["--file-selection", "--directory"],
            _ => &["--file-selection"],
        };
        if let Ok(out) = Command::new("zenity").args(z_args).output() {
            if out.status.success() {
                let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !raw.is_empty() {
                    if mode == 2 {
                        let arr: Vec<String> = raw
                            .lines()
                            .filter(|s| !s.trim().is_empty())
                            .map(super::json_escape)
                            .collect();
                        return Some(format!("[{}]", arr.join(",")));
                    }
                    return Some(raw);
                }
            }
        }
        if mode == 3 {
            if let Ok(out) = Command::new("kdialog")
                .arg("--getexistingdirectory")
                .output()
            {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
        None
    }

    #[cfg(target_os = "linux")]
    pub fn camera_probe() -> Result<String, String> {
        let mut buf = vec![0u8; 512];
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let rc = unsafe {
            pn_linux_camera_probe(buf.as_mut_ptr().cast::<c_char>(), buf.len(), &mut err_ptr)
        };
        if rc == 0 {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            Ok(String::from_utf8_lossy(&buf[..end]).into_owned())
        } else {
            Err(take_c_string(err_ptr)
                .unwrap_or_else(|| "UNAVAILABLE: No V4L2 camera device found".into()))
        }
    }

    #[cfg(target_os = "linux")]
    pub fn bluez_is_enabled() -> bool {
        let has_hci = std::fs::read_dir("/sys/class/bluetooth")
            .ok()
            .and_then(|mut it| it.next())
            .is_some();
        if has_hci {
            return true;
        }
        let svc = CString::new("org.bluez").unwrap_or_default();
        unsafe { pn_linux_dbus_has_service(svc.as_ptr(), 1) != 0 }
    }

    #[cfg(target_os = "linux")]
    pub fn bluez_scan() -> Result<String, String> {
        if !bluez_is_enabled() {
            return Err("UNAVAILABLE: BlueZ service or Bluetooth controller not available".into());
        }
        let out = std::process::Command::new("bluetoothctl")
            .args(["devices"])
            .output()
            .map_err(|e| format!("UNAVAILABLE: bluetoothctl unavailable ({e})"))?;
        if !out.status.success() {
            return Err("HARDWARE_ERROR: Failed querying BlueZ devices".into());
        }
        let mut items = Vec::new();
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Some(rest) = line.strip_prefix("Device ") {
                let mut parts = rest.splitn(2, ' ');
                let id = parts.next().unwrap_or("");
                let name = parts.next().unwrap_or("Bluetooth Device");
                if !id.is_empty() {
                    items.push(format!(
                        "{{\"id\":{},\"name\":{},\"connected\":false}}",
                        super::json_escape(id),
                        super::json_escape(name)
                    ));
                }
            }
        }
        Ok(format!("[{}]", items.join(",")))
    }

    #[cfg(target_os = "linux")]
    pub fn biometrics_available() -> bool {
        let svc = CString::new("net.reactivated.Fprint").unwrap_or_default();
        unsafe { pn_linux_dbus_has_service(svc.as_ptr(), 1) != 0 }
    }

    #[cfg(target_os = "linux")]
    pub fn biometrics_authenticate() -> Result<(), String> {
        if !biometrics_available() {
            return Err("UNAVAILABLE: fprintd biometric daemon not active on system D-Bus".into());
        }
        let status = std::process::Command::new("fprintd-verify")
            .status()
            .map_err(|e| format!("UNAVAILABLE: fprintd-verify unavailable ({e})"))?;
        if status.success() {
            Ok(())
        } else {
            Err("PERMISSION_DENIED: Fingerprint verification did not succeed".into())
        }
    }

    #[cfg(target_os = "linux")]
    fn audio_pid_lock() -> &'static std::sync::Mutex<Option<u32>> {
        static PID: std::sync::OnceLock<std::sync::Mutex<Option<u32>>> = std::sync::OnceLock::new();
        PID.get_or_init(|| std::sync::Mutex::new(None))
    }

    #[cfg(target_os = "linux")]
    pub fn audio_play(path: &str) -> Result<(), String> {
        let p = path.trim();
        if p.is_empty() || (!p.starts_with("http") && !std::path::Path::new(p).exists()) {
            return Err(format!("INVALID_ARGUMENT: Audio file not found at {p}"));
        }
        for bin in ["pw-play", "paplay", "aplay"] {
            if let Ok(child) = std::process::Command::new(bin)
                .arg(p)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            {
                if let Ok(mut g) = audio_pid_lock().lock() {
                    *g = Some(child.id());
                }
                return Ok(());
            }
        }
        Err("UNAVAILABLE: Neither pw-play, paplay, nor aplay found for Linux audio playback".into())
    }

    #[cfg(target_os = "linux")]
    pub fn audio_stop() -> bool {
        if let Ok(mut g) = audio_pid_lock().lock() {
            if let Some(pid) = g.take() {
                let _ = std::process::Command::new("kill")
                    .arg(pid.to_string())
                    .status();
            }
        }
        true
    }

    #[cfg(target_os = "linux")]
    pub fn audio_record_start(path: &str) -> Result<(), String> {
        let out_path = if path.trim().is_empty() {
            std::env::temp_dir()
                .join("pingnative_linux_mic.wav")
                .to_string_lossy()
                .into_owned()
        } else {
            path.trim().to_string()
        };
        for bin in ["pw-record", "arecord"] {
            if let Ok(child) = std::process::Command::new(bin)
                .arg(&out_path)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            {
                if let Ok(mut g) = audio_pid_lock().lock() {
                    *g = Some(child.id());
                }
                return Ok(());
            }
        }
        Err("UNAVAILABLE: Neither pw-record nor arecord found for Linux audio capture".into())
    }

    #[cfg(target_os = "linux")]
    pub fn audio_record_stop() -> Result<String, String> {
        let _ = audio_stop();
        let out_path = std::env::temp_dir()
            .join("pingnative_linux_mic.wav")
            .to_string_lossy()
            .into_owned();
        Ok(format!(
            "{{\"uri\":{},\"mimeType\":\"audio/wav\"}}",
            super::json_escape(&out_path)
        ))
    }

    #[cfg(target_os = "linux")]
    pub fn share(target: &str) -> Result<(), String> {
        let t = target.trim();
        if t.is_empty() {
            return Err("INVALID_ARGUMENT: Share content required".into());
        }
        let st = std::process::Command::new("xdg-open")
            .arg(t)
            .status()
            .map_err(|e| format!("UNAVAILABLE: xdg-open unavailable ({e})"))?;
        if st.success() {
            Ok(())
        } else {
            Err("HARDWARE_ERROR: xdg-open failed".into())
        }
    }

    #[cfg(target_os = "linux")]
    pub fn background_begin(task_id: &str) -> Result<(), String> {
        if task_id.trim().is_empty() {
            return Err("INVALID_ARGUMENT: Background task ID required".into());
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub fn background_end(_task_id: &str) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honest_capability_flags_separate_support_from_implementation() {
        // Android NFC remains unimplemented while haptics & camera capture ARE wired cleanly.
        let android_nfc = get_module_capabilities(CompileTarget::Android, "nfc");
        assert!(android_nfc.supported);
        assert!(!android_nfc.implemented);
        assert!(!android_nfc.available);

        // Haptics and camera capture on Android are implemented.
        let android_haptics = get_module_capabilities(CompileTarget::Android, "haptics");
        assert!(android_haptics.supported);
        assert!(android_haptics.implemented);
        assert!(android_haptics.available);
        assert!(get_method_capabilities(CompileTarget::Android, "camera", "capture").implemented);

        // Web secureStorage is not Keychain/Keystore encrypted.
        let web_sec = get_module_capabilities(CompileTarget::Web, "secureStorage");
        assert!(!web_sec.supported);
        assert!(!web_sec.available);

        // macOS and Linux implement core & hardware OS services while honestly reporting
        // false for unavailable hardware/adapters (e.g. desktop haptics, Linux/Windows geolocation).
        assert!(is_module_available(CompileTarget::MacOS, "clipboard"));
        assert!(!is_module_available(CompileTarget::MacOS, "haptics"));
        assert!(is_module_available(CompileTarget::Linux, "clipboard"));
        assert!(is_module_available(CompileTarget::Linux, "secureStorage"));
        assert!(is_module_available(CompileTarget::Linux, "fetch"));
        assert!(!is_module_available(CompileTarget::Linux, "haptics"));
        assert!(!is_module_available(CompileTarget::Linux, "geolocation"));
    }

    #[test]
    fn linux_sysfs_parsers_and_os_release_are_accurate() {
        let os_rel = "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n";
        assert_eq!(
            linux::parse_os_release_pretty_name(os_rel).as_deref(),
            Some("Ubuntu 24.04.1 LTS")
        );
        assert_eq!(
            linux::parse_battery_sysfs("87\n", "Discharging\n"),
            Some((0.87, false))
        );
        assert_eq!(
            linux::parse_battery_sysfs("100\n", "Charging\n"),
            Some((1.0, true))
        );
        assert_eq!(linux::classify_net_interface("lo", "up", false), None);
        assert_eq!(
            linux::classify_net_interface("wlan0", "up", true),
            Some("wifi")
        );
        assert_eq!(
            linux::classify_net_interface("eth0", "up", false),
            Some("ethernet")
        );
    }

    #[test]
    fn async_request_queue_resolves_and_cancels_cleanly() {
        let os = OsInfo::for_current_process();
        let mut rt = NativeRuntime::default();
        let req1 = rt.enqueue("clipboard", "read", "", Some(0));
        assert_eq!(rt.in_flight_count(), 1);
        let calls = rt.drain_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].request_id, req1);

        let resolved = rt.resolve_async(req1, true, StateValue::Text("hello".into()), None);
        assert_eq!(resolved, Some((Some(0), StateValue::Text("hello".into()))));
        assert_eq!(rt.in_flight_count(), 0);
        assert_eq!(rt.clipboard_text, "hello");

        let req2 = rt.enqueue("dialog", "prompt", "Enter:", Some(1));
        assert!(rt.cancel_async(req2));
        assert_eq!(rt.in_flight_count(), 0);

        let req3 = rt.enqueue("http", "fetch", "https://example.com", Some(2));
        assert_eq!(
            rt.call_module(&os, "http", "cancel", &format!("pn_req_{req3}")),
            StateValue::Bool(true)
        );
        assert_eq!(rt.in_flight_count(), 0);
        let _ = os;
    }

    #[test]
    fn windows_haptics_toast_and_method_capabilities_are_honest() {
        // Windows MessageBeep is audio feedback, not haptics; toast sets last_status only;
        // network/geolocation/camera remain unimplemented on Win32 while filePicker/audioPlayer/biometrics ARE wired.
        assert!(!is_module_available(CompileTarget::Windows, "haptics"));
        assert!(!is_module_available(CompileTarget::Windows, "toast"));
        assert!(!is_module_available(CompileTarget::Windows, "network"));
        assert!(!is_module_available(CompileTarget::Windows, "geolocation"));
        assert!(!is_module_available(CompileTarget::Windows, "camera"));
        assert!(!is_module_available(CompileTarget::Windows, "bluetoothLE"));
        assert!(!is_module_available(
            CompileTarget::Windows,
            "notifications"
        ));
        assert!(
            get_method_capabilities(CompileTarget::Windows, "bluetooth", "isEnabled").implemented
        );
        assert!(!get_method_capabilities(CompileTarget::Windows, "bluetooth", "scan").implemented);
        assert!(
            get_method_capabilities(CompileTarget::Windows, "biometrics", "getBiometryType")
                .implemented
        );
        assert!(
            !get_method_capabilities(CompileTarget::Windows, "biometrics", "authenticate")
                .implemented
        );
        assert!(!get_method_capabilities(CompileTarget::Linux, "camera", "capture").implemented);
        assert!(get_method_capabilities(CompileTarget::Linux, "audioPlayer", "play").implemented);
        assert!(!get_method_capabilities(CompileTarget::Linux, "audioPlayer", "seek").implemented);
        assert!(
            get_method_capabilities(CompileTarget::Windows, "filePicker", "pickFile").available
        );
        assert!(get_method_capabilities(CompileTarget::Windows, "audioPlayer", "play").available);

        // Method-level capability distinguishes dialog.alert from unimplemented dialog.confirm.
        assert!(get_method_capabilities(CompileTarget::Windows, "dialog", "alert").available);
        assert!(!get_method_capabilities(CompileTarget::Windows, "dialog", "confirm").available);
        assert!(get_method_capabilities(CompileTarget::Android, "camera", "capture").available);
        assert!(!get_method_capabilities(CompileTarget::Ios, "bluetooth", "connect").available);
        assert!(get_method_capabilities(CompileTarget::Ios, "network", "getStatus").available);
    }

    #[test]
    fn filesystem_uses_real_sandboxed_files_not_kv_stor() {
        let tmp = std::env::temp_dir().join(format!("pingnative_fs_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let mut rt = NativeRuntime::default();
        let os = OsInfo::for_current_process();
        // Fails honestly when files_root is uninitialized:
        assert_eq!(
            rt.call_module(&os, "filesystem", "writeFile", "a.txt|hi"),
            StateValue::Bool(false)
        );

        rt.files_root = Some(tmp.clone());
        assert_eq!(
            rt.call_module(&os, "filesystem", "writeFile", "notes/hello.txt|world"),
            StateValue::Bool(true)
        );
        assert_eq!(
            rt.call_module(&os, "filesystem", "exists", "notes/hello.txt"),
            StateValue::Bool(true)
        );
        assert_eq!(
            rt.call_module(&os, "filesystem", "readFile", "notes/hello.txt"),
            StateValue::Text("world".into())
        );
        assert_eq!(
            rt.call_module(&os, "filesystem", "listDir", "notes"),
            StateValue::Text("hello.txt".into())
        );
        // Reject directory traversal:
        assert_eq!(
            rt.call_module(&os, "filesystem", "writeFile", "../escape.txt|bad"),
            StateValue::Bool(false)
        );
        assert_eq!(
            rt.call_module(&os, "filesystem", "deleteFile", "notes/hello.txt"),
            StateValue::Bool(true)
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn http_fetch_extracts_json_and_reports_errors() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(2).flatten() {
                let mut s = stream;
                let mut buf = [0u8; 512];
                let _ = s.read(&mut buf);
                let text = String::from_utf8_lossy(&buf);
                let resp = if text.contains("/err") {
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfail"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 27\r\nConnection: close\r\n\r\n{\"name\":\"Acme\",\"count\":42}"
                };
                let _ = s.write_all(resp.as_bytes());
            }
        });

        let ok_body = http_fetch_arg(&format!("http://127.0.0.1:{port}/ok")).expect("200 OK");
        assert_eq!(json_extract_field(&ok_body, "name"), "Acme");
        assert_eq!(json_extract_field(&ok_body, "count"), "42");

        let err = http_fetch_arg(&format!("http://127.0.0.1:{port}/err")).expect_err("500 error");
        assert!(err.contains("HTTP 500"));
    }

    #[test]
    fn filesystem_blocks_traversal_and_symlink_escapes() {
        let base = std::env::temp_dir().join(format!("pingnative_fs_sec_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("sandbox_files");
        let outside_dir = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();
        let outside_secret = outside_dir.join("secret.txt");
        std::fs::write(&outside_secret, "TOP_SECRET").unwrap();

        let rt = NativeRuntime {
            files_root: Some(root.clone()),
            ..Default::default()
        };

        assert!(rt.fs_write("../pwn.txt", "x").is_err());
        assert!(rt.fs_write("nested/../../pwn.txt", "x").is_err());
        assert!(rt.fs_read("/etc/passwd").is_err());
        assert!(rt.fs_read("C:\\Windows\\win.ini").is_err());

        // Attempt symlink escape (only runs if host OS allows creating symlinks cleanly).
        let link_path = root.join("escape_link.txt");
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&outside_secret, &link_path).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&outside_secret, &link_path).is_ok();
        if linked {
            assert!(rt.fs_read("escape_link.txt").is_err());
            assert!(rt.fs_write("escape_link.txt", "overwrite").is_err());
            assert!(!rt.fs_exists("escape_link.txt"));
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_dpapi_secure_storage_encrypts_and_rejects_tampering() {
        let base =
            std::env::temp_dir().join(format!("pingnative_dpapi_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let rt = NativeRuntime {
            secure_root: Some(base.clone()),
            ..Default::default()
        };

        let secret = "jwt_eyJhbGciOiJIUzI1NiJ9_top_secret";
        rt.secure_set("auth_token", secret)
            .expect("Windows DPAPI secure_set must succeed");
        assert!(rt.secure_has("auth_token"));
        assert_eq!(
            rt.secure_get("auth_token").unwrap().as_deref(),
            Some(secret)
        );

        // Ensure ciphertext on disk never contains the plaintext secret.
        let disk_files: Vec<_> = std::fs::read_dir(&base)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(disk_files.len(), 1);
        let raw_bytes = std::fs::read(disk_files[0].path()).unwrap();
        assert!(!raw_bytes
            .windows(secret.len())
            .any(|w| w == secret.as_bytes()));

        // Tampering with ciphertext must fail instead of returning corrupted/plaintext data.
        std::fs::write(disk_files[0].path(), b"corrupted_cipher").unwrap();
        assert!(rt.secure_get("auth_token").is_err());

        assert!(rt.secure_remove("auth_token").is_ok());
        assert!(!rt.secure_has("auth_token"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_capabilities_and_safe_failures_are_honest() {
        let os = OsInfo::for_current_process();
        let mut rt = NativeRuntime::default();

        for mod_name in [
            "device",
            "battery",
            "fetch",
            "filesystem",
            "secureStorage",
            "clipboard",
            "dialog",
            "filePicker",
            "microphone",
            "audioPlayer",
            "backgroundTask",
            "permissions",
        ] {
            let caps = rt.module_capabilities(&os, mod_name);
            assert!(
                caps.implemented,
                "expected {mod_name} implemented on Windows"
            );
        }

        // Unimplemented modules/methods fail honestly rather than stubbing success.
        for pending in [
            "notifications",
            "bluetoothLE",
            "geolocation",
            "camera",
            "network",
        ] {
            assert!(!is_module_available(CompileTarget::Windows, pending));
        }
        assert!(
            !get_method_capabilities(CompileTarget::Windows, "biometrics", "authenticate")
                .implemented
        );
        assert!(!get_method_capabilities(CompileTarget::Windows, "bluetooth", "scan").implemented);
        assert!(
            !get_method_capabilities(CompileTarget::Windows, "notifications", "schedule")
                .implemented
        );
        match rt.call_module(&os, "notifications", "schedule", "arg") {
            StateValue::Text(msg) => assert!(
                msg.starts_with("UNSUPPORTED:"),
                "expected UNSUPPORTED for notifications.schedule, got {msg}"
            ),
            other => panic!("expected UNSUPPORTED text, got {other:?}"),
        }

        // Missing audio file fails cleanly with INVALID_ARGUMENT without crashing.
        match rt.call_module(
            &os,
            "audioPlayer",
            "play",
            "C:\\nonexistent_pingnative_audio_12345.wav",
        ) {
            StateValue::Text(msg) => assert!(msg.starts_with("INVALID_ARGUMENT:")),
            other => panic!("expected INVALID_ARGUMENT error, got {other:?}"),
        }

        // Background task lifecycle, permissions check, and request cancellation stay clean.
        assert_eq!(
            rt.call_module(&os, "backgroundTask", "register", "win_sync"),
            StateValue::Bool(true)
        );
        assert_eq!(
            rt.call_module(&os, "backgroundTask", "finish", "win_sync"),
            StateValue::Bool(true)
        );
        let perm = rt.call_module(&os, "permissions", "check", "microphone");
        assert!(matches!(
            perm,
            StateValue::Text(ref s) if ["granted", "denied", "prompt", "unavailable"].contains(&s.as_str())
        ));
        let req = rt.enqueue_async_with_timeout(
            "fetch",
            "request",
            "https://example.com",
            None,
            None,
            None,
            500,
            1_000,
        );
        assert_eq!(
            rt.call_module(&os, "fetch", "cancel", &format!("pn_req_{req}")),
            StateValue::Bool(true)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_keychain_secure_storage_seals_isolates_and_clears() {
        let base =
            std::env::temp_dir().join(format!("pingnative_keychain_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);

        // Must fail closed when storage root is uninitialized (no plaintext fallback).
        let uninit = NativeRuntime::default();
        assert!(uninit.secure_set("auth_token", "secret").is_err());

        let rt = NativeRuntime {
            secure_root: Some(base.clone()),
            ..Default::default()
        };
        let secret = "pn_tok|alpha|β🚀_keychain_secret";
        rt.secure_set("auth_token", secret)
            .expect("macOS Keychain secure_set must succeed");
        assert!(rt.secure_has("auth_token"));
        assert_eq!(
            rt.secure_get("auth_token").unwrap().as_deref(),
            Some(secret)
        );
        // Zero plaintext vault files should exist on disk when stored in Apple Keychain.
        assert!(!base.exists());

        rt.secure_remove("auth_token").unwrap();
        assert!(!rt.secure_has("auth_token"));
        assert_eq!(rt.secure_get("auth_token").unwrap(), None);

        rt.secure_set("k1", "v1").unwrap();
        rt.secure_clear().unwrap();
        assert!(!rt.secure_has("k1"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_device_network_and_battery_adapters_report_valid_data() {
        let os_ver = macos::os_version();
        assert!(!os_ver.trim().is_empty());
        let model = macos::device_model();
        assert!(!model.trim().is_empty());
        let (_conn, net_kind) = macos::network_status();
        assert!(matches!(
            net_kind.as_str(),
            "wifi" | "ethernet" | "cellular" | "other" | "none"
        ));
        if let Some((pct, _charging)) = macos::battery_status() {
            assert!((0.0..=1.0).contains(&pct));
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "live external HTTPS check"]
    fn macos_live_https_urlsession_post() {
        let spec = r#"{"url":"https://httpbin.org/post","method":"POST","headers":{"X-PingNative-Client":"macos-aot"},"body":"{\"ok\":true}","timeoutMs":8000}"#;
        let resp = http_fetch_arg(spec).expect("live macOS NSURLSession HTTPS POST should succeed");
        assert!(resp.contains("macos-aot"));
    }

    #[test]
    fn http_fetch_supports_json_spec_headers_post_and_timeout() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for (idx, stream) in listener.incoming().take(2).enumerate() {
                if let Ok(mut s) = stream {
                    if idx == 1 {
                        std::thread::sleep(std::time::Duration::from_millis(350));
                        continue;
                    }
                    let mut buf = [0u8; 1024];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let has_auth = req.contains("Authorization: Bearer tok_123");
                    let has_body = req.contains("\"email\":\"dev@pingnative.dev\"");
                    let body = if has_auth && has_body {
                        "{\"ok\":true,\"user\":{\"name\":\"Ada\"}}"
                    } else {
                        "{\"ok\":false}"
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = s.write_all(resp.as_bytes());
                }
            }
        });

        let req_spec = format!(
            "{{\"url\":\"http://127.0.0.1:{port}/login\",\"method\":\"POST\",\"headers\":{{\"Authorization\":\"Bearer tok_123\"}},\"body\":\"{{\\\"email\\\":\\\"dev@pingnative.dev\\\"}}\"}}"
        );
        let resp = http_fetch_arg(&req_spec).expect("authenticated POST should succeed");
        let parsed = StateValue::parse_json(&resp).expect("parse structured JSON response");
        assert_eq!(parsed.get_prop("ok"), StateValue::Bool(true));
        assert_eq!(
            parsed.get_prop("user").get_prop("name"),
            StateValue::Text("Ada".into())
        );

        let timeout_spec = format!(
            "{{\"url\":\"http://127.0.0.1:{port}/slow\",\"method\":\"GET\",\"timeoutMs\":120}}"
        );
        let timeout_err = http_fetch_arg(&timeout_spec).expect_err("slow endpoint should timeout");
        assert!(
            timeout_err.contains("TIMEOUT") || timeout_err.contains("HARDWARE_ERROR"),
            "unexpected timeout error: {timeout_err}"
        );
    }

    #[test]
    fn json_kv_preserves_pipes_and_unicode_across_fs_and_secure_storage() {
        let base = std::env::temp_dir().join(format!("pn_json_kv_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut rt = NativeRuntime {
            files_root: Some(base.join("files")),
            secure_root: Some(base.join("secure")),
            ..Default::default()
        };
        let os = OsInfo::for_current_process();

        let pipe_payload = "{\"key\":\"auth_session\",\"value\":\"pn_tok|alpha|β🚀\",\"args\":[\"auth_session\",\"pn_tok|alpha|β🚀\"]}";
        assert_eq!(
            rt.call_module(&os, "secureStorage", "set", pipe_payload),
            StateValue::Bool(true)
        );
        assert_eq!(
            rt.call_module(&os, "secureStorage", "get", "auth_session"),
            StateValue::Text("pn_tok|alpha|β🚀".into())
        );

        let file_payload = "{\"key\":\"notes/pipe.txt\",\"value\":\"line1|line2|తెలుగు\",\"args\":[\"notes/pipe.txt\",\"line1|line2|తెలుగు\"]}";
        assert_eq!(
            rt.call_module(&os, "filesystem", "writeFile", file_payload),
            StateValue::Bool(true)
        );
        assert_eq!(
            rt.call_module(&os, "filesystem", "readFile", "notes/pipe.txt"),
            StateValue::Text("line1|line2|తెలుగు".into())
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn async_lifecycle_enforces_single_completion_cancel_and_timeout_sweep() {
        let mut rt = NativeRuntime::default();
        let id1 = rt.enqueue_async_with_timeout(
            "fetch",
            "get",
            "https://example.com",
            Some(0),
            Some(10),
            Some(11),
            500,
            1_000,
        );
        // First resolution succeeds once; duplicate resolution returns None
        assert!(rt
            .resolve_async_full(id1, true, StateValue::Text("ok".into()), None)
            .is_some());
        assert!(rt
            .resolve_async_full(id1, true, StateValue::Text("duplicate".into()), None)
            .is_none());

        // Cancelled call cannot resolve afterwards
        let id2 = rt.enqueue_async_with_timeout(
            "fetch",
            "get",
            "https://example.com/2",
            Some(1),
            None,
            Some(12),
            500,
            1_000,
        );
        assert!(rt.cancel_async(id2));
        assert!(rt
            .resolve_async_full(id2, true, StateValue::Text("late".into()), None)
            .is_none());

        // Timeout sweep fails expired operations cleanly and triggers reject event
        let id3 = rt.enqueue_async_with_timeout(
            "fetch",
            "get",
            "https://example.com/slow",
            Some(2),
            None,
            Some(13),
            500,
            1_000,
        );
        let id4 = rt.enqueue_async_with_timeout(
            "fetch",
            "get",
            "https://example.com/fresh",
            Some(3),
            None,
            Some(14),
            5_000,
            1_400,
        );
        let expired = rt.sweep_expired_async(1_600);
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0].0, id3);
        assert!(expired[0].3.starts_with("TIMEOUT:"));
        assert_eq!(rt.drain_deferred_events(), vec![10, 13]);
        assert_eq!(rt.in_flight_count(), 1);
        assert_eq!(rt.cancel_all_async(), 1);
        assert_eq!(rt.in_flight_count(), 0);
        assert!(rt
            .resolve_async_full(id4, true, StateValue::Text("late".into()), None)
            .is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_p0_p1_hardware_capabilities_and_safe_failure_paths() {
        let os = OsInfo::for_current_process();
        let mut rt = NativeRuntime::default();

        for mod_name in [
            "camera",
            "microphone",
            "audioPlayer",
            "geolocation",
            "bluetoothLE",
            "biometrics",
            "contacts",
            "filePicker",
            "share",
            "backgroundTask",
        ] {
            let caps = rt.module_capabilities(&os, mod_name);
            assert!(caps.implemented, "expected {mod_name} implemented on macOS");
        }

        // Classic Bluetooth RFCOMM connect stays honestly unimplemented on macOS while BLE scan is supported:
        assert!(is_method_implemented(
            CompileTarget::MacOS,
            "bluetoothLE",
            "scan"
        ));
        assert!(!is_method_implemented(
            CompileTarget::MacOS,
            "bluetooth",
            "connect"
        ));

        // Invalid audio path returns structured INVALID_ARGUMENT without crashing:
        let res = rt.call_module(
            &os,
            "audioPlayer",
            "play",
            "/tmp/definitely_missing_pingnative_audio_12345.m4a",
        );
        match res {
            StateValue::Text(msg) => assert!(msg.starts_with("INVALID_ARGUMENT:")),
            other => panic!("Expected INVALID_ARGUMENT error text, got {other:?}"),
        }

        // Background activity token lifecycle and permissions check work non-blocking:
        assert_eq!(
            rt.call_module(&os, "backgroundTask", "register", "sync_job"),
            StateValue::Bool(true)
        );
        assert_eq!(
            rt.call_module(&os, "backgroundTask", "finish", "sync_job"),
            StateValue::Bool(true)
        );
        let perm = rt.call_module(&os, "permissions", "check", "camera");
        assert!(matches!(
            perm,
            StateValue::Text(ref s) if ["granted", "denied", "prompt", "unavailable"].contains(&s.as_str())
        ));

        // Real AVAudioPlayer playback lifecycle with a valid temporary PCM WAV header:
        let wav_path = std::env::temp_dir().join(format!(
            "pingnative_audio_lifecycle_{}.wav",
            std::process::id()
        ));
        let sample_bytes: u32 = 4000;
        let riff_size: u32 = 36 + sample_bytes;
        let mut wav = Vec::with_capacity(44 + sample_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&riff_size.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&22050u32.to_le_bytes()); // sample rate
        wav.extend_from_slice(&44100u32.to_le_bytes()); // byte rate
        wav.extend_from_slice(&2u16.to_le_bytes()); // block align
        wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&sample_bytes.to_le_bytes());
        wav.resize(44 + sample_bytes as usize, 0u8);
        std::fs::write(&wav_path, &wav).expect("write wav");
        let wav_str = wav_path.to_string_lossy().to_string();
        assert_eq!(
            rt.call_module(&os, "audioPlayer", "play", &wav_str),
            StateValue::Bool(true)
        );
        assert_eq!(
            rt.call_module(&os, "audioPlayer", "seek", "0.02"),
            StateValue::Bool(true)
        );
        assert_eq!(
            rt.call_module(&os, "audioPlayer", "setVolume", "0.5"),
            StateValue::Bool(true)
        );
        assert_eq!(
            rt.call_module(&os, "audioPlayer", "pause", ""),
            StateValue::Bool(true)
        );
        assert_eq!(
            rt.call_module(&os, "audioPlayer", "stop", ""),
            StateValue::Bool(true)
        );
        let _ = std::fs::remove_file(&wav_path);
    }

    #[test]
    fn http_parser_rejects_malformed_decodes_chunked_and_redacts_secrets() {
        assert!(parse_raw_http_response(b"NOT_HTTP").is_err());
        assert!(http_fetch_arg("ftp://example.com").is_err());

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        assert_eq!(parse_raw_http_response(chunked).unwrap(), b"hello world");

        let unauthorized = b"HTTP/1.1 401 Unauthorized\r\n\r\n{\"error\":\"bad Bearer my.secret.jwt\",\"token\":\"topsecret\"}";
        let err = parse_raw_http_response(unauthorized).unwrap_err();
        assert!(err.starts_with("HTTP 401:"));
        assert!(!err.contains("my.secret.jwt"));
        assert!(!err.contains("topsecret"));
    }

    #[test]
    fn axios_preserves_headers_and_4xx_error_semantics() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock http");
        let port = listener.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                if req.starts_with("GET /ok") {
                    assert!(req.contains("x-api-key: key-99"));
                    let resp = "HTTP/1.1 200 OK\r\nX-Trace-Id: trace-77\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{\"ok\":true,\"user\":\"Ravindra\"}";
                    s.write_all(resp.as_bytes()).unwrap();
                } else {
                    let resp = "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{\"error\":\"missing\"}";
                    s.write_all(resp.as_bytes()).unwrap();
                }
            }
        });

        let mut store = crate::StateStore::new();
        store.init_slot(0, StateValue::Null);
        let ok_arg = format!(
            "{{\"url\":\"http://127.0.0.1:{port}/ok\",\"method\":\"GET\",\"headers\":{{\"x-api-key\":\"key-99\"}}}}"
        );
        store.native_call_async_chained("fetch", "axios", &ok_arg, 0, None, Some(99));
        let ok_res = store.get(0);
        assert_eq!(ok_res.get_prop("status"), StateValue::Int(200));
        assert_eq!(
            ok_res.get_prop("headers").get_prop("x-trace-id"),
            StateValue::Text("trace-77".into())
        );
        assert_eq!(
            ok_res.get_prop("data").get_prop("user"),
            StateValue::Text("Ravindra".into())
        );

        let err_arg = format!("{{\"url\":\"http://127.0.0.1:{port}/missing\",\"method\":\"GET\"}}");
        store.native_call_async_chained("fetch", "axios", &err_arg, 0, None, Some(99));
        let err_res = store.get(0);
        assert_eq!(err_res.get_prop("isAxiosError"), StateValue::Bool(true));
        assert_eq!(err_res.get_prop("status"), StateValue::Int(404));
        assert_eq!(
            err_res.get_prop("code"),
            StateValue::Text("ERR_BAD_REQUEST".into())
        );
        assert_eq!(
            err_res
                .get_prop("response")
                .get_prop("data")
                .get_prop("error"),
            StateValue::Text("missing".into())
        );

        store.native_call_async_chained(
            "fetch",
            "axios",
            r#"{"url":"http://127.0.0.1:1/cancelled","cancelled":true}"#,
            0,
            None,
            Some(99),
        );
        assert_eq!(
            store.get(0).get_prop("code"),
            StateValue::Text("ERR_CANCELED".into())
        );

        h.join().unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_tls_and_secret_service_fail_closed_under_invalid_conditions() {
        // Without a running D-Bus keyring or when key is empty, Secret Service refuses plaintext fallback
        let rt = NativeRuntime {
            secure_root: Some(std::env::temp_dir().join("pn_sec_fail_closed")),
            ..Default::default()
        };
        assert!(rt.secure_set("", "val").is_err());
        // Unreachable HTTPS host must return TLS/TIMEOUT/HARDWARE error cleanly
        assert!(http_fetch_arg("https://127.0.0.1:1/fail").is_err());
    }
}
