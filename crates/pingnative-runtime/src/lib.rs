//! PingRuntime: Zero-JS-engine reactive state and RenderNode tree runtime.

pub mod native;
pub mod os;
pub mod stor;

use pingnative_css::{parse_tag_with_classes, Color, Style};

pub use native::{
    get_method_capabilities, get_module_capabilities, http_fetch_arg, is_compile_time_unavailable,
    is_method_implemented, is_module_available, is_module_implemented, json_extract_field,
    NativeCallRequest, NativeCapabilities, NativeErrorCode, NativeRuntime, NativeSupportLevel,
    PendingAsyncCall, PermissionState,
};
pub use os::{eval_compile_time_bool, eval_compile_time_string, CompileTarget, OsInfo};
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
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(String),
}

impl StateValue {
    pub fn as_i64(&self) -> i64 {
        match self {
            StateValue::Int(v) => *v,
            StateValue::Float(v) => *v as i64,
            StateValue::Bool(v) => i64::from(*v),
            StateValue::Text(s) => s.parse().unwrap_or(0),
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            StateValue::Bool(v) => *v,
            StateValue::Int(v) => *v != 0,
            StateValue::Float(v) => *v != 0.0,
            StateValue::Text(s) => !s.is_empty(),
        }
    }

    pub fn display(&self) -> String {
        match self {
            StateValue::Int(v) => v.to_string(),
            StateValue::Float(v) => v.to_string(),
            StateValue::Bool(v) => v.to_string(),
            StateValue::Text(s) => s.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct StateStore {
    slots: Vec<StateValue>,
    dirty: bool,
    pub event_text: String,
    pub os: OsInfo,
    pub stor: Stor,
    pub native: NativeRuntime,
}

impl Default for StateStore {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            dirty: false,
            event_text: String::new(),
            os: OsInfo::default(),
            stor: Stor::with_default_dir(),
            native: NativeRuntime::default(),
        }
    }
}

impl StateStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_storage_dir(&mut self, dir: std::path::PathBuf) {
        self.native.files_root = Some(dir.join("files"));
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
        let val = self.native.call_module(&self.os, module, method, arg);
        self.dirty = true;
        val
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
        let caps = self.native.module_capabilities(&self.os, module);
        if !caps.implemented {
            let msg = format!(
                "UNSUPPORTED: native.{module}.{method} is not implemented on {}",
                caps.platform
            );
            self.native.last_error = Some(msg.clone());
            self.set(target_slot, StateValue::Text(msg));
            return 0;
        }
        // On desktop synchronous targets (like Windows clipboard/battery/fetch), resolve immediately too.
        let req_id =
            self.native
                .enqueue_with_reject(module, method, arg, Some(target_slot), reject_event);
        if self.os.target == CompileTarget::Windows {
            if module == "fetch" {
                match http_fetch_arg(arg) {
                    Ok(body) => {
                        if let Some((Some(slot), _, val)) = self.native.resolve_async_full(
                            req_id,
                            true,
                            StateValue::Text(body),
                            None,
                        ) {
                            self.set(slot, val);
                        }
                    }
                    Err(e) => {
                        if let Some((_, Some(rej_ev), _)) = self.native.resolve_async_full(
                            req_id,
                            false,
                            StateValue::Text(String::new()),
                            Some(e),
                        ) {
                            self.native.push_deferred_event(rej_ev);
                        }
                    }
                }
            } else {
                let sync_val = self.native.query_module(&self.os, module, method, arg);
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
        let val = StateValue::Text(value_text.to_string());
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
            self.dirty = true;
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EventId(pub u32);

#[derive(Debug, Clone, PartialEq)]
pub struct RenderNode {
    pub id: u32,
    pub tag: String,
    pub style: Style,
    pub text: Option<String>,
    pub on_click: Option<EventId>,
    pub input_slot: Option<usize>,
    pub on_change: Option<EventId>,
    pub on_submit: Option<EventId>,
    pub is_password: bool,
    pub placeholder: Option<String>,
    pub system_bar: Option<SystemBarStyle>,
    pub children: Vec<RenderNode>,
}

impl RenderNode {
    pub fn element(id: u32, tag: &str, class_name: &str) -> Self {
        Self {
            id,
            tag: tag.to_string(),
            style: parse_tag_with_classes(tag, class_name),
            text: None,
            on_click: None,
            input_slot: None,
            on_change: None,
            on_submit: None,
            is_password: false,
            placeholder: None,
            system_bar: None,
            children: Vec::new(),
        }
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn with_on_click(mut self, event: EventId) -> Self {
        self.on_click = Some(event);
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

    pub fn with_children(mut self, children: Vec<RenderNode>) -> Self {
        self.children = children;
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
    pub fn new(app: A) -> Self {
        let mut state = StateStore::new();
        app.init_state(&mut state);
        Self {
            app,
            state,
            cached_tree: None,
        }
    }

    pub fn set_storage_dir(&mut self, dir: std::path::PathBuf) {
        self.state.set_storage_dir(dir);
        self.app.init_state(&mut self.state);
        self.cached_tree = None;
    }

    pub fn tree(&mut self) -> &RenderNode {
        if self.cached_tree.is_none() || self.state.is_dirty() {
            self.cached_tree = Some(self.app.render(&self.state));
            self.state.clear_dirty();
        }
        self.cached_tree.as_ref().expect("tree initialized")
    }

    pub fn trigger(&mut self, event: EventId) -> bool {
        self.app.dispatch(event, &mut self.state);
        self.state.is_dirty()
    }

    pub fn poll_reload(&mut self) -> bool {
        if self.app.poll_reload(&mut self.state) {
            self.cached_tree = None;
            return true;
        }
        false
    }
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
}
