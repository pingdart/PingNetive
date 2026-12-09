//! Native Browser Compatibility Runtime (`Phase 13.6`)
//!
//! Provides zero-JS-engine native implementations of standard browser primitives
//! (`requestAnimationFrame`, `cancelAnimationFrame`, `performance.now`,
//! `ResizeObserver`, `IntersectionObserver`, `matchMedia`, `getBoundingClientRect`,
//! `getComputedStyle`, and live window metrics) bound to `PingEngine` layout and
//! frame pacing.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use pingnative_css::{parse_tag_with_classes, Color, FlexDirection, Style};

use crate::dom::{
    parse_listener_options, DomListener, DomMutationEvent, DomTree, MutationObserverEngine,
    BODY_ID, DOC_ID, HEAD_ID, HTML_ID,
};
use crate::StateValue;

pub const WIN_ID: i64 = -2;

pub type AotFnDispatcher = fn(usize, &[StateValue]) -> StateValue;

#[derive(Debug, Clone, PartialEq)]
pub struct BrowserViewport {
    pub width: f64,
    pub height: f64,
    pub device_pixel_ratio: f64,
    pub prefers_dark: bool,
    pub prefers_reduced_motion: bool,
}

impl Default for BrowserViewport {
    fn default() -> Self {
        Self {
            width: 960.0,
            height: 680.0,
            device_pixel_ratio: 1.0,
            prefers_dark: false,
            prefers_reduced_motion: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ElementLayoutSnapshot {
    pub node_id: u32,
    pub dom_id: Option<String>,
    pub tag: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub in_portal: bool,
    pub css_props: BTreeMap<String, String>,
}

impl ElementLayoutSnapshot {
    pub fn dom_rect(&self) -> StateValue {
        make_dom_rect(self.x, self.y, self.width, self.height)
    }

    pub fn computed_style_object(&self) -> StateValue {
        let mut m = BTreeMap::new();
        m.insert(
            "__type".into(),
            StateValue::Text("CSSStyleDeclaration".into()),
        );
        for (k, v) in &self.css_props {
            m.insert(k.clone(), StateValue::Text(v.clone()));
        }
        StateValue::Object(m)
    }
}

pub fn make_dom_rect(x: f64, y: f64, width: f64, height: f64) -> StateValue {
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("DOMRect".into()));
    m.insert("x".into(), StateValue::Float(x));
    m.insert("y".into(), StateValue::Float(y));
    m.insert("left".into(), StateValue::Float(x));
    m.insert("top".into(), StateValue::Float(y));
    m.insert("width".into(), StateValue::Float(width));
    m.insert("height".into(), StateValue::Float(height));
    m.insert("right".into(), StateValue::Float(x + width));
    m.insert("bottom".into(), StateValue::Float(y + height));
    StateValue::Object(m)
}

fn format_css_color(c: Color) -> String {
    if c.a == 255 {
        format!("rgb({}, {}, {})", c.r, c.g, c.b)
    } else {
        let alpha = (c.a as f64) / 255.0;
        format!("rgba({}, {}, {}, {:.3})", c.r, c.g, c.b, alpha)
    }
}

/// Converts a resolved `pingnative_css::Style` and laid-out box dimensions into
/// standard `getComputedStyle` CSS properties.
pub fn style_to_computed_props(
    tag: &str,
    style: &Style,
    rect_width: Option<f64>,
    rect_height: Option<f64>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let display = if style.display_none {
        "none"
    } else if style.display_grid || style.grid_cols > 0 {
        "grid"
    } else if style.display_flex || style.flex_direction == FlexDirection::Row || style.flex_wrap {
        "flex"
    } else if style.display_inline
        || matches!(tag, "span" | "a" | "code" | "strong" | "em" | "text")
    {
        "inline"
    } else {
        "block"
    };
    out.insert("display".into(), display.into());
    out.insert(
        "visibility".into(),
        if style.display_none {
            "hidden".into()
        } else {
            "visible".into()
        },
    );
    out.insert(
        "position".into(),
        if style.position_fixed {
            "fixed".into()
        } else if style.position_absolute {
            "absolute".into()
        } else {
            "relative".into()
        },
    );
    out.insert("zIndex".into(), style.z_index.to_string());
    out.insert("opacity".into(), format!("{:.3}", style.opacity));
    out.insert(
        "overflow".into(),
        if style.overflow_hidden {
            "hidden"
        } else {
            "visible"
        }
        .into(),
    );
    out.insert(
        "flexDirection".into(),
        match (style.flex_direction, style.flex_reverse) {
            (FlexDirection::Row, false) => "row",
            (FlexDirection::Row, true) => "row-reverse",
            (FlexDirection::Column, false) => "column",
            (FlexDirection::Column, true) => "column-reverse",
        }
        .into(),
    );
    out.insert("fontSize".into(), format!("{}px", style.font_size));
    out.insert(
        "fontWeight".into(),
        if style.font_bold { "700" } else { "400" }.into(),
    );
    if let Some(ff) = style.font_family.as_draw_family() {
        out.insert("fontFamily".into(), ff);
    }
    out.insert("color".into(), format_css_color(style.text_color));
    if let Some(bg) = style.background_color {
        out.insert("backgroundColor".into(), format_css_color(bg));
    } else {
        out.insert("backgroundColor".into(), "rgba(0, 0, 0, 0)".into());
    }
    if style.border_radius > 0.0 {
        out.insert("borderRadius".into(), format!("{}px", style.border_radius));
    }
    if style.border_width > 0.0 {
        out.insert("borderWidth".into(), format!("{}px", style.border_width));
    }
    if let Some(bc) = style.border_color {
        out.insert("borderColor".into(), format_css_color(bc));
    }
    out.insert("paddingTop".into(), format!("{}px", style.padding.top));
    out.insert("paddingRight".into(), format!("{}px", style.padding.right));
    out.insert(
        "paddingBottom".into(),
        format!("{}px", style.padding.bottom),
    );
    out.insert("paddingLeft".into(), format!("{}px", style.padding.left));
    out.insert("marginTop".into(), format!("{}px", style.margin.top));
    out.insert("marginRight".into(), format!("{}px", style.margin.right));
    out.insert("marginBottom".into(), format!("{}px", style.margin.bottom));
    out.insert("marginLeft".into(), format!("{}px", style.margin.left));
    if let Some(w) = rect_width {
        out.insert("width".into(), format!("{w}px"));
    }
    if let Some(h) = rect_height {
        out.insert("height".into(), format!("{h}px"));
    }
    out
}

#[derive(Debug, Clone)]
struct RafEntry {
    id: i64,
    cb: StateValue,
    queued_epoch: u64,
}

#[derive(Debug, Clone)]
struct ObservedTargetState {
    key: String,
    target_val: StateValue,
    last_size: Option<(f64, f64)>,
}

#[derive(Debug, Clone)]
struct ResizeObserverRecord {
    cb: StateValue,
    targets: Vec<ObservedTargetState>,
}

#[derive(Debug, Clone)]
struct IntersectionTargetState {
    key: String,
    target_val: StateValue,
    last_bucket: Option<usize>,
    last_intersecting: Option<bool>,
}

#[derive(Debug, Clone)]
struct IntersectionObserverRecord {
    cb: StateValue,
    root_margin: [f64; 4], // top, right, bottom, left
    thresholds: Vec<f64>,
    root_key: Option<String>,
    targets: Vec<IntersectionTargetState>,
    pending_records: Vec<StateValue>,
}

#[derive(Debug, Clone)]
struct MediaQueryRecord {
    query: String,
    last_matches: bool,
    listeners: Vec<StateValue>,
}

#[derive(Debug, Clone)]
struct QueuedCallback {
    cb: StateValue,
    args: Vec<StateValue>,
}

#[derive(Debug, Clone)]
pub struct CheckoutSession {
    pub id: i64,
    pub options: StateValue,
    pub handler_event: Option<u32>,
    pub handler_param_slot: Option<usize>,
    pub ondismiss_event: Option<u32>,
    pub failed_event: Option<u32>,
    pub failed_param_slot: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct CompletedCheckout {
    pub kind: String,
    pub data: StateValue,
    pub handler_event: Option<u32>,
    pub handler_param_slot: Option<usize>,
    pub ondismiss_event: Option<u32>,
    pub failed_event: Option<u32>,
    pub failed_param_slot: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct DomEventState {
    pub id: i64,
    pub event_type: String,
    pub ctor_kind: String,
    pub bubbles: bool,
    pub cancelable: bool,
    pub composed: bool,
    pub target_id: Option<i64>,
    pub current_target_id: Option<i64>,
    pub related_target_id: Option<i64>,
    pub event_phase: u8,
    pub default_prevented: bool,
    pub propagation_stopped: bool,
    pub immediate_stopped: bool,
    pub path: Vec<i64>,
    pub props: BTreeMap<String, StateValue>,
    pub timestamp_ms: f64,
}

#[derive(Debug, Clone)]
pub struct PendingMobileCheckout {
    pub id: i64,
    pub title: String,
    pub html: String,
}

pub struct BrowserHost {
    pub viewport: BrowserViewport,
    pub dom: DomTree,
    pub mutation_observers: MutationObserverEngine,
    dispatcher: Option<AotFnDispatcher>,
    frame_epoch: u64,
    next_raf_id: i64,
    raf_queue: Vec<RafEntry>,
    canceled_in_frame: Vec<i64>,
    next_obs_id: i64,
    resize_observers: BTreeMap<i64, ResizeObserverRecord>,
    intersection_observers: BTreeMap<i64, IntersectionObserverRecord>,
    next_mql_id: i64,
    media_queries: BTreeMap<i64, MediaQueryRecord>,
    elements_by_key: HashMap<String, ElementLayoutSnapshot>,
    pending_callbacks: Vec<QueuedCallback>,
    pending_mutation_deliveries: Vec<i64>,
    layout_generation: u64,
    pub razorpay_ready: bool,
    pub pending_dom_events: Vec<u32>,
    next_checkout_id: i64,
    checkout_sessions: BTreeMap<i64, CheckoutSession>,
    pub completed_checkouts: Arc<Mutex<Vec<CompletedCheckout>>>,
    pub pending_mobile_checkouts: Vec<PendingMobileCheckout>,
    pub active_mobile_sessions: BTreeMap<i64, CheckoutSession>,
    pub mobile_request_sessions: HashMap<u64, i64>,
    pub target_platform: crate::CompileTarget,
    pub window_listeners: BTreeMap<String, Vec<DomListener>>,
    next_event_id: i64,
    active_events: BTreeMap<i64, DomEventState>,
}

impl std::fmt::Debug for BrowserHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserHost")
            .field("viewport", &self.viewport)
            .field("dom_nodes", &self.dom.node_count())
            .field("frame_epoch", &self.frame_epoch)
            .field("raf_queue_len", &self.raf_queue.len())
            .field("resize_observers", &self.resize_observers.len())
            .field("intersection_observers", &self.intersection_observers.len())
            .field(
                "mutation_observers",
                &self.mutation_observers.observer_count(),
            )
            .field("layout_generation", &self.layout_generation)
            .finish()
    }
}

impl Default for BrowserHost {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserHost {
    pub fn new() -> Self {
        Self {
            viewport: BrowserViewport::default(),
            dom: DomTree::new(),
            mutation_observers: MutationObserverEngine::new(),
            dispatcher: None,
            frame_epoch: 0,
            next_raf_id: 1,
            raf_queue: Vec::new(),
            canceled_in_frame: Vec::new(),
            next_obs_id: 1,
            resize_observers: BTreeMap::new(),
            intersection_observers: BTreeMap::new(),
            next_mql_id: 1,
            media_queries: BTreeMap::new(),
            elements_by_key: HashMap::new(),
            pending_callbacks: Vec::new(),
            pending_mutation_deliveries: Vec::new(),
            layout_generation: 0,
            razorpay_ready: false,
            pending_dom_events: Vec::new(),
            next_checkout_id: 1,
            checkout_sessions: BTreeMap::new(),
            completed_checkouts: Arc::new(Mutex::new(Vec::new())),
            pending_mobile_checkouts: Vec::new(),
            active_mobile_sessions: BTreeMap::new(),
            mobile_request_sessions: HashMap::new(),
            target_platform: crate::CompileTarget::current_host(),
            window_listeners: BTreeMap::new(),
            next_event_id: 1,
            active_events: BTreeMap::new(),
        }
    }

    pub fn take_pending_dom_events(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.pending_dom_events)
    }

    pub fn take_pending_mobile_checkouts(&mut self) -> Vec<PendingMobileCheckout> {
        std::mem::take(&mut self.pending_mobile_checkouts)
    }

    pub fn take_completed_checkouts(&mut self) -> Vec<CompletedCheckout> {
        self.completed_checkouts
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    pub fn record_dom_mutations(&mut self, events: Vec<DomMutationEvent>) {
        for ev in &events {
            let scheduled = self.mutation_observers.record_event(&self.dom, ev);
            for obs_id in scheduled {
                if !self.pending_mutation_deliveries.contains(&obs_id) {
                    self.pending_mutation_deliveries.push(obs_id);
                }
            }
        }
    }

    pub fn take_pending_mutation_batches(&mut self) -> Vec<(i64, StateValue, Vec<StateValue>)> {
        let obs_ids = std::mem::take(&mut self.pending_mutation_deliveries);
        let mut out = Vec::new();
        for obs_id in obs_ids {
            if let Some((cb, records)) = self.mutation_observers.take_scheduled_batch(obs_id) {
                out.push((obs_id, cb, records));
            }
        }
        out
    }

    pub fn collect_live_fn_ids(&self, out: &mut HashSet<usize>) {
        for r in &self.raf_queue {
            collect_fn_ids_from_value(&r.cb, out);
        }
        for rec in self.resize_observers.values() {
            if !rec.targets.is_empty() {
                collect_fn_ids_from_value(&rec.cb, out);
            }
        }
        for rec in self.intersection_observers.values() {
            if !rec.targets.is_empty() {
                collect_fn_ids_from_value(&rec.cb, out);
            }
        }
        for rec in self.media_queries.values() {
            for cb in &rec.listeners {
                collect_fn_ids_from_value(cb, out);
            }
        }
        for q in &self.pending_callbacks {
            collect_fn_ids_from_value(&q.cb, out);
        }
        self.mutation_observers.collect_live_fn_ids(out);
        self.dom.collect_live_fn_ids(out);
        for list in self.window_listeners.values() {
            for l in list {
                collect_fn_ids_from_value(&l.callback, out);
            }
        }
    }

    pub fn set_dispatcher(&mut self, dispatcher: Option<AotFnDispatcher>) {
        self.dispatcher = dispatcher;
    }

    pub fn dispatcher(&self) -> Option<AotFnDispatcher> {
        self.dispatcher
    }

    pub fn pending_raf_count(&self) -> usize {
        self.raf_queue.len()
    }

    pub fn pending_callback_count(&self) -> usize {
        self.pending_callbacks.len()
    }

    pub fn request_animation_frame(&mut self, cb: StateValue) -> i64 {
        let id = self.next_raf_id;
        self.next_raf_id += 1;
        self.raf_queue.push(RafEntry {
            id,
            cb,
            queued_epoch: self.frame_epoch,
        });
        id
    }

    pub fn cancel_animation_frame(&mut self, id: i64) {
        self.raf_queue.retain(|e| e.id != id);
        if !self.canceled_in_frame.contains(&id) {
            self.canceled_in_frame.push(id);
        }
    }

    pub fn take_due_animation_frames(&mut self) -> Vec<(i64, StateValue)> {
        self.frame_epoch = self.frame_epoch.saturating_add(1);
        let run_epoch = self.frame_epoch;
        let mut due = Vec::new();
        let mut remaining = Vec::with_capacity(self.raf_queue.len());
        for entry in self.raf_queue.drain(..) {
            if entry.queued_epoch < run_epoch {
                due.push((entry.id, entry.cb));
            } else {
                remaining.push(entry);
            }
        }
        self.raf_queue = remaining;
        self.canceled_in_frame.clear();
        due
    }

    pub fn is_raf_canceled(&self, id: i64) -> bool {
        self.canceled_in_frame.contains(&id)
    }

    pub fn drain_queued_callbacks(&mut self) -> Vec<(StateValue, Vec<StateValue>)> {
        self.pending_callbacks
            .drain(..)
            .map(|c| (c.cb, c.args))
            .collect()
    }

    /// Synchronizes viewport metrics and laid-out element bounds, queueing
    /// asynchronous `ResizeObserver`, `IntersectionObserver`, and `matchMedia`
    /// notifications for genuine layout or preference changes.
    pub fn sync_layout_state(
        &mut self,
        viewport: BrowserViewport,
        snapshots: Vec<ElementLayoutSnapshot>,
    ) {
        let prev_vp = self.viewport.clone();
        self.viewport = viewport;
        self.layout_generation = self.layout_generation.saturating_add(1);
        self.elements_by_key.clear();
        for snap in snapshots {
            let id_key = snap.node_id.to_string();
            if let Some(ref did) = snap.dom_id {
                self.elements_by_key.insert(did.clone(), snap.clone());
            }
            self.elements_by_key
                .entry(snap.tag.clone())
                .or_insert_with(|| snap.clone());
            self.elements_by_key.insert(id_key, snap);
        }

        if prev_vp != self.viewport {
            for (&mql_id, rec) in &mut self.media_queries {
                let now_matches = eval_media_query(&rec.query, &self.viewport);
                if now_matches != rec.last_matches {
                    rec.last_matches = now_matches;
                    let mut ev = BTreeMap::new();
                    ev.insert(
                        "__type".into(),
                        StateValue::Text("MediaQueryListEvent".into()),
                    );
                    ev.insert("__pn_mql_id".into(), StateValue::Int(mql_id));
                    ev.insert("media".into(), StateValue::Text(rec.query.clone()));
                    ev.insert("matches".into(), StateValue::Bool(now_matches));
                    let ev_val = StateValue::Object(ev);
                    for listener in &rec.listeners {
                        self.pending_callbacks.push(QueuedCallback {
                            cb: listener.clone(),
                            args: vec![ev_val.clone()],
                        });
                    }
                }
            }
        }

        // Evaluate ResizeObservers
        let obs_ids: Vec<i64> = self.resize_observers.keys().copied().collect();
        for obs_id in obs_ids {
            let mut entries_for_obs = Vec::new();
            let Some(rec) = self.resize_observers.get_mut(&obs_id) else {
                continue;
            };
            let cb = rec.cb.clone();
            for tgt in &mut rec.targets {
                let resolved =
                    resolve_target_bounds(&self.elements_by_key, &tgt.target_val, &tgt.key);
                if let Some((x, y, w, h)) = resolved {
                    let changed = match tgt.last_size {
                        None => true,
                        Some((pw, ph)) => (w - pw).abs() > 0.01 || (h - ph).abs() > 0.01,
                    };
                    if changed {
                        tgt.last_size = Some((w, h));
                        let mut entry = BTreeMap::new();
                        entry.insert(
                            "__type".into(),
                            StateValue::Text("ResizeObserverEntry".into()),
                        );
                        entry.insert("target".into(), tgt.target_val.clone());
                        entry.insert("contentRect".into(), make_dom_rect(x, y, w, h));
                        let mut sz = BTreeMap::new();
                        sz.insert("inlineSize".into(), StateValue::Float(w));
                        sz.insert("blockSize".into(), StateValue::Float(h));
                        entry.insert(
                            "borderBoxSize".into(),
                            StateValue::Array(vec![StateValue::Object(sz.clone())]),
                        );
                        entry.insert(
                            "contentBoxSize".into(),
                            StateValue::Array(vec![StateValue::Object(sz)]),
                        );
                        entries_for_obs.push(StateValue::Object(entry));
                    }
                }
            }
            if !entries_for_obs.is_empty() {
                let obs_handle = make_resize_observer_handle(obs_id);
                self.pending_callbacks.push(QueuedCallback {
                    cb,
                    args: vec![StateValue::Array(entries_for_obs), obs_handle],
                });
            }
        }

        // Evaluate IntersectionObservers
        let int_ids: Vec<i64> = self.intersection_observers.keys().copied().collect();
        let vp_w = self.viewport.width;
        let vp_h = self.viewport.height;
        for obs_id in int_ids {
            let mut entries_for_obs = Vec::new();
            let Some(rec) = self.intersection_observers.get_mut(&obs_id) else {
                continue;
            };
            let cb = rec.cb.clone();
            let base_root = match &rec.root_key {
                Some(rk) => self
                    .elements_by_key
                    .get(rk)
                    .map(|s| (s.x, s.y, s.width, s.height))
                    .unwrap_or((0.0, 0.0, vp_w, vp_h)),
                None => (0.0, 0.0, vp_w, vp_h),
            };
            let [mt, mr, mb, ml] = rec.root_margin;
            let rx = base_root.0 - ml;
            let ry = base_root.1 - mt;
            let rw = (base_root.2 + ml + mr).max(0.0);
            let rh = (base_root.3 + mt + mb).max(0.0);
            let root_rect = (rx, ry, rw, rh);
            let thresholds = rec.thresholds.clone();

            for tgt in &mut rec.targets {
                let Some((tx, ty, tw, th)) =
                    resolve_target_bounds(&self.elements_by_key, &tgt.target_val, &tgt.key)
                else {
                    continue;
                };
                let (ix, iy, iw, ih) = rect_intersection((tx, ty, tw, th), root_rect);
                let target_area = (tw.max(0.0)) * (th.max(0.0));
                let inter_area = (iw.max(0.0)) * (ih.max(0.0));
                let ratio = if target_area > 0.0 {
                    (inter_area / target_area).clamp(0.0, 1.0)
                } else if iw > 0.0 && ih > 0.0 {
                    1.0
                } else {
                    0.0
                };
                let is_intersecting = iw > 0.0 && ih > 0.0;
                let bucket = threshold_bucket(&thresholds, ratio);
                let crossed = match (tgt.last_bucket, tgt.last_intersecting) {
                    (None, _) => true,
                    (Some(pb), Some(pi)) => pb != bucket || pi != is_intersecting,
                    _ => true,
                };
                if crossed {
                    tgt.last_bucket = Some(bucket);
                    tgt.last_intersecting = Some(is_intersecting);
                    let mut entry = BTreeMap::new();
                    entry.insert(
                        "__type".into(),
                        StateValue::Text("IntersectionObserverEntry".into()),
                    );
                    entry.insert("target".into(), tgt.target_val.clone());
                    entry.insert(
                        "time".into(),
                        StateValue::Float(crate::web_apis::js_performance_now_ms()),
                    );
                    entry.insert("isIntersecting".into(), StateValue::Bool(is_intersecting));
                    entry.insert("intersectionRatio".into(), StateValue::Float(ratio));
                    entry.insert("boundingClientRect".into(), make_dom_rect(tx, ty, tw, th));
                    entry.insert("intersectionRect".into(), make_dom_rect(ix, iy, iw, ih));
                    entry.insert("rootBounds".into(), make_dom_rect(rx, ry, rw, rh));
                    let ev_val = StateValue::Object(entry);
                    rec.pending_records.push(ev_val.clone());
                    entries_for_obs.push(ev_val);
                }
            }
            if !entries_for_obs.is_empty() {
                let obs_handle = make_intersection_observer_handle(obs_id);
                self.pending_callbacks.push(QueuedCallback {
                    cb,
                    args: vec![StateValue::Array(entries_for_obs), obs_handle],
                });
            }
        }
    }

    pub fn lookup_dom_rect(&self, target: &StateValue) -> StateValue {
        if let Some(dom_id) = extract_dom_id(target) {
            if let Some(dn) = self.dom.node(dom_id) {
                if let Some(ref attr_id) = dn.dom_id_attr {
                    if let Some(snap) = self.elements_by_key.get(attr_id) {
                        return snap.dom_rect();
                    }
                }
                if let Some(snap) = self.elements_by_key.get(&dom_id.to_string()) {
                    return snap.dom_rect();
                }
                let disp_none = dn.inline_style.get("display").map(String::as_str) == Some("none");
                if disp_none || !self.dom.is_connected(dom_id) {
                    return make_dom_rect(0.0, 0.0, 0.0, 0.0);
                }
                let x = dn
                    .inline_style
                    .get("left")
                    .and_then(|s| parse_css_px(s))
                    .unwrap_or(0.0);
                let y = dn
                    .inline_style
                    .get("top")
                    .and_then(|s| parse_css_px(s))
                    .unwrap_or(0.0);
                let cls_joined = dn.class_list.join(" ");
                let parsed = parse_tag_with_classes(&dn.tag, &cls_joined);
                let parsed_w = match parsed.width {
                    pingnative_css::Dimension::Px(px) => Some(f64::from(px)),
                    pingnative_css::Dimension::Percent(pct) => {
                        Some(self.viewport.width * f64::from(pct) / 100.0)
                    }
                    pingnative_css::Dimension::Auto => None,
                };
                let parsed_h = match parsed.height {
                    pingnative_css::Dimension::Px(px) => Some(f64::from(px)),
                    pingnative_css::Dimension::Percent(pct) => {
                        Some(self.viewport.height * f64::from(pct) / 100.0)
                    }
                    pingnative_css::Dimension::Auto => None,
                };
                let w = dn
                    .inline_style
                    .get("width")
                    .and_then(|s| parse_css_px(s))
                    .or(parsed_w)
                    .unwrap_or(if dom_id == BODY_ID || dom_id == HTML_ID {
                        self.viewport.width
                    } else {
                        0.0
                    });
                let h = dn
                    .inline_style
                    .get("height")
                    .and_then(|s| parse_css_px(s))
                    .or(parsed_h)
                    .unwrap_or(if dom_id == BODY_ID || dom_id == HTML_ID {
                        self.viewport.height
                    } else {
                        0.0
                    });
                return make_dom_rect(x, y, w, h);
            }
        }
        if let Some(key) = extract_target_key(target) {
            if let Some(snap) = self.elements_by_key.get(&key) {
                return snap.dom_rect();
            }
        }
        if let Some((x, y, w, h)) = extract_descriptor_rect(target) {
            return make_dom_rect(x, y, w, h);
        }
        make_dom_rect(0.0, 0.0, 0.0, 0.0)
    }

    pub fn lookup_computed_style(&self, target: &StateValue) -> StateValue {
        if let Some(dom_id) = extract_dom_id(target) {
            if self.dom.node(dom_id).is_some() {
                let dn = self.dom.node(dom_id).unwrap();
                let layout_rect = dn
                    .dom_id_attr
                    .as_deref()
                    .and_then(|k| self.elements_by_key.get(k))
                    .or_else(|| self.elements_by_key.get(&dom_id.to_string()))
                    .map(|s| (s.width, s.height));
                let mut m = BTreeMap::new();
                m.insert(
                    "__type".into(),
                    StateValue::Text("CSSStyleDeclaration".into()),
                );
                m.insert("__el_id".into(), StateValue::Int(dom_id));
                m.insert("__computed".into(), StateValue::Bool(true));
                for (k, v) in self.dom.computed_style_props_full(
                    dom_id,
                    layout_rect,
                    self.viewport.width as f32,
                    self.viewport.height as f32,
                    self.viewport.prefers_dark,
                    self.viewport.prefers_reduced_motion,
                ) {
                    m.insert(k, StateValue::Text(v));
                }
                return StateValue::Object(m);
            }
        }
        if let Some(key) = extract_target_key(target) {
            if let Some(snap) = self.elements_by_key.get(&key) {
                return snap.computed_style_object();
            }
        }
        let mut style_map = BTreeMap::new();
        style_map.insert(
            "__type".into(),
            StateValue::Text("CSSStyleDeclaration".into()),
        );
        let tag = match target {
            StateValue::Object(m) => m
                .get("tag")
                .or_else(|| m.get("type"))
                .map(StateValue::display)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "div".into()),
            _ => "div".into(),
        };
        let cls = match target {
            StateValue::Object(m) => m
                .get("className")
                .map(StateValue::display)
                .unwrap_or_default(),
            StateValue::Text(s) => s.clone(),
            _ => String::new(),
        };
        let parsed = parse_tag_with_classes(&tag, &cls);
        for (k, v) in style_to_computed_props(&tag, &parsed, None, None) {
            style_map.insert(k, StateValue::Text(v));
        }
        if let StateValue::Object(m) = target {
            let src = match m.get("style") {
                Some(StateValue::Object(sm)) => sm,
                _ => m,
            };
            for (k, v) in src {
                if !k.starts_with("__")
                    && !matches!(k.as_str(), "id" | "tag" | "type" | "className")
                {
                    style_map.insert(k.clone(), v.clone());
                }
            }
        }
        StateValue::Object(style_map)
    }

    pub fn match_media(&mut self, query: &str) -> StateValue {
        let matches = eval_media_query(query, &self.viewport);
        let id = self.next_mql_id;
        self.next_mql_id += 1;
        self.media_queries.insert(
            id,
            MediaQueryRecord {
                query: query.to_string(),
                last_matches: matches,
                listeners: Vec::new(),
            },
        );
        let mut m = BTreeMap::new();
        m.insert("__type".into(), StateValue::Text("MediaQueryList".into()));
        m.insert("__pn_mql_id".into(), StateValue::Int(id));
        m.insert("media".into(), StateValue::Text(query.to_string()));
        m.insert("matches".into(), StateValue::Bool(matches));
        StateValue::Object(m)
    }

    pub fn mql_add_listener(&mut self, mql_id: i64, cb: StateValue) {
        if let Some(rec) = self.media_queries.get_mut(&mql_id) {
            if !rec.listeners.contains(&cb) {
                rec.listeners.push(cb);
            }
        }
    }

    pub fn mql_remove_listener(&mut self, mql_id: i64, cb: &StateValue) {
        if let Some(rec) = self.media_queries.get_mut(&mql_id) {
            rec.listeners.retain(|c| c != cb);
        }
    }

    pub fn create_resize_observer(&mut self, cb: StateValue) -> StateValue {
        let id = self.next_obs_id;
        self.next_obs_id += 1;
        self.resize_observers.insert(
            id,
            ResizeObserverRecord {
                cb,
                targets: Vec::new(),
            },
        );
        make_resize_observer_handle(id)
    }

    pub fn resize_observer_observe(&mut self, obs_id: i64, target: StateValue) {
        let key = extract_target_key(&target).unwrap_or_else(|| target.display());
        if let Some(rec) = self.resize_observers.get_mut(&obs_id) {
            if !rec.targets.iter().any(|t| t.key == key) {
                rec.targets.push(ObservedTargetState {
                    key: key.clone(),
                    target_val: target.clone(),
                    last_size: None,
                });
            }
            if let Some((x, y, w, h)) = resolve_target_bounds(&self.elements_by_key, &target, &key)
            {
                if let Some(tgt) = rec.targets.iter_mut().find(|t| t.key == key) {
                    tgt.last_size = Some((w, h));
                }
                let mut entry = BTreeMap::new();
                entry.insert(
                    "__type".into(),
                    StateValue::Text("ResizeObserverEntry".into()),
                );
                entry.insert("target".into(), target);
                entry.insert("contentRect".into(), make_dom_rect(x, y, w, h));
                let cb = rec.cb.clone();
                self.pending_callbacks.push(QueuedCallback {
                    cb,
                    args: vec![
                        StateValue::Array(vec![StateValue::Object(entry)]),
                        make_resize_observer_handle(obs_id),
                    ],
                });
            }
        }
    }

    pub fn resize_observer_unobserve(&mut self, obs_id: i64, target: &StateValue) {
        let key = extract_target_key(target).unwrap_or_else(|| target.display());
        if let Some(rec) = self.resize_observers.get_mut(&obs_id) {
            rec.targets.retain(|t| t.key != key);
        }
    }

    pub fn resize_observer_disconnect(&mut self, obs_id: i64) {
        if let Some(rec) = self.resize_observers.get_mut(&obs_id) {
            rec.targets.clear();
        }
    }

    pub fn create_intersection_observer(
        &mut self,
        cb: StateValue,
        options: &StateValue,
    ) -> StateValue {
        let id = self.next_obs_id;
        self.next_obs_id += 1;
        let root_margin = parse_root_margin(&options.get_prop("rootMargin").display());
        let thresholds = parse_thresholds(&options.get_prop("threshold"));
        let root_key = match options.get_prop("root") {
            StateValue::Null => None,
            ref rv => extract_target_key(rv),
        };
        self.intersection_observers.insert(
            id,
            IntersectionObserverRecord {
                cb,
                root_margin,
                thresholds,
                root_key,
                targets: Vec::new(),
                pending_records: Vec::new(),
            },
        );
        make_intersection_observer_handle(id)
    }

    pub fn intersection_observer_observe(&mut self, obs_id: i64, target: StateValue) {
        let key = extract_target_key(&target).unwrap_or_else(|| target.display());
        if let Some(rec) = self.intersection_observers.get_mut(&obs_id) {
            if !rec.targets.iter().any(|t| t.key == key) {
                rec.targets.push(IntersectionTargetState {
                    key: key.clone(),
                    target_val: target.clone(),
                    last_bucket: None,
                    last_intersecting: None,
                });
            }
        }
        let vp = self.viewport.clone();
        // Force an initial intersection evaluation if target is already laid out.
        if let Some(rec) = self.intersection_observers.get_mut(&obs_id) {
            if let Some((tx, ty, tw, th)) =
                resolve_target_bounds(&self.elements_by_key, &target, &key)
            {
                let base_root = match &rec.root_key {
                    Some(rk) => self
                        .elements_by_key
                        .get(rk)
                        .map(|s| (s.x, s.y, s.width, s.height))
                        .unwrap_or((0.0, 0.0, vp.width, vp.height)),
                    None => (0.0, 0.0, vp.width, vp.height),
                };
                let [mt, mr, mb, ml] = rec.root_margin;
                let root_rect = (
                    base_root.0 - ml,
                    base_root.1 - mt,
                    (base_root.2 + ml + mr).max(0.0),
                    (base_root.3 + mt + mb).max(0.0),
                );
                let (ix, iy, iw, ih) = rect_intersection((tx, ty, tw, th), root_rect);
                let area = tw.max(0.0) * th.max(0.0);
                let inter_area = iw.max(0.0) * ih.max(0.0);
                let ratio = if area > 0.0 {
                    (inter_area / area).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let is_inter = iw > 0.0 && ih > 0.0;
                let bucket = threshold_bucket(&rec.thresholds, ratio);
                if let Some(t) = rec.targets.iter_mut().find(|t| t.key == key) {
                    t.last_bucket = Some(bucket);
                    t.last_intersecting = Some(is_inter);
                }
                let mut entry = BTreeMap::new();
                entry.insert(
                    "__type".into(),
                    StateValue::Text("IntersectionObserverEntry".into()),
                );
                entry.insert("target".into(), target);
                entry.insert(
                    "time".into(),
                    StateValue::Float(crate::web_apis::js_performance_now_ms()),
                );
                entry.insert("isIntersecting".into(), StateValue::Bool(is_inter));
                entry.insert("intersectionRatio".into(), StateValue::Float(ratio));
                entry.insert("boundingClientRect".into(), make_dom_rect(tx, ty, tw, th));
                entry.insert("intersectionRect".into(), make_dom_rect(ix, iy, iw, ih));
                entry.insert(
                    "rootBounds".into(),
                    make_dom_rect(root_rect.0, root_rect.1, root_rect.2, root_rect.3),
                );
                let ev_val = StateValue::Object(entry);
                let cb = rec.cb.clone();
                self.pending_callbacks.push(QueuedCallback {
                    cb,
                    args: vec![
                        StateValue::Array(vec![ev_val]),
                        make_intersection_observer_handle(obs_id),
                    ],
                });
            }
        }
    }

    pub fn intersection_observer_unobserve(&mut self, obs_id: i64, target: &StateValue) {
        let key = extract_target_key(target).unwrap_or_else(|| target.display());
        if let Some(rec) = self.intersection_observers.get_mut(&obs_id) {
            rec.targets.retain(|t| t.key != key);
        }
    }

    pub fn intersection_observer_disconnect(&mut self, obs_id: i64) {
        if let Some(rec) = self.intersection_observers.get_mut(&obs_id) {
            rec.targets.clear();
            rec.pending_records.clear();
        }
    }

    pub fn intersection_observer_take_records(&mut self, obs_id: i64) -> StateValue {
        let records = self
            .intersection_observers
            .get_mut(&obs_id)
            .map(|r| std::mem::take(&mut r.pending_records))
            .unwrap_or_default();
        StateValue::Array(records)
    }
}

fn make_resize_observer_handle(id: i64) -> StateValue {
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("ResizeObserver".into()));
    m.insert("__obs_id".into(), StateValue::Int(id));
    StateValue::Object(m)
}

fn make_intersection_observer_handle(id: i64) -> StateValue {
    let mut m = BTreeMap::new();
    m.insert(
        "__type".into(),
        StateValue::Text("IntersectionObserver".into()),
    );
    m.insert("__obs_id".into(), StateValue::Int(id));
    StateValue::Object(m)
}

fn extract_target_key(v: &StateValue) -> Option<String> {
    match v {
        StateValue::Object(m) => {
            if let Some(id) = m.get("__el_id").or_else(|| m.get("id")) {
                let s = id.display();
                if !s.is_empty() {
                    return Some(s);
                }
            }
            if let Some(ref_val) = m.get("current") {
                return extract_target_key(ref_val);
            }
            if let Some(tag) = m.get("tag").or_else(|| m.get("tagName")) {
                let s = tag.display();
                if !s.is_empty() {
                    return Some(s);
                }
            }
            None
        }
        StateValue::Int(n) => Some(n.to_string()),
        StateValue::Text(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn extract_descriptor_rect(v: &StateValue) -> Option<(f64, f64, f64, f64)> {
    let StateValue::Object(m) = v else {
        return None;
    };
    let has_dims = m.contains_key("width")
        || m.contains_key("height")
        || m.contains_key("clientWidth")
        || m.contains_key("clientHeight")
        || m.contains_key("x")
        || m.contains_key("y");
    if !has_dims {
        return None;
    }
    let x = m
        .get("x")
        .or_else(|| m.get("left"))
        .map(StateValue::as_f64)
        .unwrap_or(0.0);
    let y = m
        .get("y")
        .or_else(|| m.get("top"))
        .map(StateValue::as_f64)
        .unwrap_or(0.0);
    let w = m
        .get("width")
        .or_else(|| m.get("clientWidth"))
        .map(StateValue::as_f64)
        .unwrap_or(0.0);
    let h = m
        .get("height")
        .or_else(|| m.get("clientHeight"))
        .map(StateValue::as_f64)
        .unwrap_or(0.0);
    Some((x, y, w, h))
}

fn resolve_target_bounds(
    elements_by_key: &HashMap<String, ElementLayoutSnapshot>,
    target: &StateValue,
    key: &str,
) -> Option<(f64, f64, f64, f64)> {
    if let Some(snap) = elements_by_key.get(key) {
        return Some((snap.x, snap.y, snap.width, snap.height));
    }
    extract_descriptor_rect(target)
}

fn rect_intersection(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    let left = a.0.max(b.0);
    let top = a.1.max(b.1);
    let right = (a.0 + a.2).min(b.0 + b.2);
    let bottom = (a.1 + a.3).min(b.1 + b.3);
    if right <= left || bottom <= top {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (left, top, right - left, bottom - top)
    }
}

fn parse_thresholds(val: &StateValue) -> Vec<f64> {
    let mut out = match val {
        StateValue::Array(items) if !items.is_empty() => items
            .iter()
            .map(|x| x.as_f64().clamp(0.0, 1.0))
            .collect::<Vec<_>>(),
        StateValue::Int(n) => vec![(*n as f64).clamp(0.0, 1.0)],
        StateValue::Float(f) => vec![f.clamp(0.0, 1.0)],
        _ => vec![0.0],
    };
    out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    out.dedup();
    out
}

fn threshold_bucket(thresholds: &[f64], ratio: f64) -> usize {
    let mut count = 0;
    for &t in thresholds {
        if (t == 0.0 && ratio > 0.0) || (t > 0.0 && ratio >= t) {
            count += 1;
        }
    }
    count
}

fn parse_root_margin(raw: &str) -> [f64; 4] {
    let parts: Vec<f64> = raw
        .split_whitespace()
        .filter_map(|p| p.trim_end_matches("px").parse::<f64>().ok())
        .collect();
    match parts.as_slice() {
        [a] => [*a, *a, *a, *a],
        [v, h] => [*v, *h, *v, *h],
        [t, h, b] => [*t, *h, *b, *h],
        [t, r, b, l, ..] => [*t, *r, *b, *l],
        _ => [0.0, 0.0, 0.0, 0.0],
    }
}

pub fn eval_media_query(query: &str, vp: &BrowserViewport) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    for branch in q.split(',') {
        if eval_media_branch(branch, vp) {
            return true;
        }
    }
    false
}

fn parse_css_px(raw: &str) -> Option<f64> {
    let s = raw.trim().to_ascii_lowercase();
    if let Some(num) = s.strip_suffix("px") {
        num.trim().parse::<f64>().ok()
    } else if let Some(num) = s.strip_suffix("rem") {
        num.trim().parse::<f64>().ok().map(|v| v * 16.0)
    } else if let Some(num) = s.strip_suffix("em") {
        num.trim().parse::<f64>().ok().map(|v| v * 16.0)
    } else {
        s.parse::<f64>().ok()
    }
}

fn eval_media_branch(branch: &str, vp: &BrowserViewport) -> bool {
    let mut b = branch.trim().to_ascii_lowercase();
    let negated = if let Some(rest) = b.strip_prefix("not ") {
        b = rest.trim().to_string();
        true
    } else {
        false
    };
    if let Some(rest) = b.strip_prefix("only ") {
        b = rest.trim().to_string();
    }
    let mut matches = true;
    for part in b.split("and") {
        let p = part
            .trim()
            .trim_start_matches('(')
            .trim_end_matches(')')
            .trim();
        if p.is_empty() || matches!(p, "all" | "screen") {
            continue;
        }
        if matches!(p, "print" | "speech") {
            matches = false;
            continue;
        }
        if let Some(rest) = p.strip_prefix("min-width:") {
            if let Some(px) = parse_css_px(rest) {
                matches &= vp.width >= px;
            }
        } else if let Some(rest) = p.strip_prefix("max-width:") {
            if let Some(px) = parse_css_px(rest) {
                matches &= vp.width <= px;
            }
        } else if let Some(rest) = p.strip_prefix("width:") {
            if let Some(px) = parse_css_px(rest) {
                matches &= (vp.width - px).abs() < 0.5;
            }
        } else if let Some(rest) = p.strip_prefix("min-height:") {
            if let Some(px) = parse_css_px(rest) {
                matches &= vp.height >= px;
            }
        } else if let Some(rest) = p.strip_prefix("max-height:") {
            if let Some(px) = parse_css_px(rest) {
                matches &= vp.height <= px;
            }
        } else if let Some(rest) = p.strip_prefix("orientation:") {
            let is_landscape = vp.width >= vp.height;
            matches &= match rest.trim() {
                "landscape" => is_landscape,
                "portrait" => !is_landscape,
                _ => false,
            };
        } else if let Some(rest) = p
            .strip_prefix("min-device-pixel-ratio:")
            .or_else(|| p.strip_prefix("-webkit-min-device-pixel-ratio:"))
        {
            if let Ok(r) = rest.trim().parse::<f64>() {
                matches &= vp.device_pixel_ratio >= r;
            }
        } else if let Some(rest) = p.strip_prefix("min-resolution:") {
            let cleaned = rest.trim().trim_end_matches("dppx").trim();
            if let Ok(r) = cleaned.parse::<f64>() {
                matches &= vp.device_pixel_ratio >= r;
            }
        } else if let Some(rest) = p.strip_prefix("prefers-color-scheme:") {
            let expected_dark = rest.trim() == "dark";
            let expected_light = rest.trim() == "light";
            matches &= if expected_dark {
                vp.prefers_dark
            } else if expected_light {
                !vp.prefers_dark
            } else {
                false
            };
        } else if let Some(rest) = p.strip_prefix("prefers-reduced-motion:") {
            matches &= match rest.trim() {
                "reduce" => vp.prefers_reduced_motion,
                "no-preference" => !vp.prefers_reduced_motion,
                _ => false,
            };
        }
    }
    if negated {
        !matches
    } else {
        matches
    }
}

/// High-resolution monotonic clock in milliseconds backing `performance.now()`.
pub fn monotonic_now_ms() -> f64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let start = EPOCH.get_or_init(Instant::now);
    start.elapsed().as_secs_f64() * 1000.0
}

thread_local! {
    static ACTIVE_HOST: RefCell<Vec<Arc<Mutex<BrowserHost>>>> = const { RefCell::new(Vec::new()) };
    static ACTIVE_EXTRA_ROOTS: RefCell<Vec<HashSet<usize>>> = const { RefCell::new(Vec::new()) };
    static FALLBACK_THREAD_HOST: Arc<Mutex<BrowserHost>> = Arc::new(Mutex::new(BrowserHost::new()));
}

/// RAII scope supplying external closure root IDs (e.g. `StateStore` slots/refs)
/// while native AOT closures execute or allocate.
pub struct StateRootsScope {
    pushed: bool,
}

impl StateRootsScope {
    pub fn enter(roots: HashSet<usize>) -> Self {
        ACTIVE_EXTRA_ROOTS.with(|stack| stack.borrow_mut().push(roots));
        Self { pushed: true }
    }
}

impl Drop for StateRootsScope {
    fn drop(&mut self) {
        if self.pushed {
            ACTIVE_EXTRA_ROOTS.with(|stack| {
                let _ = stack.borrow_mut().pop();
            });
        }
    }
}

pub fn aot_live_fn_ids() -> HashSet<usize> {
    let mut out = HashSet::new();
    with_current_browser(|h| h.collect_live_fn_ids(&mut out));
    ACTIVE_EXTRA_ROOTS.with(|stack| {
        for r in stack.borrow().iter() {
            out.extend(r.iter().copied());
        }
    });
    out
}

/// RAII scope binding a `BrowserHost` to the current thread while an app renders,
/// dispatches events, or steps animation frames.
pub struct BrowserContextScope {
    pushed: bool,
}

impl BrowserContextScope {
    pub fn enter(host: Arc<Mutex<BrowserHost>>) -> Self {
        ACTIVE_HOST.with(|stack| stack.borrow_mut().push(host));
        Self { pushed: true }
    }
}

impl Drop for BrowserContextScope {
    fn drop(&mut self) {
        if self.pushed {
            ACTIVE_HOST.with(|stack| {
                let _ = stack.borrow_mut().pop();
            });
        }
    }
}

/// RAII scope temporarily installing an AOT function dispatcher on the current `BrowserHost`.
pub struct AotDispatcherScope {
    host: Arc<Mutex<BrowserHost>>,
    prev: Option<AotFnDispatcher>,
}

impl AotDispatcherScope {
    pub fn enter(dispatcher: AotFnDispatcher) -> Self {
        let host = current_browser_host();
        let prev = if let Ok(mut guard) = host.lock() {
            let p = guard.dispatcher();
            guard.set_dispatcher(Some(dispatcher));
            p
        } else {
            None
        };
        Self { host, prev }
    }
}

impl Drop for AotDispatcherScope {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.host.lock() {
            guard.set_dispatcher(self.prev);
        }
    }
}

pub fn current_browser_host() -> Arc<Mutex<BrowserHost>> {
    ACTIVE_HOST.with(|stack| {
        if let Some(top) = stack.borrow().last() {
            Arc::clone(top)
        } else {
            FALLBACK_THREAD_HOST.with(Arc::clone)
        }
    })
}

pub fn with_current_browser<F, R>(f: F) -> R
where
    F: FnOnce(&mut BrowserHost) -> R,
{
    let host = current_browser_host();
    let mut guard = host.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

fn invoke_aot_callback(dispatcher: Option<AotFnDispatcher>, cb: &StateValue, args: &[StateValue]) {
    let Some(disp) = dispatcher else {
        return;
    };
    if let StateValue::Text(tag) = cb {
        if let Some(id) = tag
            .strip_prefix("__ping_fn__:")
            .or_else(|| tag.strip_prefix("__pn_fn:"))
            .and_then(|s| s.split([':', '@']).next())
            .and_then(|s| s.parse::<usize>().ok())
        {
            let _ = disp(id, args);
        }
    }
}

/// Flushes queued `MutationObserver` batched microtask callbacks on `host`.
pub fn flush_host_microtasks(host: &Arc<Mutex<BrowserHost>>) -> usize {
    let mut executed = 0usize;
    let _scope = BrowserContextScope::enter(Arc::clone(host));
    for _pass in 0..16 {
        let (batches, disp) = {
            let mut guard = host.lock().unwrap_or_else(|e| e.into_inner());
            (guard.take_pending_mutation_batches(), guard.dispatcher())
        };
        if batches.is_empty() {
            break;
        }
        for (obs_id, cb, records) in batches {
            let obs_handle = make_mutation_observer_handle(obs_id);
            invoke_aot_callback(disp, &cb, &[StateValue::Array(records), obs_handle]);
            executed += 1;
        }
    }
    executed
}

/// Steps all queued `requestAnimationFrame` callbacks due for the current frame and any
/// queued layout/media/mutation observer callbacks using the registered AOT dispatcher.
pub fn step_host_frame(host: &Arc<Mutex<BrowserHost>>, now_ms: f64) -> usize {
    let mut executed = flush_host_microtasks(host);
    let (due_raf, queued_obs, disp) = {
        let mut guard = host.lock().unwrap_or_else(|e| e.into_inner());
        let raf = guard.take_due_animation_frames();
        let obs = guard.drain_queued_callbacks();
        (raf, obs, guard.dispatcher())
    };
    let _scope = BrowserContextScope::enter(Arc::clone(host));
    for (cb, args) in queued_obs {
        invoke_aot_callback(disp, &cb, &args);
        executed += 1;
    }
    let ts_arg = [StateValue::Float(now_ms)];
    for (id, cb) in due_raf {
        let still_canceled = {
            let guard = host.lock().unwrap_or_else(|e| e.into_inner());
            guard.is_raf_canceled(id)
        };
        if still_canceled {
            continue;
        }
        invoke_aot_callback(disp, &cb, &ts_arg);
        executed += 1;
    }
    executed += flush_host_microtasks(host);
    // Drain any synchronous observer registrations caused by the frame callbacks.
    let trailing = {
        let mut guard = host.lock().unwrap_or_else(|e| e.into_inner());
        guard.drain_queued_callbacks()
    };
    for (cb, args) in trailing {
        invoke_aot_callback(disp, &cb, &args);
        executed += 1;
    }
    executed
}

fn make_mutation_observer_handle(id: i64) -> StateValue {
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("MutationObserver".into()));
    m.insert("__obs_id".into(), StateValue::Int(id));
    StateValue::Object(m)
}

fn extract_dom_id(v: &StateValue) -> Option<i64> {
    match v {
        StateValue::Object(m) => {
            if let Some(idv) = m.get("__el_id") {
                let id = idv.as_i64();
                if id >= 0 {
                    return Some(id);
                }
            }
            if let Some(rv) = m.get("current") {
                return extract_dom_id(rv);
            }
            None
        }
        _ => None,
    }
}

pub fn collect_fn_ids_from_value(v: &StateValue, out: &mut HashSet<usize>) {
    match v {
        StateValue::Text(tag) => {
            if let Some(id) = tag
                .strip_prefix("__ping_fn__:")
                .or_else(|| tag.strip_prefix("__pn_fn:"))
                .and_then(|s| s.split([':', '@']).next())
                .and_then(|s| s.parse::<usize>().ok())
            {
                out.insert(id);
            }
        }
        StateValue::Array(items) => {
            for x in items {
                collect_fn_ids_from_value(x, out);
            }
        }
        StateValue::Object(m) => {
            for val in m.values() {
                collect_fn_ids_from_value(val, out);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Direct AOT-callable browser & DOM API entrypoints (zero JS VM)
// ---------------------------------------------------------------------------

pub fn aot_window_handle() -> StateValue {
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("Window".into()));
    m.insert("document".into(), aot_document_handle());
    m.insert("innerWidth".into(), aot_window_inner_width());
    m.insert("innerHeight".into(), aot_window_inner_height());
    m.insert("devicePixelRatio".into(), aot_window_device_pixel_ratio());
    if with_current_browser(|h| h.razorpay_ready) {
        m.insert(
            "Razorpay".into(),
            StateValue::Text("__pn_builtin:Razorpay".into()),
        );
    }
    StateValue::Object(m)
}

pub fn aot_window_prop(prop: &str) -> StateValue {
    match prop {
        "document" => aot_document_handle(),
        "innerWidth" => aot_window_inner_width(),
        "innerHeight" => aot_window_inner_height(),
        "devicePixelRatio" => aot_window_device_pixel_ratio(),
        "Razorpay" => with_current_browser(|h| {
            if h.razorpay_ready {
                StateValue::Text("__pn_builtin:Razorpay".into())
            } else {
                StateValue::Null
            }
        }),
        _ => StateValue::Null,
    }
}

pub fn aot_checkout_new(
    options: &StateValue,
    handler_event: Option<u32>,
    handler_param_slot: Option<usize>,
    ondismiss_event: Option<u32>,
) -> StateValue {
    let id = with_current_browser(|h| {
        let id = h.next_checkout_id;
        h.next_checkout_id += 1;
        h.checkout_sessions.insert(
            id,
            CheckoutSession {
                id,
                options: options.clone(),
                handler_event,
                handler_param_slot,
                ondismiss_event,
                failed_event: None,
                failed_param_slot: None,
            },
        );
        id
    });
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("RazorpayCheckout".into()));
    m.insert("__checkout_id".into(), StateValue::Int(id));
    StateValue::Object(m)
}

pub fn aot_checkout_on(
    checkout: &StateValue,
    event_name: &str,
    callback_event: u32,
    param_slot: Option<usize>,
) {
    let cid = checkout.get_prop("__checkout_id").as_i64();
    if cid <= 0 {
        return;
    }
    with_current_browser(|h| {
        if let Some(sess) = h.checkout_sessions.get_mut(&cid) {
            if event_name == "payment.failed" {
                sess.failed_event = Some(callback_event);
                sess.failed_param_slot = param_slot;
            }
        }
    });
}

pub fn build_razorpay_checkout_html(options: &StateValue) -> String {
    let mut clean_opts = match options {
        StateValue::Object(m) => m.clone(),
        _ => BTreeMap::new(),
    };
    clean_opts.remove("handler");
    clean_opts.remove("modal");
    let opts_json = crate::json::stringify_json(&StateValue::Object(clean_opts));
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Razorpay Checkout</title>
  <style>
    body {{
      margin: 0;
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
      background: #f8fafc;
      color: #0f172a;
      display: flex;
      align-items: center;
      justify-content: center;
      min-height: 100vh;
    }}
    .card {{
      background: #fff;
      border: 1px solid #e2e8f0;
      border-radius: 12px;
      padding: 24px 28px;
      text-align: center;
      box-shadow: 0 4px 20px rgba(15, 23, 42, 0.08);
      max-width: 360px;
    }}
    .muted {{ color: #64748b; font-size: 13px; margin-top: 8px; }}
    .btn {{
      margin-top: 16px;
      padding: 10px 18px;
      border-radius: 8px;
      border: 0;
      background: #1d4ed8;
      color: #fff;
      font-size: 14px;
      cursor: pointer;
    }}
  </style>
  <script src="https://checkout.razorpay.com/v1/checkout.js"></script>
</head>
<body>
  <div class="card">
    <div id="status">Opening Razorpay Checkout...</div>
    <div class="muted" id="sub">Please complete or dismiss payment in the modal.</div>
    <button class="btn" id="reopen" style="display:none" onclick="launchCheckout()">Open Checkout</button>
  </div>
  <script>
    var __pnSent = false;
    function sendCallback(payload) {{
      if (__pnSent) return;
      __pnSent = true;
      var msg = JSON.stringify(payload);
      try {{
        fetch("/__pn_cb", {{
          method: "POST",
          headers: {{ "Content-Type": "application/json" }},
          body: msg
        }}).catch(function() {{}});
      }} catch (e) {{}}
    }}
    function launchCheckout() {{
      if (typeof window.Razorpay !== "function") {{
        document.getElementById("status").textContent = "Could not load Razorpay Checkout.";
        sendCallback({{ kind: "failed", data: {{ error: {{ description: "Could not load Razorpay Checkout." }} }} }});
        return;
      }}
      var opts = {opts_json};
      opts.handler = function(response) {{
        document.getElementById("status").textContent = "Payment completed. Returning to app...";
        sendCallback({{ kind: "success", data: response }});
      }};
      opts.modal = {{
        ondismiss: function() {{
          document.getElementById("status").textContent = "Checkout dismissed.";
          sendCallback({{ kind: "dismiss", data: null }});
        }}
      }};
      var rzp = new window.Razorpay(opts);
      rzp.on("payment.failed", function(response) {{
        sendCallback({{ kind: "failed", data: response }});
      }});
      rzp.open();
    }}
    window.addEventListener("load", function() {{
      setTimeout(launchCheckout, 50);
    }});
  </script>
</body>
</html>"#
    )
}

pub fn aot_checkout_open(checkout: &StateValue) {
    let cid = checkout.get_prop("__checkout_id").as_i64();
    let Some((sess, completed_queue, is_mobile_target)) = with_current_browser(|h| {
        let is_mobile = matches!(
            h.target_platform,
            crate::CompileTarget::Android | crate::CompileTarget::Ios
        );
        h.checkout_sessions
            .get(&cid)
            .cloned()
            .map(|s| (s, Arc::clone(&h.completed_checkouts), is_mobile))
    }) else {
        return;
    };

    let html = build_razorpay_checkout_html(&sess.options);
    let title = sess.options.get_prop("name").display().trim().to_string();
    let modal_title = if title.is_empty() {
        "Razorpay Checkout".to_string()
    } else {
        format!("{title} - Razorpay Checkout")
    };

    if is_mobile_target {
        let _ = completed_queue;
        with_current_browser(|h| {
            let sid = sess.id;
            h.active_mobile_sessions.insert(sid, sess);
            h.pending_mobile_checkouts.push(PendingMobileCheckout {
                id: sid,
                title: modal_title,
                html,
            });
        });
        return;
    }

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let on_done = move |payload_json: String| {
            let parsed = crate::json::parse_json(&payload_json).unwrap_or(StateValue::Null);
            let kind = {
                let k = parsed.get_prop("kind").display();
                if k.is_empty() {
                    "dismiss".to_string()
                } else {
                    k
                }
            };
            let data = parsed.get_prop("data");
            if let Ok(mut q) = completed_queue.lock() {
                q.push(CompletedCheckout {
                    kind,
                    data,
                    handler_event: sess.handler_event,
                    handler_param_slot: sess.handler_param_slot,
                    ondismiss_event: sess.ondismiss_event,
                    failed_event: sess.failed_event,
                    failed_param_slot: sess.failed_param_slot,
                });
            }
        };
        crate::checkout_server::launch_external_browser_checkout_async(html, on_done);
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = completed_queue;
        with_current_browser(|h| {
            let sid = sess.id;
            h.active_mobile_sessions.insert(sid, sess);
            h.pending_mobile_checkouts.push(PendingMobileCheckout {
                id: sid,
                title: modal_title,
                html,
            });
        });
    }
}

pub fn aot_document_handle() -> StateValue {
    with_current_browser(|h| h.dom.handle(DOC_ID))
}

pub fn aot_document_create_element(tag: &StateValue) -> StateValue {
    let t = tag.display();
    with_current_browser(|h| {
        let id = h.dom.create_element(&t, None);
        h.dom.handle(id)
    })
}

pub fn aot_document_create_element_ns(ns: &StateValue, tag: &StateValue) -> StateValue {
    let ns_s = ns.display();
    let tag_s = tag.display();
    with_current_browser(|h| {
        let ns_opt = if ns_s.is_empty() || ns_s == "null" {
            None
        } else {
            Some(ns_s.as_str())
        };
        let id = h.dom.create_element(&tag_s, ns_opt);
        h.dom.handle(id)
    })
}

pub fn aot_document_create_text_node(text: &StateValue) -> StateValue {
    let txt = text.display();
    with_current_browser(|h| {
        let id = h.dom.create_text_node(&txt);
        h.dom.handle(id)
    })
}

pub fn aot_document_create_fragment() -> StateValue {
    with_current_browser(|h| {
        let id = h.dom.create_document_fragment();
        h.dom.handle(id)
    })
}

pub fn aot_document_get_element_by_id(dom_id: &StateValue) -> StateValue {
    let id_str = dom_id.display();
    with_current_browser(|h| {
        if let Some(id) = h.dom.get_element_by_id(&id_str) {
            h.dom.handle(id)
        } else {
            StateValue::Null
        }
    })
}

pub fn aot_query_selector(scope: &StateValue, selector: &StateValue) -> StateValue {
    let sel = selector.display();
    let scope_id = extract_dom_id(scope).unwrap_or(DOC_ID);
    with_current_browser(|h| {
        h.dom
            .query_selector(scope_id, &sel)
            .map(|id| h.dom.handle(id))
            .unwrap_or(StateValue::Null)
    })
}

pub fn aot_query_selector_all(scope: &StateValue, selector: &StateValue) -> StateValue {
    let sel = selector.display();
    let scope_id = extract_dom_id(scope).unwrap_or(DOC_ID);
    with_current_browser(|h| {
        let ids = h.dom.query_selector_all(scope_id, &sel);
        StateValue::Array(ids.into_iter().map(|id| h.dom.handle(id)).collect())
    })
}

pub fn aot_document_prop(prop: &str) -> StateValue {
    with_current_browser(|h| match prop {
        "documentElement" => h.dom.handle(HTML_ID),
        "body" => h.dom.handle(BODY_ID),
        "head" => h.dom.handle(HEAD_ID),
        "activeElement" => h.dom.handle(h.dom.active_element_id()),
        "nodeType" => StateValue::Int(9),
        "nodeName" => StateValue::Text("#document".into()),
        "styleSheets" => StateValue::Array(
            h.dom
                .active_stylesheet_ids()
                .into_iter()
                .map(make_css_stylesheet_handle)
                .collect(),
        ),
        "adoptedStyleSheets" => StateValue::Array(
            h.dom
                .adopted_stylesheets()
                .iter()
                .copied()
                .map(make_css_stylesheet_handle)
                .collect(),
        ),
        _ => StateValue::Null,
    })
}

fn make_css_stylesheet_handle(sheet_id: i64) -> StateValue {
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("CSSStyleSheet".into()));
    m.insert("__sheet_id".into(), StateValue::Int(sheet_id));
    StateValue::Object(m)
}

fn make_css_rule_handle(rule: &pingnative_css::CssRule) -> StateValue {
    let mut style_map = BTreeMap::new();
    style_map.insert(
        "__type".into(),
        StateValue::Text("CSSStyleDeclaration".into()),
    );
    for decl in &rule.declarations {
        style_map.insert(decl.property.clone(), StateValue::Text(decl.value.clone()));
    }
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("CSSStyleRule".into()));
    m.insert(
        "selectorText".into(),
        StateValue::Text(rule.selector_text.clone()),
    );
    m.insert("cssText".into(), StateValue::Text(rule.css_text.clone()));
    m.insert("style".into(), StateValue::Object(style_map));
    StateValue::Object(m)
}

pub fn aot_new_css_stylesheet() -> StateValue {
    let sid = with_current_browser(|h| h.dom.create_stylesheet());
    make_css_stylesheet_handle(sid)
}

fn make_dom_event_handle(st: &DomEventState, dom: &DomTree) -> StateValue {
    let mut m = BTreeMap::new();
    for (k, v) in &st.props {
        m.insert(k.clone(), v.clone());
    }
    m.insert("__type".into(), StateValue::Text("DomEvent".into()));
    m.insert("__event_id".into(), StateValue::Int(st.id));
    m.insert("type".into(), StateValue::Text(st.event_type.clone()));
    m.insert("bubbles".into(), StateValue::Bool(st.bubbles));
    m.insert("cancelable".into(), StateValue::Bool(st.cancelable));
    m.insert("composed".into(), StateValue::Bool(st.composed));
    m.insert("eventPhase".into(), StateValue::Int(st.event_phase as i64));
    m.insert(
        "defaultPrevented".into(),
        StateValue::Bool(st.default_prevented),
    );
    m.insert(
        "cancelBubble".into(),
        StateValue::Bool(st.propagation_stopped),
    );
    m.insert(
        "returnValue".into(),
        StateValue::Bool(!st.default_prevented),
    );
    m.insert("timeStamp".into(), StateValue::Float(st.timestamp_ms));
    m.insert("CAPTURING_PHASE".into(), StateValue::Int(1));
    m.insert("AT_TARGET".into(), StateValue::Int(2));
    m.insert("BUBBLING_PHASE".into(), StateValue::Int(3));
    m.insert(
        "target".into(),
        st.target_id
            .map(|id| event_target_handle(id, dom))
            .unwrap_or(StateValue::Null),
    );
    m.insert(
        "currentTarget".into(),
        st.current_target_id
            .map(|id| event_target_handle(id, dom))
            .unwrap_or(StateValue::Null),
    );
    m.insert(
        "relatedTarget".into(),
        st.related_target_id
            .map(|id| event_target_handle(id, dom))
            .unwrap_or(StateValue::Null),
    );
    StateValue::Object(m)
}

fn event_target_handle(id: i64, dom: &DomTree) -> StateValue {
    if id == WIN_ID {
        aot_window_handle()
    } else if id == DOC_ID {
        aot_document_handle()
    } else {
        dom.handle(id)
    }
}

pub fn aot_new_dom_event(ctor: &str, ev_type: &StateValue, init: &StateValue) -> StateValue {
    let etype = ev_type.display();
    with_current_browser(|h| {
        let id = h.next_event_id;
        h.next_event_id += 1;
        let default_bubbles = false;
        let default_cancelable = false;
        let bubbles = match init.get_prop("bubbles") {
            StateValue::Bool(b) => b,
            _ => default_bubbles,
        };
        let cancelable = match init.get_prop("cancelable") {
            StateValue::Bool(b) => b,
            _ => default_cancelable,
        };
        let composed = match init.get_prop("composed") {
            StateValue::Bool(b) => b,
            _ => false,
        };
        let related_target_id = match init.get_prop("relatedTarget") {
            v if !matches!(v, StateValue::Null) => extract_dom_id(&v),
            _ => None,
        };
        let mut props = BTreeMap::new();
        if let StateValue::Object(im) = init {
            for (k, v) in im {
                if !matches!(
                    k.as_str(),
                    "bubbles" | "cancelable" | "composed" | "relatedTarget"
                ) {
                    props.insert(k.clone(), v.clone());
                }
            }
        }
        match ctor {
            "CustomEvent" => {
                props
                    .entry("detail".into())
                    .or_insert_with(|| init.get_prop("detail"));
            }
            "KeyboardEvent" => {
                props
                    .entry("key".into())
                    .or_insert_with(|| StateValue::Text(init.get_prop("key").display()));
                props
                    .entry("code".into())
                    .or_insert_with(|| StateValue::Text(init.get_prop("code").display()));
                props
                    .entry("keyCode".into())
                    .or_insert_with(|| StateValue::Int(init.get_prop("keyCode").as_i64()));
                props
                    .entry("which".into())
                    .or_insert_with(|| StateValue::Int(init.get_prop("which").as_i64()));
                for k in ["altKey", "ctrlKey", "metaKey", "shiftKey", "repeat"] {
                    props
                        .entry(k.into())
                        .or_insert_with(|| StateValue::Bool(init.get_prop(k).as_bool()));
                }
            }
            "MouseEvent" | "PointerEvent" => {
                for k in [
                    "button", "buttons", "clientX", "clientY", "pageX", "pageY", "screenX",
                    "screenY", "detail",
                ] {
                    props.entry(k.into()).or_insert_with(|| {
                        let v = init.get_prop(k);
                        if matches!(v, StateValue::Null) {
                            StateValue::Int(0)
                        } else {
                            v
                        }
                    });
                }
                for k in ["altKey", "ctrlKey", "metaKey", "shiftKey"] {
                    props
                        .entry(k.into())
                        .or_insert_with(|| StateValue::Bool(init.get_prop(k).as_bool()));
                }
                if ctor == "PointerEvent" {
                    props.entry("pointerId".into()).or_insert_with(|| {
                        let v = init.get_prop("pointerId");
                        if matches!(v, StateValue::Null) {
                            StateValue::Int(1)
                        } else {
                            v
                        }
                    });
                    props.entry("pointerType".into()).or_insert_with(|| {
                        let s = init.get_prop("pointerType").display();
                        StateValue::Text(if s.is_empty() { "mouse".into() } else { s })
                    });
                    props.entry("isPrimary".into()).or_insert_with(|| {
                        match init.get_prop("isPrimary") {
                            StateValue::Bool(b) => StateValue::Bool(b),
                            _ => StateValue::Bool(true),
                        }
                    });
                }
            }
            "TouchEvent" => {
                for k in ["touches", "targetTouches", "changedTouches"] {
                    props
                        .entry(k.into())
                        .or_insert_with(|| match init.get_prop(k) {
                            StateValue::Array(a) => StateValue::Array(a),
                            _ => StateValue::Array(Vec::new()),
                        });
                }
                for k in ["altKey", "ctrlKey", "metaKey", "shiftKey"] {
                    props
                        .entry(k.into())
                        .or_insert_with(|| StateValue::Bool(init.get_prop(k).as_bool()));
                }
            }
            "InputEvent" => {
                props
                    .entry("data".into())
                    .or_insert_with(|| init.get_prop("data"));
                props.entry("inputType".into()).or_insert_with(|| {
                    let s = init.get_prop("inputType").display();
                    StateValue::Text(if s.is_empty() { "insertText".into() } else { s })
                });
                props
                    .entry("isComposing".into())
                    .or_insert_with(|| StateValue::Bool(init.get_prop("isComposing").as_bool()));
            }
            _ => {}
        }
        let st = DomEventState {
            id,
            event_type: etype,
            ctor_kind: ctor.to_string(),
            bubbles,
            cancelable,
            composed,
            target_id: None,
            current_target_id: None,
            related_target_id,
            event_phase: 0,
            default_prevented: false,
            propagation_stopped: false,
            immediate_stopped: false,
            path: Vec::new(),
            props,
            timestamp_ms: monotonic_now_ms(),
        };
        let handle = make_dom_event_handle(&st, &h.dom);
        h.active_events.insert(id, st);
        if h.active_events.len() > 4096 {
            if let Some(&oldest) = h.active_events.keys().next() {
                h.active_events.remove(&oldest);
            }
        }
        handle
    })
}

fn collect_event_path(dom: &DomTree, target_id: i64) -> Vec<i64> {
    if target_id == WIN_ID {
        return vec![WIN_ID];
    }
    let mut chain = dom.ancestor_chain(target_id);
    chain.reverse();
    if dom.is_connected(target_id) || target_id == DOC_ID {
        let mut full = Vec::with_capacity(chain.len() + 1);
        full.push(WIN_ID);
        full.extend(chain);
        full
    } else {
        chain
    }
}

pub fn dispatch_event_on_host(
    host: &Arc<Mutex<BrowserHost>>,
    target_id: i64,
    ev: &StateValue,
) -> bool {
    let ev_id = {
        let existing_id = ev.get_prop("__event_id").as_i64();
        let mut h = host.lock().unwrap_or_else(|e| e.into_inner());
        let eid = if existing_id > 0 && h.active_events.contains_key(&existing_id) {
            existing_id
        } else {
            let new_id = h.next_event_id;
            h.next_event_id += 1;
            let etype = if matches!(ev, StateValue::Text(_)) {
                ev.display()
            } else {
                ev.get_prop("type").display()
            };
            let bubbles = ev.get_prop("bubbles").as_bool();
            let cancelable = ev.get_prop("cancelable").as_bool();
            let composed = ev.get_prop("composed").as_bool();
            let mut props = BTreeMap::new();
            if let StateValue::Object(m) = ev {
                for (k, v) in m {
                    props.insert(k.clone(), v.clone());
                }
            }
            h.active_events.insert(
                new_id,
                DomEventState {
                    id: new_id,
                    event_type: etype,
                    ctor_kind: "Event".into(),
                    bubbles,
                    cancelable,
                    composed,
                    target_id: Some(target_id),
                    current_target_id: None,
                    related_target_id: extract_dom_id(&ev.get_prop("relatedTarget")),
                    event_phase: 0,
                    default_prevented: false,
                    propagation_stopped: false,
                    immediate_stopped: false,
                    path: Vec::new(),
                    props,
                    timestamp_ms: monotonic_now_ms(),
                },
            );
            new_id
        };
        let path = collect_event_path(&h.dom, target_id);
        if let Some(st) = h.active_events.get_mut(&eid) {
            st.target_id = Some(target_id);
            st.propagation_stopped = false;
            st.immediate_stopped = false;
            st.default_prevented = false;
            st.path = path;
        }
        eid
    };

    let (path, bubbles, ev_type, disp) = {
        let h = host.lock().unwrap_or_else(|e| e.into_inner());
        let st = h.active_events.get(&ev_id).cloned();
        let Some(st) = st else {
            return true;
        };
        (st.path, st.bubbles, st.event_type, h.dispatcher())
    };
    if path.is_empty() {
        return true;
    }

    let invoke_node_listeners = |nid: i64, phase: u8, want_capture: Option<bool>| -> bool {
        let listeners: Vec<DomListener> = {
            let h = host.lock().unwrap_or_else(|e| e.into_inner());
            let stopped = h
                .active_events
                .get(&ev_id)
                .is_some_and(|s| s.propagation_stopped);
            if stopped {
                return false;
            }
            let list = if nid == WIN_ID {
                h.window_listeners
                    .get(&ev_type)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|l| want_capture.is_none_or(|wc| l.capture == wc))
                    .collect()
            } else {
                match want_capture {
                    Some(wc) => h.dom.listeners_for(nid, &ev_type, wc),
                    None => {
                        let mut all = h.dom.listeners_for(nid, &ev_type, true);
                        all.extend(h.dom.listeners_for(nid, &ev_type, false));
                        all
                    }
                }
            };
            list
        };
        for l in listeners {
            let arg = {
                let mut h = host.lock().unwrap_or_else(|e| e.into_inner());
                let stopped_now = h
                    .active_events
                    .get(&ev_id)
                    .is_some_and(|s| s.immediate_stopped);
                if stopped_now {
                    return false;
                }
                if l.once {
                    if nid == WIN_ID {
                        if let Some(wl) = h.window_listeners.get_mut(&ev_type) {
                            wl.retain(|x| !(x.capture == l.capture && x.callback == l.callback));
                        }
                    } else {
                        h.dom
                            .remove_event_listener_opts(nid, &ev_type, &l.callback, l.capture);
                    }
                }
                let cloned_ev = if let Some(st) = h.active_events.get_mut(&ev_id) {
                    st.event_phase = phase;
                    st.current_target_id = Some(nid);
                    st.clone()
                } else {
                    return false;
                };
                make_dom_event_handle(&cloned_ev, &h.dom)
            };
            invoke_aot_callback(disp, &l.callback, &[arg]);
            let imm_stopped = {
                let h = host.lock().unwrap_or_else(|e| e.into_inner());
                h.active_events
                    .get(&ev_id)
                    .is_some_and(|s| s.immediate_stopped)
            };
            if imm_stopped {
                return false;
            }
        }
        true
    };

    // Phase 1: CAPTURING_PHASE (ancestors root -> target.parent)
    if path.len() > 1 {
        for &anc in &path[..path.len() - 1] {
            if !invoke_node_listeners(anc, 1, Some(true)) {
                break;
            }
        }
    }

    // Phase 2: AT_TARGET (target node)
    let _ = invoke_node_listeners(*path.last().unwrap(), 2, None);

    // Phase 3: BUBBLING_PHASE (target.parent -> root)
    if bubbles && path.len() > 1 {
        for &anc in path[..path.len() - 1].iter().rev() {
            if !invoke_node_listeners(anc, 3, Some(false)) {
                break;
            }
        }
    }

    let mut h = host.lock().unwrap_or_else(|e| e.into_inner());
    let not_canceled = h
        .active_events
        .get(&ev_id)
        .is_none_or(|s| !s.default_prevented);
    if let Some(st) = h.active_events.get_mut(&ev_id) {
        st.event_phase = 0;
        st.current_target_id = None;
    }
    not_canceled
}

fn dispatch_focus_transition(
    host: &Arc<Mutex<BrowserHost>>,
    new_focus: Option<i64>,
    is_focus_call: bool,
    target_id: i64,
) {
    let prev_focus = {
        let mut h = host.lock().unwrap_or_else(|e| e.into_inner());
        let prev = h.dom.focused_id();
        if is_focus_call {
            if prev == Some(target_id) || !h.dom.focus(target_id) {
                return;
            }
        } else {
            if !h.dom.blur(target_id) {
                return;
            }
        }
        prev
    };
    let _ = new_focus;
    if let Some(pid) = prev_focus {
        let mut blur_init = BTreeMap::new();
        blur_init.insert("bubbles".into(), StateValue::Bool(false));
        if is_focus_call {
            blur_init.insert(
                "relatedTarget".into(),
                with_current_browser(|h| h.dom.handle(target_id)),
            );
        }
        let blur_ev = aot_new_dom_event(
            "FocusEvent",
            &StateValue::Text("blur".into()),
            &StateValue::Object(blur_init.clone()),
        );
        let _ = dispatch_event_on_host(host, pid, &blur_ev);
        blur_init.insert("bubbles".into(), StateValue::Bool(true));
        let fout_ev = aot_new_dom_event(
            "FocusEvent",
            &StateValue::Text("focusout".into()),
            &StateValue::Object(blur_init),
        );
        let _ = dispatch_event_on_host(host, pid, &fout_ev);
    }
    if is_focus_call {
        let mut finit = BTreeMap::new();
        finit.insert("bubbles".into(), StateValue::Bool(false));
        if let Some(pid) = prev_focus {
            finit.insert(
                "relatedTarget".into(),
                with_current_browser(|h| h.dom.handle(pid)),
            );
        }
        let fev = aot_new_dom_event(
            "FocusEvent",
            &StateValue::Text("focus".into()),
            &StateValue::Object(finit.clone()),
        );
        let _ = dispatch_event_on_host(host, target_id, &fev);
        finit.insert("bubbles".into(), StateValue::Bool(true));
        let finev = aot_new_dom_event(
            "FocusEvent",
            &StateValue::Text("focusin".into()),
            &StateValue::Object(finit),
        );
        let _ = dispatch_event_on_host(host, target_id, &finev);
    }
}

pub fn aot_new_mutation_observer(cb: &StateValue) -> StateValue {
    with_current_browser(|h| {
        let id = h.next_obs_id;
        h.next_obs_id += 1;
        h.mutation_observers.create(id, cb.clone());
        make_mutation_observer_handle(id)
    })
}

pub fn aot_flush_microtasks() -> StateValue {
    let host = current_browser_host();
    let count = flush_host_microtasks(&host);
    StateValue::Int(count as i64)
}

pub fn aot_get_selection() -> StateValue {
    with_current_browser(|h| {
        let active_id = h.dom.active_element_id();
        let active_handle = h.dom.handle(active_id);
        let text = h.dom.get_text_content(active_id);
        let has_focus = h.dom.focused_id().is_some();
        let mut m = BTreeMap::new();
        m.insert("__type".into(), StateValue::Text("Selection".into()));
        m.insert(
            "anchorNode".into(),
            if has_focus {
                active_handle.clone()
            } else {
                StateValue::Null
            },
        );
        m.insert(
            "focusNode".into(),
            if has_focus {
                active_handle
            } else {
                StateValue::Null
            },
        );
        m.insert("anchorOffset".into(), StateValue::Int(0));
        m.insert(
            "focusOffset".into(),
            StateValue::Int(text.chars().count() as i64),
        );
        m.insert(
            "isCollapsed".into(),
            StateValue::Bool(!has_focus || text.is_empty()),
        );
        m.insert(
            "rangeCount".into(),
            StateValue::Int(if has_focus { 1 } else { 0 }),
        );
        m.insert(
            "type".into(),
            StateValue::Text(if has_focus { "Caret" } else { "None" }.into()),
        );
        m.insert("__text".into(), StateValue::Text(text));
        StateValue::Object(m)
    })
}

pub fn aot_performance_now() -> StateValue {
    StateValue::Float(monotonic_now_ms())
}

pub fn aot_window_inner_width() -> StateValue {
    with_current_browser(|h| StateValue::Float(h.viewport.width))
}

pub fn aot_window_inner_height() -> StateValue {
    with_current_browser(|h| StateValue::Float(h.viewport.height))
}

pub fn aot_window_device_pixel_ratio() -> StateValue {
    with_current_browser(|h| StateValue::Float(h.viewport.device_pixel_ratio))
}

pub fn aot_request_animation_frame(cb: &StateValue) -> StateValue {
    let id = with_current_browser(|h| h.request_animation_frame(cb.clone()));
    StateValue::Int(id)
}

pub fn aot_cancel_animation_frame(id: &StateValue) -> StateValue {
    let raf_id = id.as_i64();
    with_current_browser(|h| h.cancel_animation_frame(raf_id));
    StateValue::Null
}

pub fn aot_match_media(query: &StateValue) -> StateValue {
    let q = query.display();
    with_current_browser(|h| h.match_media(&q))
}

pub fn aot_get_computed_style(target: &StateValue) -> StateValue {
    with_current_browser(|h| h.lookup_computed_style(target))
}

pub fn aot_get_bounding_client_rect(target: &StateValue) -> StateValue {
    with_current_browser(|h| h.lookup_dom_rect(target))
}

pub fn aot_new_resize_observer(cb: &StateValue) -> StateValue {
    with_current_browser(|h| h.create_resize_observer(cb.clone()))
}

pub fn aot_new_intersection_observer(cb: &StateValue, options: &StateValue) -> StateValue {
    with_current_browser(|h| h.create_intersection_observer(cb.clone(), options))
}

/// Dispatches instance methods on `Document`, `Element`, `DOMTokenList`, `CSSStyleDeclaration`,
/// `MediaQueryList`, `ResizeObserver`, `IntersectionObserver`, and `MutationObserver`.
pub fn aot_browser_method(
    recv: &StateValue,
    method: &str,
    args: &[StateValue],
) -> Option<StateValue> {
    if method == "getBoundingClientRect" {
        return Some(aot_get_bounding_client_rect(recv));
    }
    let ty = recv.get_prop("__type").display();
    let el_id_opt = extract_dom_id(recv);
    match (ty.as_str(), method) {
        ("Document", "createElement") => Some(aot_document_create_element(
            args.first().unwrap_or(&StateValue::Null),
        )),
        ("Document", "createElementNS") => Some(aot_document_create_element_ns(
            args.first().unwrap_or(&StateValue::Null),
            args.get(1).unwrap_or(&StateValue::Null),
        )),
        ("Document", "createTextNode") => Some(aot_document_create_text_node(
            args.first().unwrap_or(&StateValue::Null),
        )),
        ("Document", "createDocumentFragment") => Some(aot_document_create_fragment()),
        ("Document", "getElementById") => Some(aot_document_get_element_by_id(
            args.first().unwrap_or(&StateValue::Null),
        )),
        ("Document" | "Element" | "DocumentFragment", "querySelector") => Some(aot_query_selector(
            recv,
            args.first().unwrap_or(&StateValue::Null),
        )),
        ("Document" | "Element" | "DocumentFragment", "querySelectorAll") => Some(
            aot_query_selector_all(recv, args.first().unwrap_or(&StateValue::Null)),
        ),
        ("Document" | "Element" | "DocumentFragment" | "Text", "contains") => {
            let Some(pid) = el_id_opt else {
                return Some(StateValue::Bool(false));
            };
            let Some(cid) = args.first().and_then(extract_dom_id) else {
                return Some(StateValue::Bool(false));
            };
            Some(StateValue::Bool(with_current_browser(|h| {
                h.dom.contains(pid, cid)
            })))
        }
        ("Document" | "Element" | "DocumentFragment", "appendChild") => {
            let Some(pid) = el_id_opt else {
                return Some(StateValue::Null);
            };
            let child = args.first().cloned().unwrap_or(StateValue::Null);
            let Some(cid) = extract_dom_id(&child) else {
                return Some(StateValue::Null);
            };
            with_current_browser(|h| {
                if let Ok(evs) = h.dom.append_child(pid, cid) {
                    h.record_dom_mutations(evs);
                }
                if h.dom.is_connected(cid) {
                    let is_script = h.dom.node(cid).is_some_and(|n| n.tag == "script");
                    if is_script {
                        let src = h.dom.get_attribute(cid, "src").unwrap_or_default();
                        let ready = !src.is_empty();
                        if ready && src.contains("checkout.razorpay.com") {
                            h.razorpay_ready = true;
                        }
                        let listener_key = if ready { "__pn_onload" } else { "__pn_onerror" };
                        let cbs = h
                            .dom
                            .node(cid)
                            .and_then(|n| n.listeners.get(listener_key))
                            .cloned()
                            .unwrap_or_default();
                        for l in cbs {
                            let cb = l.callback;
                            if let Some(ev_id) = cb
                                .display()
                                .strip_prefix("__pn_ev__:")
                                .and_then(|s| s.parse::<u32>().ok())
                            {
                                h.pending_dom_events.push(ev_id);
                            } else {
                                h.pending_callbacks.push(QueuedCallback {
                                    cb,
                                    args: Vec::new(),
                                });
                            }
                        }
                    }
                }
            });
            Some(child)
        }
        ("Document" | "Element" | "DocumentFragment", "insertBefore") => {
            let Some(pid) = el_id_opt else {
                return Some(StateValue::Null);
            };
            let child = args.first().cloned().unwrap_or(StateValue::Null);
            let Some(cid) = extract_dom_id(&child) else {
                return Some(StateValue::Null);
            };
            let ref_id = args.get(1).and_then(extract_dom_id);
            with_current_browser(|h| {
                if let Ok(evs) = h.dom.insert_before(pid, cid, ref_id) {
                    h.record_dom_mutations(evs);
                }
            });
            Some(child)
        }
        ("Document" | "Element" | "DocumentFragment", "removeChild") => {
            let Some(pid) = el_id_opt else {
                return Some(StateValue::Null);
            };
            let child = args.first().cloned().unwrap_or(StateValue::Null);
            let Some(cid) = extract_dom_id(&child) else {
                return Some(StateValue::Null);
            };
            with_current_browser(|h| {
                if let Ok(evs) = h.dom.remove_child(pid, cid) {
                    h.record_dom_mutations(evs);
                }
            });
            Some(child)
        }
        ("Element" | "Text", "remove") => {
            if let Some(eid) = el_id_opt {
                with_current_browser(|h| {
                    let evs = h.dom.remove_node(eid);
                    h.record_dom_mutations(evs);
                });
            }
            Some(StateValue::Null)
        }
        ("Element", "setAttribute") => {
            let Some(eid) = el_id_opt else {
                return Some(StateValue::Null);
            };
            let k = args.first().map(StateValue::display).unwrap_or_default();
            let v = args.get(1).map(StateValue::display).unwrap_or_default();
            with_current_browser(|h| {
                if let Some(ev) = h.dom.set_attribute(eid, &k, &v) {
                    h.record_dom_mutations(vec![ev]);
                }
            });
            Some(StateValue::Null)
        }
        ("Element", "getAttribute") => {
            let Some(eid) = el_id_opt else {
                return Some(StateValue::Null);
            };
            let k = args.first().map(StateValue::display).unwrap_or_default();
            Some(with_current_browser(|h| {
                h.dom
                    .get_attribute(eid, &k)
                    .map(StateValue::Text)
                    .unwrap_or(StateValue::Null)
            }))
        }
        ("Element", "hasAttribute") => {
            let Some(eid) = el_id_opt else {
                return Some(StateValue::Bool(false));
            };
            let k = args.first().map(StateValue::display).unwrap_or_default();
            Some(StateValue::Bool(with_current_browser(|h| {
                h.dom.has_attribute(eid, &k)
            })))
        }
        ("Element", "removeAttribute") => {
            let Some(eid) = el_id_opt else {
                return Some(StateValue::Null);
            };
            let k = args.first().map(StateValue::display).unwrap_or_default();
            with_current_browser(|h| {
                if let Some(ev) = h.dom.remove_attribute(eid, &k) {
                    h.record_dom_mutations(vec![ev]);
                }
            });
            Some(StateValue::Null)
        }
        ("Element", "focus") => {
            if let Some(eid) = el_id_opt {
                let host = current_browser_host();
                dispatch_focus_transition(&host, Some(eid), true, eid);
            }
            Some(StateValue::Null)
        }
        ("Element", "blur") => {
            if let Some(eid) = el_id_opt {
                let host = current_browser_host();
                dispatch_focus_transition(&host, None, false, eid);
            }
            Some(StateValue::Null)
        }
        ("Element", "click") => {
            if let Some(eid) = el_id_opt {
                let disabled = with_current_browser(|h| h.dom.has_attribute(eid, "disabled"));
                if !disabled {
                    let click_ev = aot_new_dom_event(
                        "MouseEvent",
                        &StateValue::Text("click".into()),
                        &StateValue::Object(BTreeMap::from([
                            ("bubbles".into(), StateValue::Bool(true)),
                            ("cancelable".into(), StateValue::Bool(true)),
                        ])),
                    );
                    let host = current_browser_host();
                    let _ = dispatch_event_on_host(&host, eid, &click_ev);
                }
            }
            Some(StateValue::Null)
        }
        ("Element", "matches") => {
            let Some(eid) = el_id_opt else {
                return Some(StateValue::Bool(false));
            };
            let sel = args.first().map(StateValue::display).unwrap_or_default();
            Some(StateValue::Bool(with_current_browser(|h| {
                h.dom.query_selector_all(DOC_ID, &sel).contains(&eid)
            })))
        }
        ("Element", "closest") => {
            let Some(eid) = el_id_opt else {
                return Some(StateValue::Null);
            };
            let sel = args.first().map(StateValue::display).unwrap_or_default();
            Some(with_current_browser(|h| {
                let matched = h.dom.query_selector_all(DOC_ID, &sel);
                for aid in h.dom.ancestor_chain(eid) {
                    if matched.contains(&aid) {
                        return h.dom.handle(aid);
                    }
                }
                StateValue::Null
            }))
        }
        ("Window", "addEventListener") => {
            let ev_name = args.first().map(StateValue::display).unwrap_or_default();
            let cb = args.get(1).cloned().unwrap_or(StateValue::Null);
            let (capture, once, passive) = parse_listener_options(args.get(2));
            with_current_browser(|h| {
                let list = h.window_listeners.entry(ev_name).or_default();
                if !list
                    .iter()
                    .any(|x| x.capture == capture && x.callback == cb)
                {
                    list.push(DomListener {
                        callback: cb,
                        capture,
                        once,
                        passive,
                    });
                }
            });
            Some(StateValue::Null)
        }
        ("Window", "removeEventListener") => {
            let ev_name = args.first().map(StateValue::display).unwrap_or_default();
            let cb = args.get(1).unwrap_or(&StateValue::Null);
            let (capture, _, _) = parse_listener_options(args.get(2));
            with_current_browser(|h| {
                if let Some(list) = h.window_listeners.get_mut(&ev_name) {
                    list.retain(|x| !(x.capture == capture && &x.callback == cb));
                    if list.is_empty() {
                        h.window_listeners.remove(&ev_name);
                    }
                }
            });
            Some(StateValue::Null)
        }
        ("Window", "dispatchEvent") => {
            let ev = args.first().cloned().unwrap_or(StateValue::Null);
            let host = current_browser_host();
            Some(StateValue::Bool(dispatch_event_on_host(&host, WIN_ID, &ev)))
        }
        ("Document" | "Element" | "Text", "addEventListener") => {
            if let Some(eid) = el_id_opt {
                let ev_name = args.first().map(StateValue::display).unwrap_or_default();
                let cb = args.get(1).cloned().unwrap_or(StateValue::Null);
                let (capture, once, passive) = parse_listener_options(args.get(2));
                with_current_browser(|h| {
                    h.dom
                        .add_event_listener_opts(eid, &ev_name, cb, capture, once, passive)
                });
            }
            Some(StateValue::Null)
        }
        ("Document" | "Element" | "Text", "removeEventListener") => {
            if let Some(eid) = el_id_opt {
                let ev_name = args.first().map(StateValue::display).unwrap_or_default();
                let cb = args.get(1).unwrap_or(&StateValue::Null);
                let (capture, _, _) = parse_listener_options(args.get(2));
                with_current_browser(|h| {
                    h.dom.remove_event_listener_opts(eid, &ev_name, cb, capture)
                });
            }
            Some(StateValue::Null)
        }
        ("Document" | "Element" | "Text", "dispatchEvent") => {
            let Some(eid) = el_id_opt else {
                return Some(StateValue::Bool(true));
            };
            let ev = args.first().cloned().unwrap_or(StateValue::Null);
            let host = current_browser_host();
            Some(StateValue::Bool(dispatch_event_on_host(&host, eid, &ev)))
        }
        ("DomEvent", "stopPropagation") => {
            let ev_id = recv.get_prop("__event_id").as_i64();
            with_current_browser(|h| {
                if let Some(st) = h.active_events.get_mut(&ev_id) {
                    st.propagation_stopped = true;
                }
            });
            Some(StateValue::Null)
        }
        ("DomEvent", "stopImmediatePropagation") => {
            let ev_id = recv.get_prop("__event_id").as_i64();
            with_current_browser(|h| {
                if let Some(st) = h.active_events.get_mut(&ev_id) {
                    st.propagation_stopped = true;
                    st.immediate_stopped = true;
                }
            });
            Some(StateValue::Null)
        }
        ("DomEvent", "preventDefault") => {
            let ev_id = recv.get_prop("__event_id").as_i64();
            with_current_browser(|h| {
                if let Some(st) = h.active_events.get_mut(&ev_id) {
                    if st.cancelable {
                        st.default_prevented = true;
                    }
                }
            });
            Some(StateValue::Null)
        }
        ("DomEvent", "composedPath") => {
            let ev_id = recv.get_prop("__event_id").as_i64();
            Some(with_current_browser(|h| {
                let handles = h
                    .active_events
                    .get(&ev_id)
                    .map(|st| {
                        st.path
                            .iter()
                            .rev()
                            .map(|&nid| event_target_handle(nid, &h.dom))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                StateValue::Array(handles)
            }))
        }
        ("CSSStyleSheet", "insertRule") => {
            let sid = recv.get_prop("__sheet_id").as_i64();
            let rule_txt = args.first().map(StateValue::display).unwrap_or_default();
            let idx = args.get(1).and_then(|v| {
                if matches!(v, StateValue::Null) {
                    None
                } else {
                    Some(v.as_i64().max(0) as usize)
                }
            });
            let inserted = with_current_browser(|h| {
                h.dom
                    .stylesheet_mut(sid)
                    .and_then(|s| s.insert_rule(&rule_txt, idx).ok())
                    .map(|i| StateValue::Int(i as i64))
                    .unwrap_or(StateValue::Int(0))
            });
            Some(inserted)
        }
        ("CSSStyleSheet", "deleteRule") => {
            let sid = recv.get_prop("__sheet_id").as_i64();
            let idx = args.first().map(StateValue::as_i64).unwrap_or(0).max(0) as usize;
            with_current_browser(|h| {
                if let Some(s) = h.dom.stylesheet_mut(sid) {
                    let _ = s.delete_rule(idx);
                }
            });
            Some(StateValue::Null)
        }
        ("CSSStyleSheet", "replaceSync") => {
            let sid = recv.get_prop("__sheet_id").as_i64();
            let css_txt = args.first().map(StateValue::display).unwrap_or_default();
            with_current_browser(|h| {
                if let Some(s) = h.dom.stylesheet_mut(sid) {
                    s.replace_sync(&css_txt);
                }
            });
            Some(StateValue::Null)
        }
        ("CSSStyleSheet", "replace") => {
            let sid = recv.get_prop("__sheet_id").as_i64();
            let css_txt = args.first().map(StateValue::display).unwrap_or_default();
            with_current_browser(|h| {
                if let Some(s) = h.dom.stylesheet_mut(sid) {
                    s.replace_sync(&css_txt);
                }
            });
            Some(recv.clone())
        }
        (
            "DOMTokenList",
            op @ ("add" | "remove" | "toggle" | "contains" | "replace" | "item" | "toString"),
        ) => {
            let Some(eid) = el_id_opt else {
                return Some(StateValue::Null);
            };
            Some(with_current_browser(|h| {
                let (ret, ev) = h.dom.class_list_op(eid, op, args);
                if let Some(m) = ev {
                    h.record_dom_mutations(vec![m]);
                }
                ret
            }))
        }
        ("CSSStyleDeclaration", "getPropertyValue") => {
            let prop = args.first().map(StateValue::display).unwrap_or_default();
            let is_computed = matches!(recv.get_prop("__computed"), StateValue::Bool(true));
            if is_computed {
                if let StateValue::Object(m) = recv {
                    if let Some(v) = m.get(&prop) {
                        return Some(StateValue::Text(v.display()));
                    }
                    let camel = kebab_to_camel(&prop);
                    if let Some(v) = m.get(&camel) {
                        return Some(StateValue::Text(v.display()));
                    }
                }
            }
            if let Some(eid) = el_id_opt {
                let live = with_current_browser(|h| h.dom.style_get(eid, &prop));
                if !live.is_empty() {
                    return Some(StateValue::Text(live));
                }
            }
            if let StateValue::Object(m) = recv {
                if let Some(v) = m.get(&prop) {
                    return Some(StateValue::Text(v.display()));
                }
                let camel = kebab_to_camel(&prop);
                if let Some(v) = m.get(&camel) {
                    return Some(StateValue::Text(v.display()));
                }
            }
            Some(StateValue::Text(String::new()))
        }
        ("CSSStyleDeclaration", "setProperty") => {
            if let Some(eid) = el_id_opt {
                let prop = args.first().map(StateValue::display).unwrap_or_default();
                let val = args.get(1).map(StateValue::display).unwrap_or_default();
                with_current_browser(|h| {
                    if let Some(ev) = h.dom.style_set(eid, &prop, &val) {
                        h.record_dom_mutations(vec![ev]);
                    }
                });
            }
            Some(StateValue::Null)
        }
        ("CSSStyleDeclaration", "removeProperty") => {
            if let Some(eid) = el_id_opt {
                let prop = args.first().map(StateValue::display).unwrap_or_default();
                let prev = with_current_browser(|h| {
                    let old = h.dom.style_get(eid, &prop);
                    if let Some(ev) = h.dom.style_remove(eid, &prop) {
                        h.record_dom_mutations(vec![ev]);
                    }
                    old
                });
                return Some(StateValue::Text(prev));
            }
            Some(StateValue::Text(String::new()))
        }
        ("MutationObserver", "observe") => {
            let obs_id = recv.get_prop("__obs_id").as_i64();
            let target_id = args.first().and_then(extract_dom_id);
            let opts = args.get(1).unwrap_or(&StateValue::Null);
            if let Some(tid) = target_id {
                with_current_browser(|h| {
                    let _ = h.mutation_observers.observe(obs_id, tid, opts);
                });
            }
            Some(StateValue::Null)
        }
        ("MutationObserver", "disconnect") => {
            let obs_id = recv.get_prop("__obs_id").as_i64();
            with_current_browser(|h| h.mutation_observers.disconnect(obs_id));
            Some(StateValue::Null)
        }
        ("MutationObserver", "takeRecords") => {
            let obs_id = recv.get_prop("__obs_id").as_i64();
            Some(StateValue::Array(with_current_browser(|h| {
                h.mutation_observers.take_records(obs_id)
            })))
        }
        ("MediaQueryList", "addEventListener" | "addListener") => {
            let mql_id = recv.get_prop("__pn_mql_id").as_i64();
            let cb = if method == "addEventListener" {
                args.get(1)
            } else {
                args.first()
            };
            if let Some(cb) = cb {
                with_current_browser(|h| h.mql_add_listener(mql_id, cb.clone()));
            }
            Some(StateValue::Null)
        }
        ("MediaQueryList", "removeEventListener" | "removeListener") => {
            let mql_id = recv.get_prop("__pn_mql_id").as_i64();
            let cb = if method == "removeEventListener" {
                args.get(1)
            } else {
                args.first()
            };
            if let Some(cb) = cb {
                with_current_browser(|h| h.mql_remove_listener(mql_id, cb));
            }
            Some(StateValue::Null)
        }
        ("ResizeObserver", "observe") => {
            let obs_id = recv.get_prop("__obs_id").as_i64();
            let target = args.first().cloned().unwrap_or(StateValue::Null);
            with_current_browser(|h| h.resize_observer_observe(obs_id, target));
            Some(StateValue::Null)
        }
        ("ResizeObserver", "unobserve") => {
            let obs_id = recv.get_prop("__obs_id").as_i64();
            let target = args.first().unwrap_or(&StateValue::Null);
            with_current_browser(|h| h.resize_observer_unobserve(obs_id, target));
            Some(StateValue::Null)
        }
        ("ResizeObserver", "disconnect") => {
            let obs_id = recv.get_prop("__obs_id").as_i64();
            with_current_browser(|h| h.resize_observer_disconnect(obs_id));
            Some(StateValue::Null)
        }
        ("IntersectionObserver", "observe") => {
            let obs_id = recv.get_prop("__obs_id").as_i64();
            let target = args.first().cloned().unwrap_or(StateValue::Null);
            with_current_browser(|h| h.intersection_observer_observe(obs_id, target));
            Some(StateValue::Null)
        }
        ("IntersectionObserver", "unobserve") => {
            let obs_id = recv.get_prop("__obs_id").as_i64();
            let target = args.first().unwrap_or(&StateValue::Null);
            with_current_browser(|h| h.intersection_observer_unobserve(obs_id, target));
            Some(StateValue::Null)
        }
        ("IntersectionObserver", "disconnect") => {
            let obs_id = recv.get_prop("__obs_id").as_i64();
            with_current_browser(|h| h.intersection_observer_disconnect(obs_id));
            Some(StateValue::Null)
        }
        ("IntersectionObserver", "takeRecords") => {
            let obs_id = recv.get_prop("__obs_id").as_i64();
            Some(with_current_browser(|h| {
                h.intersection_observer_take_records(obs_id)
            }))
        }
        ("RazorpayCheckout", "open") => {
            aot_checkout_open(recv);
            Some(StateValue::Null)
        }
        ("Selection", "removeAllRanges" | "empty") => Some(StateValue::Null),
        ("Selection", "toString") => Some(StateValue::Text(recv.get_prop("__text").display())),
        _ => None,
    }
}

/// Resolves live DOM / CSSStyleDeclaration / DOMTokenList property reads against `BrowserHost`.
pub fn aot_browser_prop(recv: &StateValue, prop: &str) -> Option<StateValue> {
    let ty = recv.get_prop("__type").display();
    let eid_opt = extract_dom_id(recv);
    match ty.as_str() {
        "Window" => Some(aot_window_prop(prop)),
        "Document" => match prop {
            "body" | "documentElement" | "head" | "activeElement" | "nodeType" | "nodeName"
            | "styleSheets" | "adoptedStyleSheets" => Some(aot_document_prop(prop)),
            _ => None,
        },
        "DomEvent" => {
            let ev_id = recv.get_prop("__event_id").as_i64();
            with_current_browser(|h| {
                let st = h.active_events.get(&ev_id)?;
                match prop {
                    "type" => Some(StateValue::Text(st.event_type.clone())),
                    "bubbles" => Some(StateValue::Bool(st.bubbles)),
                    "cancelable" => Some(StateValue::Bool(st.cancelable)),
                    "composed" => Some(StateValue::Bool(st.composed)),
                    "eventPhase" => Some(StateValue::Int(st.event_phase as i64)),
                    "defaultPrevented" => Some(StateValue::Bool(st.default_prevented)),
                    "cancelBubble" => Some(StateValue::Bool(st.propagation_stopped)),
                    "returnValue" => Some(StateValue::Bool(!st.default_prevented)),
                    "timeStamp" => Some(StateValue::Float(st.timestamp_ms)),
                    "CAPTURING_PHASE" => Some(StateValue::Int(1)),
                    "AT_TARGET" => Some(StateValue::Int(2)),
                    "BUBBLING_PHASE" => Some(StateValue::Int(3)),
                    "target" => Some(
                        st.target_id
                            .map(|id| event_target_handle(id, &h.dom))
                            .unwrap_or(StateValue::Null),
                    ),
                    "currentTarget" => Some(
                        st.current_target_id
                            .map(|id| event_target_handle(id, &h.dom))
                            .unwrap_or(StateValue::Null),
                    ),
                    "relatedTarget" => Some(
                        st.related_target_id
                            .map(|id| event_target_handle(id, &h.dom))
                            .unwrap_or(StateValue::Null),
                    ),
                    _ => st.props.get(prop).cloned(),
                }
            })
        }
        "CSSStyleSheet" => {
            let sid = recv.get_prop("__sheet_id").as_i64();
            with_current_browser(|h| {
                let sheet = h.dom.stylesheet(sid)?;
                match prop {
                    "cssRules" | "rules" => Some(StateValue::Array(
                        sheet.rules.iter().map(make_css_rule_handle).collect(),
                    )),
                    "disabled" => Some(StateValue::Bool(sheet.disabled)),
                    _ => None,
                }
            })
        }
        "DOMStringMap" => {
            let eid = eid_opt?;
            let attr = format!("data-{}", camel_to_kebab(prop));
            with_current_browser(|h| {
                Some(
                    h.dom
                        .get_attribute(eid, &attr)
                        .map(StateValue::Text)
                        .unwrap_or(StateValue::Null),
                )
            })
        }
        "DOMTokenList" => {
            let eid = eid_opt?;
            with_current_browser(|h| {
                let n = h.dom.node(eid)?;
                match prop {
                    "length" => Some(StateValue::Int(n.class_list.len() as i64)),
                    "value" => Some(StateValue::Text(n.class_list.join(" "))),
                    _ => None,
                }
            })
        }
        "CSSStyleDeclaration" => {
            let eid = eid_opt?;
            with_current_browser(|h| {
                if h.dom.node(eid).is_some() {
                    let v = h.dom.style_get(eid, prop);
                    if !v.is_empty() {
                        return Some(StateValue::Text(v));
                    }
                    if let StateValue::Object(m) = recv {
                        if let Some(existing) = m.get(prop) {
                            return Some(existing.clone());
                        }
                    }
                    return Some(StateValue::Text(String::new()));
                }
                None
            })
        }
        "Element" | "Text" | "DocumentFragment" => {
            let eid = eid_opt?;
            match prop {
                "isConnected" => Some(StateValue::Bool(with_current_browser(|h| {
                    h.dom.is_connected(eid)
                }))),
                "ownerDocument" => Some(aot_document_handle()),
                "classList" => Some(StateValue::Object(BTreeMap::from([
                    ("__type".into(), StateValue::Text("DOMTokenList".into())),
                    ("__el_id".into(), StateValue::Int(eid)),
                ]))),
                "style" => Some(StateValue::Object(BTreeMap::from([
                    (
                        "__type".into(),
                        StateValue::Text("CSSStyleDeclaration".into()),
                    ),
                    ("__el_id".into(), StateValue::Int(eid)),
                ]))),
                "dataset" => Some(StateValue::Object(BTreeMap::from([
                    ("__type".into(), StateValue::Text("DOMStringMap".into())),
                    ("__el_id".into(), StateValue::Int(eid)),
                ]))),
                "sheet" => with_current_browser(|h| {
                    h.dom
                        .ensure_style_element_sheet(eid)
                        .map(make_css_stylesheet_handle)
                }),
                "src" | "type" => with_current_browser(|h| {
                    Some(
                        h.dom
                            .get_attribute(eid, prop)
                            .map(StateValue::Text)
                            .unwrap_or(StateValue::Text(String::new())),
                    )
                }),
                "async" => with_current_browser(|h| {
                    Some(StateValue::Bool(
                        h.dom
                            .get_attribute(eid, "async")
                            .is_some_and(|v| v == "true"),
                    ))
                }),
                "id" => with_current_browser(|h| {
                    h.dom
                        .node(eid)
                        .map(|n| StateValue::Text(n.dom_id_attr.clone().unwrap_or_default()))
                }),
                "className" => with_current_browser(|h| {
                    h.dom
                        .node(eid)
                        .map(|n| StateValue::Text(n.class_list.join(" ")))
                }),
                "textContent" | "innerText" => Some(StateValue::Text(with_current_browser(|h| {
                    h.dom.get_text_content(eid)
                }))),
                "parentNode" | "parentElement" => with_current_browser(|h| {
                    Some(
                        h.dom
                            .node(eid)
                            .and_then(|n| n.parent)
                            .map(|pid| h.dom.handle(pid))
                            .unwrap_or(StateValue::Null),
                    )
                }),
                "children" | "childNodes" => with_current_browser(|h| {
                    let list = h
                        .dom
                        .node(eid)
                        .map(|n| {
                            n.children
                                .iter()
                                .filter(|cid| {
                                    prop == "childNodes"
                                        || h.dom.node(**cid).is_some_and(|c| c.node_type == 1)
                                })
                                .map(|cid| h.dom.handle(*cid))
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    Some(StateValue::Array(list))
                }),
                "firstChild" => with_current_browser(|h| {
                    Some(
                        h.dom
                            .node(eid)
                            .and_then(|n| n.children.first().copied())
                            .map(|cid| h.dom.handle(cid))
                            .unwrap_or(StateValue::Null),
                    )
                }),
                "lastChild" => with_current_browser(|h| {
                    Some(
                        h.dom
                            .node(eid)
                            .and_then(|n| n.children.last().copied())
                            .map(|cid| h.dom.handle(cid))
                            .unwrap_or(StateValue::Null),
                    )
                }),
                "nextSibling" => with_current_browser(|h| {
                    let pid = h.dom.node(eid).and_then(|n| n.parent);
                    let res = pid
                        .and_then(|p| h.dom.node(p))
                        .and_then(|pnode| {
                            pnode
                                .children
                                .iter()
                                .position(|c| *c == eid)
                                .and_then(|i| pnode.children.get(i + 1).copied())
                        })
                        .map(|cid| h.dom.handle(cid))
                        .unwrap_or(StateValue::Null);
                    Some(res)
                }),
                "previousSibling" => with_current_browser(|h| {
                    let pid = h.dom.node(eid).and_then(|n| n.parent);
                    let res = pid
                        .and_then(|p| h.dom.node(p))
                        .and_then(|pnode| {
                            pnode.children.iter().position(|c| *c == eid).and_then(|i| {
                                i.checked_sub(1)
                                    .and_then(|j| pnode.children.get(j).copied())
                            })
                        })
                        .map(|cid| h.dom.handle(cid))
                        .unwrap_or(StateValue::Null);
                    Some(res)
                }),
                "offsetWidth" | "clientWidth" => {
                    Some(aot_get_bounding_client_rect(recv).get_prop("width"))
                }
                "offsetHeight" | "clientHeight" => {
                    Some(aot_get_bounding_client_rect(recv).get_prop("height"))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Applies live property writes on `Element` / `Text` / `CSSStyleDeclaration` inside `BrowserHost`.
pub fn aot_browser_set_prop(recv: &StateValue, prop: &str, val: &StateValue) -> bool {
    let ty = recv.get_prop("__type").display();
    if ty == "Document" && prop == "adoptedStyleSheets" {
        let ids: Vec<i64> = val
            .items()
            .iter()
            .filter_map(|s| {
                let sid = s.get_prop("__sheet_id").as_i64();
                if sid > 0 {
                    Some(sid)
                } else {
                    None
                }
            })
            .collect();
        with_current_browser(|h| h.dom.set_adopted_stylesheets(ids));
        return true;
    }
    if ty == "CSSStyleSheet" && prop == "disabled" {
        let sid = recv.get_prop("__sheet_id").as_i64();
        with_current_browser(|h| {
            if let Some(s) = h.dom.stylesheet_mut(sid) {
                s.disabled = val.as_bool();
            }
        });
        return true;
    }
    if ty == "DomEvent" {
        let ev_id = recv.get_prop("__event_id").as_i64();
        with_current_browser(|h| {
            if let Some(st) = h.active_events.get_mut(&ev_id) {
                if prop == "cancelBubble" && val.as_bool() {
                    st.propagation_stopped = true;
                } else if prop == "returnValue" && !val.as_bool() && st.cancelable {
                    st.default_prevented = true;
                } else {
                    st.props.insert(prop.to_string(), val.clone());
                }
            }
        });
        return true;
    }
    let Some(eid) = extract_dom_id(recv) else {
        return false;
    };
    match ty.as_str() {
        "CSSStyleDeclaration" => {
            let v = if matches!(val, StateValue::Null) {
                String::new()
            } else {
                val.display()
            };
            with_current_browser(|h| {
                if let Some(ev) = h.dom.style_set(eid, prop, &v) {
                    h.record_dom_mutations(vec![ev]);
                }
            });
            true
        }
        "DOMStringMap" => {
            let attr = format!("data-{}", camel_to_kebab(prop));
            let s = val.display();
            with_current_browser(|h| {
                if let Some(ev) = h.dom.set_attribute(eid, &attr, &s) {
                    h.record_dom_mutations(vec![ev]);
                }
            });
            true
        }
        "Element" | "Text" => match prop {
            "id" => {
                let s = val.display();
                with_current_browser(|h| {
                    if let Some(ev) = h.dom.set_attribute(eid, "id", &s) {
                        h.record_dom_mutations(vec![ev]);
                    }
                });
                true
            }
            "src" | "type" => {
                let s = val.display();
                with_current_browser(|h| {
                    if let Some(ev) = h.dom.set_attribute(eid, prop, &s) {
                        h.record_dom_mutations(vec![ev]);
                    }
                });
                true
            }
            "async" => {
                let s = if val.as_bool() { "true" } else { "false" };
                with_current_browser(|h| {
                    if let Some(ev) = h.dom.set_attribute(eid, "async", s) {
                        h.record_dom_mutations(vec![ev]);
                    }
                });
                true
            }
            "onload" | "onerror" => {
                let key = if prop == "onload" {
                    "__pn_onload"
                } else {
                    "__pn_onerror"
                };
                with_current_browser(|h| {
                    h.dom.add_event_listener(eid, key, val.clone());
                });
                true
            }
            "className" => {
                let s = val.display();
                with_current_browser(|h| {
                    if let Some(ev) = h.dom.set_attribute(eid, "class", &s) {
                        h.record_dom_mutations(vec![ev]);
                    }
                });
                true
            }
            "textContent" | "innerText" => {
                let s = if matches!(val, StateValue::Null) {
                    String::new()
                } else {
                    val.display()
                };
                with_current_browser(|h| {
                    let evs = h.dom.set_text_content(eid, &s);
                    h.record_dom_mutations(evs);
                });
                true
            }
            _ => false,
        },
        _ => false,
    }
}

pub fn aot_browser_set_nested_prop(recv: &StateValue, path: &[&str], val: &StateValue) -> bool {
    if path.is_empty() {
        return false;
    }
    let mut cur = recv.clone();
    for &seg in &path[..path.len() - 1] {
        let Some(next) = aot_browser_prop(&cur, seg) else {
            return false;
        };
        cur = next;
    }
    aot_browser_set_prop(&cur, path[path.len() - 1], val)
}

fn camel_to_kebab(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (idx, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if idx > 0 {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn kebab_to_camel(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut upper_next = false;
    for ch in s.chars() {
        if ch == '-' {
            upper_next = true;
        } else if upper_next {
            for uc in ch.to_uppercase() {
                out.push(uc);
            }
            upper_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_TRACE: Mutex<Vec<(usize, f64)>> = Mutex::new(Vec::new());
    static TEST_CANCEL_FLAG: AtomicUsize = AtomicUsize::new(0);

    fn mock_dispatcher(fn_id: usize, args: &[StateValue]) -> StateValue {
        match fn_id {
            1 => {
                let ts = args.first().map(StateValue::as_f64).unwrap_or(0.0);
                TEST_TRACE.lock().unwrap().push((1, ts));
                if TEST_CANCEL_FLAG.load(Ordering::SeqCst) > 0 {
                    let cancel_id = TEST_CANCEL_FLAG.swap(0, Ordering::SeqCst) as i64;
                    aot_cancel_animation_frame(&StateValue::Int(cancel_id));
                }
            }
            2 => {
                let ts = args.first().map(StateValue::as_f64).unwrap_or(0.0);
                TEST_TRACE.lock().unwrap().push((2, ts));
            }
            3 => {
                // Re-entrant rAF must schedule onto next frame, not spin inside current frame.
                let ts = args.first().map(StateValue::as_f64).unwrap_or(0.0);
                TEST_TRACE.lock().unwrap().push((3, ts));
                aot_request_animation_frame(&StateValue::Text("__pn_fn:4".into()));
            }
            4 => {
                let ts = args.first().map(StateValue::as_f64).unwrap_or(0.0);
                TEST_TRACE.lock().unwrap().push((4, ts));
            }
            _ => {}
        }
        StateValue::Null
    }

    #[test]
    fn raf_fifo_cancellation_and_next_frame_reentrancy() {
        TEST_TRACE.lock().unwrap().clear();
        TEST_CANCEL_FLAG.store(0, Ordering::SeqCst);

        let host = Arc::new(Mutex::new(BrowserHost::new()));
        host.lock().unwrap().set_dispatcher(Some(mock_dispatcher));
        let _scope = BrowserContextScope::enter(Arc::clone(&host));

        let id1 = aot_request_animation_frame(&StateValue::Text("__pn_fn:1".into())).as_i64();
        let id2 = aot_request_animation_frame(&StateValue::Text("__pn_fn:2".into())).as_i64();
        let id3 = aot_request_animation_frame(&StateValue::Text("__pn_fn:3".into())).as_i64();
        assert!(id1 < id2 && id2 < id3);
        TEST_CANCEL_FLAG.store(id2 as usize, Ordering::SeqCst);

        // Callback 1 cancels callback 2 mid-frame, callback 3 enqueues callback 4 for frame 2.
        let ran1 = step_host_frame(&host, 16.67);
        assert_eq!(ran1, 2);
        let trace1 = TEST_TRACE.lock().unwrap().clone();
        assert_eq!(trace1, vec![(1, 16.67), (3, 16.67)]);

        let ran2 = step_host_frame(&host, 33.33);
        assert_eq!(ran2, 1);
        let trace2 = TEST_TRACE.lock().unwrap().clone();
        assert_eq!(trace2, vec![(1, 16.67), (3, 16.67), (4, 33.33)]);
    }

    #[test]
    fn match_media_and_observers_track_real_viewport_changes() {
        let host = Arc::new(Mutex::new(BrowserHost::new()));
        let mut h = host.lock().unwrap();
        h.sync_layout_state(
            BrowserViewport {
                width: 1280.0,
                height: 720.0,
                device_pixel_ratio: 2.0,
                prefers_dark: true,
                prefers_reduced_motion: false,
            },
            vec![ElementLayoutSnapshot {
                node_id: 10,
                dom_id: Some("box-1".into()),
                tag: "div".into(),
                x: 20.0,
                y: 40.0,
                width: 320.0,
                height: 180.0,
                in_portal: false,
                css_props: style_to_computed_props(
                    "div",
                    &parse_tag_with_classes("div", "bg-blue-600 text-white p-4"),
                    Some(320.0),
                    Some(180.0),
                ),
            }],
        );

        let mq = h.match_media("(min-width: 1024px) and (prefers-color-scheme: dark)");
        assert_eq!(mq.get_prop("matches"), StateValue::Bool(true));

        let rect = h.lookup_dom_rect(&StateValue::Text("box-1".into()));
        assert_eq!(rect.get_prop("x"), StateValue::Float(20.0));
        assert_eq!(rect.get_prop("right"), StateValue::Float(340.0));

        let cs = h.lookup_computed_style(&StateValue::Text("box-1".into()));
        assert_eq!(cs.get_prop("width"), StateValue::Text("320px".into()));
        assert_eq!(
            cs.get_prop("backgroundColor"),
            StateValue::Text("rgb(37, 99, 235)".into())
        );

        let ro = h.create_resize_observer(StateValue::Text("__pn_fn:10".into()));
        let ro_id = ro.get_prop("__obs_id").as_i64();
        h.resize_observer_observe(ro_id, StateValue::Text("box-1".into()));
        assert_eq!(h.drain_queued_callbacks().len(), 1);

        // Repeating layout at same size must NOT fire duplicate ResizeObserver events.
        let vp_cur = h.viewport.clone();
        let snap_same = h.elements_by_key.get("box-1").unwrap().clone();
        h.sync_layout_state(vp_cur.clone(), vec![snap_same.clone()]);
        assert_eq!(h.drain_queued_callbacks().len(), 0);

        // Changing computed box width fires ResizeObserver asynchronously.
        let mut snap_resized = snap_same;
        snap_resized.width = 480.0;
        h.sync_layout_state(vp_cur, vec![snap_resized]);
        let queued = h.drain_queued_callbacks();
        assert_eq!(queued.len(), 1);
        assert_eq!(
            queued[0].1[0]
                .get_index(0)
                .get_prop("contentRect")
                .get_prop("width"),
            StateValue::Float(480.0)
        );
    }

    static MO_TEST_COUNT: AtomicUsize = AtomicUsize::new(0);
    static MO_LAST_LEN: AtomicUsize = AtomicUsize::new(0);

    fn mo_dispatcher(fn_id: usize, args: &[StateValue]) -> StateValue {
        if fn_id == 99 {
            MO_TEST_COUNT.fetch_add(1, Ordering::SeqCst);
            let records = args.first().map(|v| v.items().len()).unwrap_or(0);
            MO_LAST_LEN.store(records, Ordering::SeqCst);
        }
        StateValue::Null
    }

    #[test]
    fn mutation_observer_batches_async_microtasks_and_tracks_live_closure_roots() {
        MO_TEST_COUNT.store(0, Ordering::SeqCst);
        MO_LAST_LEN.store(0, Ordering::SeqCst);

        let host = Arc::new(Mutex::new(BrowserHost::new()));
        host.lock().unwrap().set_dispatcher(Some(mo_dispatcher));
        let _scope = BrowserContextScope::enter(Arc::clone(&host));

        let doc = aot_document_handle();
        let body = aot_browser_prop(&doc, "body").unwrap();
        let el = aot_document_create_element(&StateValue::Text("section".into()));
        let mo = aot_new_mutation_observer(&StateValue::Text("__ping_fn__:99".into()));

        aot_browser_method(
            &mo,
            "observe",
            &[
                body.clone(),
                StateValue::Object(BTreeMap::from([
                    ("childList".into(), StateValue::Bool(true)),
                    ("attributes".into(), StateValue::Bool(true)),
                    ("subtree".into(), StateValue::Bool(true)),
                ])),
            ],
        );

        aot_browser_method(&body, "appendChild", std::slice::from_ref(&el));
        aot_browser_method(
            &el,
            "setAttribute",
            &[
                StateValue::Text("data-state".into()),
                StateValue::Text("open".into()),
            ],
        );
        let style_obj = aot_browser_prop(&el, "style").unwrap();
        aot_browser_set_prop(&style_obj, "width", &StateValue::Text("320px".into()));

        // Mutations are queued synchronously and NOT delivered until microtask flush.
        assert_eq!(MO_TEST_COUNT.load(Ordering::SeqCst), 0);
        assert!(aot_live_fn_ids().contains(&99));

        let flushed = aot_flush_microtasks().as_i64();
        assert_eq!(flushed, 1);
        assert_eq!(MO_TEST_COUNT.load(Ordering::SeqCst), 1);
        assert_eq!(MO_LAST_LEN.load(Ordering::SeqCst), 3);

        // Rect reflects inline style + live connected element.
        assert_eq!(
            aot_get_bounding_client_rect(&el).get_prop("width"),
            StateValue::Float(320.0)
        );

        // Disconnecting clears observer registrations and releases live closure root.
        aot_browser_method(&mo, "disconnect", &[]);
        assert!(!aot_live_fn_ids().contains(&99));
    }

    static EV_LOG: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    fn event_dispatcher(fn_id: usize, args: &[StateValue]) -> StateValue {
        let ev = args.first().cloned().unwrap_or(StateValue::Null);
        let phase = aot_browser_prop(&ev, "eventPhase")
            .map(|v| v.as_i64())
            .unwrap_or(0);
        let cur_id = aot_browser_prop(&ev, "currentTarget")
            .and_then(|v| {
                let s = v.get_prop("id").display();
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
            })
            .unwrap_or_else(|| "win_or_doc".into());
        let label = format!("{fn_id}@p{phase}:{cur_id}");
        EV_LOG.lock().unwrap().push(label);
        if fn_id == 202 {
            aot_browser_method(&ev, "stopPropagation", &[]);
        }
        if fn_id == 203 {
            aot_browser_method(&ev, "preventDefault", &[]);
        }
        StateValue::Null
    }

    #[test]
    fn w3c_three_phase_event_capture_target_bubble_and_cancellation() {
        EV_LOG.lock().unwrap().clear();
        let host = Arc::new(Mutex::new(BrowserHost::new()));
        host.lock().unwrap().set_dispatcher(Some(event_dispatcher));
        let _scope = BrowserContextScope::enter(Arc::clone(&host));

        let doc = aot_document_handle();
        let body = aot_browser_prop(&doc, "body").unwrap();
        let parent = aot_document_create_element(&StateValue::Text("div".into()));
        let child = aot_document_create_element(&StateValue::Text("button".into()));
        aot_browser_set_prop(&parent, "id", &StateValue::Text("outer".into()));
        aot_browser_set_prop(&child, "id", &StateValue::Text("btn".into()));
        aot_browser_method(&body, "appendChild", std::slice::from_ref(&parent));
        aot_browser_method(&parent, "appendChild", std::slice::from_ref(&child));

        aot_browser_method(
            &parent,
            "addEventListener",
            &[
                StateValue::Text("click".into()),
                StateValue::Text("__ping_fn__:201".into()),
                StateValue::Bool(true),
            ],
        );
        aot_browser_method(
            &child,
            "addEventListener",
            &[
                StateValue::Text("click".into()),
                StateValue::Text("__ping_fn__:202".into()),
                StateValue::Bool(false),
            ],
        );
        aot_browser_method(
            &parent,
            "addEventListener",
            &[
                StateValue::Text("click".into()),
                StateValue::Text("__ping_fn__:204".into()),
                StateValue::Bool(false),
            ],
        );

        let ev = aot_new_dom_event(
            "MouseEvent",
            &StateValue::Text("click".into()),
            &StateValue::Object(BTreeMap::from([
                ("bubbles".into(), StateValue::Bool(true)),
                ("cancelable".into(), StateValue::Bool(true)),
            ])),
        );
        let not_canceled = aot_browser_method(&child, "dispatchEvent", std::slice::from_ref(&ev))
            .unwrap()
            .as_bool();
        assert!(not_canceled);
        // 201 captures on outer (p1), 202 runs at target (p2) and stops propagation before 204 bubble!
        assert_eq!(
            *EV_LOG.lock().unwrap(),
            vec!["201@p1:outer".to_string(), "202@p2:btn".to_string()]
        );

        EV_LOG.lock().unwrap().clear();
        aot_browser_method(
            &child,
            "addEventListener",
            &[
                StateValue::Text("keydown".into()),
                StateValue::Text("__ping_fn__:203".into()),
                StateValue::Object(BTreeMap::from([("once".into(), StateValue::Bool(true))])),
            ],
        );
        let kev = aot_new_dom_event(
            "KeyboardEvent",
            &StateValue::Text("keydown".into()),
            &StateValue::Object(BTreeMap::from([
                ("key".into(), StateValue::Text("Escape".into())),
                ("cancelable".into(), StateValue::Bool(true)),
                ("bubbles".into(), StateValue::Bool(true)),
            ])),
        );
        let res = aot_browser_method(&child, "dispatchEvent", std::slice::from_ref(&kev))
            .unwrap()
            .as_bool();
        assert!(!res); // preventDefault() returns false
        assert_eq!(EV_LOG.lock().unwrap().len(), 1);
        // Second dispatch does NOT fire removed `{ once: true }` listener:
        EV_LOG.lock().unwrap().clear();
        let res2 = aot_browser_method(&child, "dispatchEvent", std::slice::from_ref(&kev))
            .unwrap()
            .as_bool();
        assert!(res2);
        assert!(EV_LOG.lock().unwrap().is_empty());
    }

    #[test]
    fn css_style_sheet_insert_rule_updates_get_computed_style() {
        let host = Arc::new(Mutex::new(BrowserHost::new()));
        let _scope = BrowserContextScope::enter(Arc::clone(&host));
        let doc = aot_document_handle();
        let head = aot_browser_prop(&doc, "head").unwrap();
        let body = aot_browser_prop(&doc, "body").unwrap();

        let style_el = aot_document_create_element(&StateValue::Text("style".into()));
        aot_browser_method(&head, "appendChild", std::slice::from_ref(&style_el));
        let sheet = aot_browser_prop(&style_el, "sheet").unwrap();
        aot_browser_method(
            &sheet,
            "insertRule",
            &[StateValue::Text(":root { --brand: #ef4444; }".into())],
        );
        aot_browser_method(
            &sheet,
            "insertRule",
            &[StateValue::Text(
                ".pill { background-color: var(--brand); border-radius: 10px; }".into(),
            )],
        );

        let pill = aot_document_create_element(&StateValue::Text("div".into()));
        aot_browser_set_prop(&pill, "className", &StateValue::Text("pill".into()));
        aot_browser_method(&body, "appendChild", std::slice::from_ref(&pill));

        let cs = aot_get_computed_style(&pill);
        assert_eq!(
            cs.get_prop("backgroundColor"),
            StateValue::Text("rgb(239, 68, 68)".into())
        );
        assert_eq!(cs.get_prop("borderRadius"), StateValue::Text("10px".into()));
        assert_eq!(
            aot_browser_method(
                &cs,
                "getPropertyValue",
                &[StateValue::Text("--brand".into())]
            ),
            Some(StateValue::Text("#ef4444".into()))
        );
    }

    #[test]
    fn native_memory_dom_events_stylesheets_observers_stress_2000_cycles() {
        let host = Arc::new(Mutex::new(BrowserHost::new()));
        let _scope = BrowserContextScope::enter(Arc::clone(&host));
        let doc = aot_document_handle();
        let body = aot_browser_prop(&doc, "body").unwrap();
        let baseline_nodes = host.lock().unwrap().dom.node_count();

        // Pinned live root listener & observer that MUST survive GC across 2,000 transient cycles.
        let pinned_fn = StateValue::Text("__ping_fn__:777".into());
        aot_browser_method(
            &body,
            "addEventListener",
            &[StateValue::Text("click".into()), pinned_fn.clone()],
        );
        let pinned_obs = aot_new_mutation_observer(&StateValue::Text("__ping_fn__:778".into()));
        aot_browser_method(
            &pinned_obs,
            "observe",
            &[
                body.clone(),
                StateValue::Object(BTreeMap::from([(
                    "childList".into(),
                    StateValue::Bool(true),
                )])),
            ],
        );

        for i in 0..2000usize {
            let el = aot_document_create_element(&StateValue::Text("div".into()));
            let style_el = aot_document_create_element(&StateValue::Text("style".into()));
            let transient_cb = StateValue::Text(format!("__ping_fn__:{}", 10_000 + i));
            aot_browser_method(&body, "appendChild", std::slice::from_ref(&el));
            aot_browser_method(&body, "appendChild", std::slice::from_ref(&style_el));
            let sheet = aot_browser_prop(&style_el, "sheet").unwrap();
            aot_browser_method(
                &sheet,
                "insertRule",
                &[StateValue::Text(".dyn { color: #2563eb; }".into())],
            );
            aot_browser_method(
                &el,
                "addEventListener",
                &[
                    StateValue::Text("click".into()),
                    transient_cb.clone(),
                    StateValue::Bool(true),
                ],
            );
            let ev = aot_new_dom_event(
                "MouseEvent",
                &StateValue::Text("click".into()),
                &StateValue::Object(BTreeMap::from([("bubbles".into(), StateValue::Bool(true))])),
            );
            let _ = aot_browser_method(&el, "dispatchEvent", std::slice::from_ref(&ev));
            aot_browser_method(
                &el,
                "removeEventListener",
                &[
                    StateValue::Text("click".into()),
                    transient_cb,
                    StateValue::Bool(true),
                ],
            );

            let obs =
                aot_new_mutation_observer(&StateValue::Text(format!("__ping_fn__:{}", 20_000 + i)));
            aot_browser_method(
                &obs,
                "observe",
                &[
                    el.clone(),
                    StateValue::Object(BTreeMap::from([(
                        "attributes".into(),
                        StateValue::Bool(true),
                    )])),
                ],
            );
            aot_browser_method(&obs, "disconnect", &[]);

            let raf_id = aot_request_animation_frame(&StateValue::Text(format!(
                "__ping_fn__:{}",
                30_000 + i
            )));
            let _ = aot_cancel_animation_frame(&raf_id);

            let eid = extract_dom_id(&el).unwrap();
            let sid = extract_dom_id(&style_el).unwrap();
            aot_browser_method(&el, "remove", &[]);
            aot_browser_method(&style_el, "remove", &[]);
            with_current_browser(|h| {
                h.dom.prune_disconnected_node(eid);
                h.dom.prune_disconnected_node(sid);
            });
        }
        let _ = aot_flush_microtasks();
        let _ = step_host_frame(&host, 33.3);

        let guard = host.lock().unwrap();
        assert_eq!(guard.dom.node_count(), baseline_nodes);
        assert_eq!(guard.mutation_observers.observer_count(), 1);
        assert_eq!(guard.pending_raf_count(), 0);
        assert!(guard.active_events.len() <= 4096);
        let mut live = HashSet::new();
        guard.collect_live_fn_ids(&mut live);
        assert!(live.contains(&777));
        assert!(live.contains(&778));
        assert!(!live.contains(&10_000));
        assert!(!live.contains(&20_000));
        assert!(!live.contains(&30_000));
    }
}
