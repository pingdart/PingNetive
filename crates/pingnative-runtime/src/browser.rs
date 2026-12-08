//! Native Browser Compatibility Runtime (`Phase 13.6`)
//!
//! Provides zero-JS-engine native implementations of standard browser primitives
//! (`requestAnimationFrame`, `cancelAnimationFrame`, `performance.now`,
//! `ResizeObserver`, `IntersectionObserver`, `matchMedia`, `getBoundingClientRect`,
//! `getComputedStyle`, and live window metrics) bound to `PingEngine` layout and
//! frame pacing.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use pingnative_css::{parse_tag_with_classes, Color, FlexDirection, Style};

use crate::StateValue;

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

pub struct BrowserHost {
    pub viewport: BrowserViewport,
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
    layout_generation: u64,
}

impl std::fmt::Debug for BrowserHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserHost")
            .field("viewport", &self.viewport)
            .field("frame_epoch", &self.frame_epoch)
            .field("raf_queue_len", &self.raf_queue.len())
            .field("resize_observers", &self.resize_observers.len())
            .field("intersection_observers", &self.intersection_observers.len())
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
            layout_generation: 0,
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
    static FALLBACK_THREAD_HOST: Arc<Mutex<BrowserHost>> = Arc::new(Mutex::new(BrowserHost::new()));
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

/// Steps all queued `requestAnimationFrame` callbacks due for the current frame and any
/// queued layout/media observer callbacks using the registered AOT dispatcher.
pub fn step_host_frame(host: &Arc<Mutex<BrowserHost>>, now_ms: f64) -> usize {
    let (due_raf, queued_obs, disp) = {
        let mut guard = host.lock().unwrap_or_else(|e| e.into_inner());
        let raf = guard.take_due_animation_frames();
        let obs = guard.drain_queued_callbacks();
        (raf, obs, guard.dispatcher())
    };
    let mut executed = 0usize;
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

// ---------------------------------------------------------------------------
// Direct AOT-callable browser API entrypoints (zero JS VM)
// ---------------------------------------------------------------------------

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

/// Dispatches instance methods on `MediaQueryList`, `CSSStyleDeclaration`,
/// `ResizeObserver`, `IntersectionObserver`, and element `getBoundingClientRect()`.
pub fn aot_browser_method(
    recv: &StateValue,
    method: &str,
    args: &[StateValue],
) -> Option<StateValue> {
    if method == "getBoundingClientRect" {
        return Some(aot_get_bounding_client_rect(recv));
    }
    let ty = recv.get_prop("__type").display();
    match (ty.as_str(), method) {
        ("CSSStyleDeclaration", "getPropertyValue") => {
            let prop = args.first().map(StateValue::display).unwrap_or_default();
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
        _ => None,
    }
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
}
