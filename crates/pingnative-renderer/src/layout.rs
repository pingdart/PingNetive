use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use pingnative_css::{AlignItems, Dimension, FlexDirection, JustifyContent, Style};
use pingnative_runtime::{EventId, PortalSpec, RenderNode};

const TEXT_CACHE_CAP: usize = 4096;
const WRAP_CACHE_CAP: usize = 2048;
const SUBTREE_CACHE_CAP: usize = 2048;

static DISPLAY_SCALE_CENTI: AtomicU32 = AtomicU32::new(100);
static METRIC_LAYOUT_PASSES: AtomicU64 = AtomicU64::new(0);
static METRIC_TEXT_HITS: AtomicU64 = AtomicU64::new(0);
static METRIC_TEXT_MISSES: AtomicU64 = AtomicU64::new(0);
static METRIC_WRAP_HITS: AtomicU64 = AtomicU64::new(0);
static METRIC_WRAP_MISSES: AtomicU64 = AtomicU64::new(0);
static METRIC_INTRINSIC_HITS: AtomicU64 = AtomicU64::new(0);
static METRIC_INTRINSIC_MISSES: AtomicU64 = AtomicU64::new(0);
static METRIC_SUBTREE_HITS: AtomicU64 = AtomicU64::new(0);
static METRIC_SUBTREE_MISSES: AtomicU64 = AtomicU64::new(0);
static METRIC_DISPLAY_LIST_REUSES: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayoutPerfMetrics {
    pub layout_passes: u64,
    pub text_cache_hits: u64,
    pub text_cache_misses: u64,
    pub wrap_cache_hits: u64,
    pub wrap_cache_misses: u64,
    pub intrinsic_memo_hits: u64,
    pub intrinsic_memo_misses: u64,
    pub subtree_cache_hits: u64,
    pub subtree_cache_misses: u64,
    pub display_list_reuses: u64,
    pub text_cache_len: usize,
    pub wrap_cache_len: usize,
}

struct TextCacheEntry {
    text: String,
    size_tenths: u32,
    bold: bool,
    family: Option<String>,
    scale_centi: u32,
    value: (f32, f32),
}

struct BoundedTextCache {
    buckets: HashMap<u64, Vec<TextCacheEntry>>,
    order: VecDeque<u64>,
    len: usize,
}

impl BoundedTextCache {
    fn with_capacity(cap: usize) -> Self {
        Self {
            buckets: HashMap::with_capacity(cap),
            order: VecDeque::with_capacity(cap),
            len: 0,
        }
    }

    fn get(
        &self,
        hash: u64,
        text: &str,
        size_tenths: u32,
        bold: bool,
        family: Option<&str>,
        scale_centi: u32,
    ) -> Option<(f32, f32)> {
        let bucket = self.buckets.get(&hash)?;
        bucket
            .iter()
            .find(|e| {
                e.size_tenths == size_tenths
                    && e.bold == bold
                    && e.scale_centi == scale_centi
                    && e.family.as_deref() == family
                    && e.text == text
            })
            .map(|e| e.value)
    }

    fn insert(&mut self, hash: u64, entry: TextCacheEntry) {
        if self.len >= TEXT_CACHE_CAP {
            if let Some(old_hash) = self.order.pop_front() {
                if let Some(bucket) = self.buckets.get_mut(&old_hash) {
                    if !bucket.is_empty() {
                        bucket.remove(0);
                        self.len = self.len.saturating_sub(1);
                    }
                    if bucket.is_empty() {
                        self.buckets.remove(&old_hash);
                    }
                }
            }
        }
        self.buckets.entry(hash).or_default().push(entry);
        self.order.push_back(hash);
        self.len += 1;
    }

    fn clear(&mut self) {
        self.buckets.clear();
        self.order.clear();
        self.len = 0;
    }
}

struct WrapCacheEntry {
    text: String,
    max_w_tenths: i32,
    size_tenths: u32,
    bold: bool,
    family: Option<String>,
    scale_centi: u32,
    value: Vec<String>,
}

struct BoundedWrapCache {
    buckets: HashMap<u64, Vec<WrapCacheEntry>>,
    order: VecDeque<u64>,
    len: usize,
}

impl BoundedWrapCache {
    fn with_capacity(cap: usize) -> Self {
        Self {
            buckets: HashMap::with_capacity(cap),
            order: VecDeque::with_capacity(cap),
            len: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn get(
        &self,
        hash: u64,
        text: &str,
        max_w_tenths: i32,
        size_tenths: u32,
        bold: bool,
        family: Option<&str>,
        scale_centi: u32,
    ) -> Option<&Vec<String>> {
        let bucket = self.buckets.get(&hash)?;
        bucket
            .iter()
            .find(|e| {
                e.max_w_tenths == max_w_tenths
                    && e.size_tenths == size_tenths
                    && e.bold == bold
                    && e.scale_centi == scale_centi
                    && e.family.as_deref() == family
                    && e.text == text
            })
            .map(|e| &e.value)
    }

    fn insert(&mut self, hash: u64, entry: WrapCacheEntry) {
        if self.len >= WRAP_CACHE_CAP {
            if let Some(old_hash) = self.order.pop_front() {
                if let Some(bucket) = self.buckets.get_mut(&old_hash) {
                    if !bucket.is_empty() {
                        bucket.remove(0);
                        self.len = self.len.saturating_sub(1);
                    }
                    if bucket.is_empty() {
                        self.buckets.remove(&old_hash);
                    }
                }
            }
        }
        self.buckets.entry(hash).or_default().push(entry);
        self.order.push_back(hash);
        self.len += 1;
    }

    fn clear(&mut self) {
        self.buckets.clear();
        self.order.clear();
        self.len = 0;
    }
}

static TEXT_MEASURE_CACHE: OnceLock<Mutex<BoundedTextCache>> = OnceLock::new();
static WRAP_TEXT_CACHE: OnceLock<Mutex<BoundedWrapCache>> = OnceLock::new();

fn text_cache() -> &'static Mutex<BoundedTextCache> {
    TEXT_MEASURE_CACHE.get_or_init(|| Mutex::new(BoundedTextCache::with_capacity(256)))
}

fn wrap_cache() -> &'static Mutex<BoundedWrapCache> {
    WRAP_TEXT_CACHE.get_or_init(|| Mutex::new(BoundedWrapCache::with_capacity(128)))
}

fn hash_text_lookup(
    text: &str,
    size_tenths: u32,
    bold: bool,
    family: Option<&str>,
    scale_centi: u32,
) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    size_tenths.hash(&mut h);
    bold.hash(&mut h);
    family.hash(&mut h);
    scale_centi.hash(&mut h);
    h.finish()
}

fn hash_wrap_lookup(
    text: &str,
    max_w_tenths: i32,
    size_tenths: u32,
    bold: bool,
    family: Option<&str>,
    scale_centi: u32,
) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    max_w_tenths.hash(&mut h);
    size_tenths.hash(&mut h);
    bold.hash(&mut h);
    family.hash(&mut h);
    scale_centi.hash(&mut h);
    h.finish()
}

fn quantize_tenths(v: f32) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    (v * 10.0).round() as i32
}

/// Update active display scale used for cache keying; clears caches if scale changed.
pub fn set_layout_display_scale(scale: f32) {
    let clamped = if scale.is_finite() && scale > 0.25 {
        scale
    } else {
        1.0
    };
    let next = (clamped * 100.0).round() as u32;
    let prev = DISPLAY_SCALE_CENTI.swap(next, Ordering::Relaxed);
    if prev != next {
        clear_layout_caches();
    }
}

/// Returns configured bounds for layout caches `(text, wrap, subtree)`.
pub fn layout_cache_caps() -> (usize, usize, usize) {
    (TEXT_CACHE_CAP, WRAP_CACHE_CAP, SUBTREE_CACHE_CAP)
}

/// Clear bounded text measurement and line-wrapping caches (e.g. after runtime font load).
pub fn clear_layout_caches() {
    if let Ok(mut g) = text_cache().lock() {
        g.clear();
    }
    if let Ok(mut g) = wrap_cache().lock() {
        g.clear();
    }
}

pub fn reset_layout_perf_metrics() {
    METRIC_LAYOUT_PASSES.store(0, Ordering::Relaxed);
    METRIC_TEXT_HITS.store(0, Ordering::Relaxed);
    METRIC_TEXT_MISSES.store(0, Ordering::Relaxed);
    METRIC_WRAP_HITS.store(0, Ordering::Relaxed);
    METRIC_WRAP_MISSES.store(0, Ordering::Relaxed);
    METRIC_INTRINSIC_HITS.store(0, Ordering::Relaxed);
    METRIC_INTRINSIC_MISSES.store(0, Ordering::Relaxed);
    METRIC_SUBTREE_HITS.store(0, Ordering::Relaxed);
    METRIC_SUBTREE_MISSES.store(0, Ordering::Relaxed);
    METRIC_DISPLAY_LIST_REUSES.store(0, Ordering::Relaxed);
}

pub fn layout_perf_metrics() -> LayoutPerfMetrics {
    let text_cache_len = text_cache().lock().map(|g| g.len).unwrap_or(0);
    let wrap_cache_len = wrap_cache().lock().map(|g| g.len).unwrap_or(0);
    LayoutPerfMetrics {
        layout_passes: METRIC_LAYOUT_PASSES.load(Ordering::Relaxed),
        text_cache_hits: METRIC_TEXT_HITS.load(Ordering::Relaxed),
        text_cache_misses: METRIC_TEXT_MISSES.load(Ordering::Relaxed),
        wrap_cache_hits: METRIC_WRAP_HITS.load(Ordering::Relaxed),
        wrap_cache_misses: METRIC_WRAP_MISSES.load(Ordering::Relaxed),
        intrinsic_memo_hits: METRIC_INTRINSIC_HITS.load(Ordering::Relaxed),
        intrinsic_memo_misses: METRIC_INTRINSIC_MISSES.load(Ordering::Relaxed),
        subtree_cache_hits: METRIC_SUBTREE_HITS.load(Ordering::Relaxed),
        subtree_cache_misses: METRIC_SUBTREE_MISSES.load(Ordering::Relaxed),
        display_list_reuses: METRIC_DISPLAY_LIST_REUSES.load(Ordering::Relaxed),
        text_cache_len,
        wrap_cache_len,
    }
}

pub fn record_display_list_reuse() {
    METRIC_DISPLAY_LIST_REUSES.fetch_add(1, Ordering::Relaxed);
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LayoutRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl LayoutRect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }
}

#[derive(Debug, Clone)]
pub struct LayoutNode {
    pub id: u32,
    pub dom_id: Option<String>,
    pub tag: String,
    pub rect: LayoutRect,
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
    pub portal: Option<PortalSpec>,
    pub virtual_scroll_id: Option<u32>,
    pub a11y_role: Option<String>,
    pub a11y_set_size: Option<usize>,
    pub a11y_pos_in_set: Option<usize>,
    pub children: Vec<LayoutNode>,
}

pub fn estimate_text_size(text: &str, font_size: f32, bold: bool) -> (f32, f32) {
    estimate_text_size_for_font(text, font_size, bold, None)
}

pub fn estimate_text_size_for_font(
    text: &str,
    font_size: f32,
    bold: bool,
    font_family: Option<&str>,
) -> (f32, f32) {
    let size_tenths = quantize_tenths(font_size).max(1) as u32;
    let scale_centi = DISPLAY_SCALE_CENTI.load(Ordering::Relaxed);
    let h = hash_text_lookup(text, size_tenths, bold, font_family, scale_centi);
    if let Ok(guard) = text_cache().lock() {
        if let Some(cached) = guard.get(h, text, size_tenths, bold, font_family, scale_centi) {
            METRIC_TEXT_HITS.fetch_add(1, Ordering::Relaxed);
            return cached;
        }
    }
    METRIC_TEXT_MISSES.fetch_add(1, Ordering::Relaxed);

    let computed = estimate_text_size_uncached(text, font_size, bold, font_family);
    if let Ok(mut guard) = text_cache().lock() {
        guard.insert(
            h,
            TextCacheEntry {
                text: text.to_string(),
                size_tenths,
                bold,
                family: font_family.map(str::to_string),
                scale_centi,
                value: computed,
            },
        );
    }
    computed
}

fn estimate_text_size_uncached(
    text: &str,
    font_size: f32,
    bold: bool,
    font_family: Option<&str>,
) -> (f32, f32) {
    #[cfg(target_os = "windows")]
    if let Some(size) =
        crate::win32_font::measure_text_gdi_with_font(text, font_size, bold, font_family)
    {
        return size;
    }
    #[cfg(target_os = "macos")]
    if let Some(size) =
        crate::macos_font::measure_text_ct_with_font(text, font_size, bold, font_family)
    {
        return size;
    }
    #[cfg(target_os = "linux")]
    if let Some(size) =
        crate::linux_font::measure_text_pango_with_font(text, font_size, bold, font_family)
    {
        return size;
    }
    let count = text.chars().count();
    let char_count = count.max(1) as f32;
    let factor = if font_family == Some("mono") {
        0.60
    } else if bold {
        0.66
    } else {
        0.54
    };
    let extra = if count <= 6 { 4.0 } else { 0.0 };
    let width = char_count * font_size * factor + extra;
    let height = font_size * 1.35;
    (width, height)
}

pub fn effective_line_height(style: &Style) -> f32 {
    if let Some(px) = style.line_height_px {
        return px.max(style.font_size);
    }
    if let Some(mult) = style.line_height_mult {
        return (style.font_size * mult).max(style.font_size);
    }
    let ff = style.font_family.as_draw_family();
    estimate_text_size_for_font("Ag", style.font_size, style.font_bold, ff.as_deref()).1
}

pub fn truncate_text_to_width(text: &str, max_width: f32, font_size: f32, bold: bool) -> String {
    truncate_text_to_width_for_font(text, max_width, font_size, bold, None)
}

pub fn truncate_text_to_width_for_font(
    text: &str,
    max_width: f32,
    font_size: f32,
    bold: bool,
    font_family: Option<&str>,
) -> String {
    if max_width <= 0.0
        || estimate_text_size_for_font(text, font_size, bold, font_family).0 <= max_width
    {
        return text.to_string();
    }
    let ellipsis = "...";
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>() + ellipsis;
        if estimate_text_size_for_font(&candidate, font_size, bold, font_family).0 <= max_width {
            return candidate;
        }
    }
    ellipsis.to_string()
}

pub fn wrap_text(text: &str, max_width: f32, font_size: f32, bold: bool) -> Vec<String> {
    wrap_text_for_font(text, max_width, font_size, bold, None)
}

pub fn wrap_text_for_font(
    text: &str,
    max_width: f32,
    font_size: f32,
    bold: bool,
    font_family: Option<&str>,
) -> Vec<String> {
    if text.is_empty() || max_width <= 0.0 {
        return vec![text.to_string()];
    }
    let max_w_tenths = quantize_tenths(max_width);
    let size_tenths = quantize_tenths(font_size).max(1) as u32;
    let scale_centi = DISPLAY_SCALE_CENTI.load(Ordering::Relaxed);
    let h = hash_wrap_lookup(
        text,
        max_w_tenths,
        size_tenths,
        bold,
        font_family,
        scale_centi,
    );
    if let Ok(guard) = wrap_cache().lock() {
        if let Some(cached) = guard.get(
            h,
            text,
            max_w_tenths,
            size_tenths,
            bold,
            font_family,
            scale_centi,
        ) {
            METRIC_WRAP_HITS.fetch_add(1, Ordering::Relaxed);
            return cached.clone();
        }
    }
    METRIC_WRAP_MISSES.fetch_add(1, Ordering::Relaxed);

    let computed = wrap_text_uncached(text, max_width, font_size, bold, font_family);
    if let Ok(mut guard) = wrap_cache().lock() {
        guard.insert(
            h,
            WrapCacheEntry {
                text: text.to_string(),
                max_w_tenths,
                size_tenths,
                bold,
                family: font_family.map(str::to_string),
                scale_centi,
                value: computed.clone(),
            },
        );
    }
    computed
}

fn wrap_text_uncached(
    text: &str,
    max_width: f32,
    font_size: f32,
    bold: bool,
    font_family: Option<&str>,
) -> Vec<String> {
    if estimate_text_size_for_font(text, font_size, bold, font_family).0 <= max_width {
        return vec![text.to_string()];
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() <= 1 {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in words {
        if current.is_empty() {
            current.push_str(word);
        } else {
            let candidate = format!("{current} {word}");
            if estimate_text_size_for_font(&candidate, font_size, bold, font_family).0 <= max_width
            {
                current = candidate;
            } else {
                lines.push(current);
                current = word.to_string();
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct SubtreeLayoutKey {
    sig: u64,
    avail_w: Option<i32>,
    avail_h: Option<i32>,
    forced_w: Option<i32>,
    forced_h: Option<i32>,
    is_root: bool,
    viewport_w: i32,
    viewport_h: i32,
}

#[derive(Debug, Default)]
pub struct LayoutFrameCache {
    subtrees: HashMap<SubtreeLayoutKey, LayoutNode>,
}

impl LayoutFrameCache {
    pub fn new() -> Self {
        Self {
            subtrees: HashMap::with_capacity(64),
        }
    }

    pub fn clear(&mut self) {
        self.subtrees.clear();
    }
}

type IntrinsicMemoMap = HashMap<(u64, Option<i32>, Option<i32>), (f32, f32)>;

struct LayoutPassCtx<'a> {
    sigs: HashMap<usize, u64>,
    intrinsic_memo: IntrinsicMemoMap,
    prev_subtrees: Option<&'a HashMap<SubtreeLayoutKey, LayoutNode>>,
    next_subtrees: HashMap<SubtreeLayoutKey, LayoutNode>,
}

impl<'a> LayoutPassCtx<'a> {
    fn sig_for(&self, node: &RenderNode) -> u64 {
        self.sigs
            .get(&(node as *const RenderNode as usize))
            .copied()
            .unwrap_or(0)
    }
}

fn node_ptr_key(node: &RenderNode) -> usize {
    node as *const RenderNode as usize
}

/// Computes deterministic recursive structural signature for a `RenderNode` tree.
pub fn subtree_signature(node: &RenderNode) -> u64 {
    compute_node_signature(node, None)
}

fn compute_node_signature(node: &RenderNode, mut table: Option<&mut HashMap<usize, u64>>) -> u64 {
    let mut h = DefaultHasher::new();
    node.id.hash(&mut h);
    node.dom_id.hash(&mut h);
    node.key.hash(&mut h);
    node.tag.hash(&mut h);
    node.style.hash_into(&mut h);
    node.text.hash(&mut h);
    node.image_src.hash(&mut h);
    node.svg_markup.hash(&mut h);
    node.on_click.hash(&mut h);
    node.on_click_nav.hash(&mut h);
    node.input_slot.hash(&mut h);
    node.on_change.hash(&mut h);
    node.on_submit.hash(&mut h);
    node.is_password.hash(&mut h);
    node.placeholder.hash(&mut h);
    if let Some(p) = &node.portal {
        1u8.hash(&mut h);
        p.container_id.hash(&mut h);
        p.kind.hash(&mut h);
        p.layer.hash(&mut h);
        p.trap_focus.hash(&mut h);
        p.close_on_escape.hash(&mut h);
        p.close_on_outside_click.hash(&mut h);
        p.on_dismiss.hash(&mut h);
    } else {
        0u8.hash(&mut h);
    }
    if let Some(v) = &node.virtual_spec {
        1u8.hash(&mut h);
        v.kind.hash(&mut h);
        v.total_count.hash(&mut h);
        v.estimated_item_size.to_bits().hash(&mut h);
        v.overscan.hash(&mut h);
        v.horizontal.hash(&mut h);
        v.columns.hash(&mut h);
        v.gap.to_bits().hash(&mut h);
        v.scroll_id.hash(&mut h);
        v.builder_sig.hash(&mut h);
        v.sections.hash(&mut h);
    } else {
        0u8.hash(&mut h);
    }
    node.children.len().hash(&mut h);
    for child in &node.children {
        let child_sig = compute_node_signature(child, table.as_deref_mut());
        child_sig.hash(&mut h);
    }
    let sig = h.finish();
    if let Some(map) = table {
        map.insert(node_ptr_key(node), sig);
    }
    sig
}

pub fn compute_layout(root: &RenderNode, viewport_w: f32, viewport_h: f32) -> LayoutNode {
    METRIC_LAYOUT_PASSES.fetch_add(1, Ordering::Relaxed);
    let styled_root = resolve_inherited_styles(root, None, viewport_w);
    let mut sigs = HashMap::with_capacity(64);
    let _ = compute_node_signature(&styled_root, Some(&mut sigs));
    let mut ctx = LayoutPassCtx {
        sigs,
        intrinsic_memo: HashMap::with_capacity(64),
        prev_subtrees: None,
        next_subtrees: HashMap::new(),
    };
    layout_node(
        &styled_root,
        0.0,
        0.0,
        Some(viewport_w),
        Some(viewport_h),
        None,
        None,
        true,
        viewport_w,
        viewport_h,
        &mut ctx,
    )
}

/// Computes uncached full-tree layout for apples-to-apples pre-cache baseline benchmarks.
pub fn compute_layout_uncached_for_bench(
    root: &RenderNode,
    viewport_w: f32,
    viewport_h: f32,
) -> LayoutNode {
    clear_layout_caches();
    compute_layout(root, viewport_w, viewport_h)
}

/// Computes layout incrementally using a cross-frame `LayoutFrameCache` for unchanged subtrees.
pub fn compute_layout_incremental(
    root: &RenderNode,
    viewport_w: f32,
    viewport_h: f32,
    cache: &mut LayoutFrameCache,
) -> LayoutNode {
    METRIC_LAYOUT_PASSES.fetch_add(1, Ordering::Relaxed);
    let styled_root = resolve_inherited_styles(root, None, viewport_w);
    let mut sigs = HashMap::with_capacity(64);
    let _ = compute_node_signature(&styled_root, Some(&mut sigs));
    let next_map;
    let root_layout = {
        let mut ctx = LayoutPassCtx {
            sigs,
            intrinsic_memo: HashMap::with_capacity(64),
            prev_subtrees: Some(&cache.subtrees),
            next_subtrees: HashMap::with_capacity(
                cache.subtrees.len().clamp(64, SUBTREE_CACHE_CAP),
            ),
        };
        let layout = layout_node(
            &styled_root,
            0.0,
            0.0,
            Some(viewport_w),
            Some(viewport_h),
            None,
            None,
            true,
            viewport_w,
            viewport_h,
            &mut ctx,
        );
        next_map = ctx.next_subtrees;
        layout
    };
    cache.subtrees = next_map;
    root_layout
}

fn resolve_inherited_styles(
    node: &RenderNode,
    parent: Option<&Style>,
    viewport_w: f32,
) -> RenderNode {
    let resolved = node.style.resolve_for_viewport(viewport_w);
    let style = match parent {
        Some(p) => resolved.inherit_from(p),
        None => resolved,
    };
    let children = node
        .children
        .iter()
        .map(|c| resolve_inherited_styles(c, Some(&style), viewport_w))
        .collect();
    RenderNode {
        id: node.id,
        dom_id: node.dom_id.clone(),
        key: node.key.clone(),
        tag: node.tag.clone(),
        style,
        text: node.text.clone(),
        image_src: node.image_src.clone(),
        svg_markup: node.svg_markup.clone(),
        on_click: node.on_click,
        on_click_nav: node.on_click_nav.clone(),
        input_slot: node.input_slot,
        on_change: node.on_change,
        on_submit: node.on_submit,
        is_password: node.is_password,
        placeholder: node.placeholder.clone(),
        system_bar: node.system_bar.clone(),
        portal: node.portal.clone(),
        virtual_spec: node.virtual_spec.clone(),
        vnode_listeners: node.vnode_listeners.clone(),
        children,
    }
}

fn resolve_dim(dim: Dimension, parent: Option<f32>) -> Option<f32> {
    match dim {
        Dimension::Auto => None,
        Dimension::Px(px) => Some(px),
        Dimension::Percent(pct) => parent.map(|p| p * (pct / 100.0)),
    }
}

fn eff_gap_x(style: &Style) -> f32 {
    if style.gap_x > 0.0 {
        style.gap_x
    } else {
        style.gap
    }
}

fn eff_gap_y(style: &Style) -> f32 {
    if style.gap_y > 0.0 {
        style.gap_y
    } else {
        style.gap
    }
}

fn resolve_constrained_width(node: &RenderNode, avail_w: Option<f32>) -> Option<f32> {
    let mut w = resolve_dim(node.style.width, avail_w)?;
    if let Some(min_w) = resolve_dim(node.style.min_width, avail_w) {
        w = w.max(min_w);
    }
    if let Some(mw) = node.style.max_width {
        w = w.min(mw);
    }
    if !node.style.position_fixed && !node.style.position_absolute && node.portal.is_none() {
        if let Some(aw) = avail_w {
            w = w.min(aw);
        }
    }
    Some(w)
}

fn apply_height_constraints(style: &Style, h: f32, width: f32, avail_h: Option<f32>) -> f32 {
    let mut out = h;
    if matches!(style.height, Dimension::Auto) {
        if let Some(ratio) = style.aspect_ratio {
            if ratio > 0.0 && width > 0.0 {
                out = out.max(width / ratio);
            }
        }
    }
    if let Some(min_h) = resolve_dim(style.min_height, avail_h) {
        out = out.max(min_h);
    }
    if let Some(max_h) = style.max_height {
        out = out.min(max_h);
    }
    out
}

fn is_flow_child(c: &RenderNode) -> bool {
    !c.style.display_none
        && !c.style.position_fixed
        && !c.style.position_absolute
        && c.portal.is_none()
}

#[allow(clippy::too_many_arguments)]
fn append_non_flow_child(
    child: &RenderNode,
    parent_x: f32,
    parent_y: f32,
    parent_w: f32,
    parent_h: f32,
    viewport_w: f32,
    viewport_h: f32,
    ctx: &mut LayoutPassCtx<'_>,
    out: &mut Vec<LayoutNode>,
) {
    if child.style.display_none {
        return;
    }
    if child.portal.is_some() || child.style.position_fixed {
        out.push(layout_positioned_node(
            child, 0.0, 0.0, viewport_w, viewport_h, viewport_w, viewport_h, ctx,
        ));
    } else if child.style.position_absolute {
        out.push(layout_positioned_node(
            child, parent_x, parent_y, parent_w, parent_h, viewport_w, viewport_h, ctx,
        ));
    }
}

fn measure_intrinsic(
    node: &RenderNode,
    avail_w: Option<f32>,
    avail_h: Option<f32>,
    ctx: &mut LayoutPassCtx<'_>,
) -> (f32, f32) {
    if node.style.display_none {
        return (0.0, 0.0);
    }

    let sig = ctx.sig_for(node);
    let memo_key = (
        sig,
        avail_w.map(quantize_tenths),
        avail_h.map(quantize_tenths),
    );
    if sig != 0 {
        if let Some(&cached) = ctx.intrinsic_memo.get(&memo_key) {
            METRIC_INTRINSIC_HITS.fetch_add(1, Ordering::Relaxed);
            return cached;
        }
    }
    METRIC_INTRINSIC_MISSES.fetch_add(1, Ordering::Relaxed);
    let computed = measure_intrinsic_uncached(node, avail_w, avail_h, ctx);
    if sig != 0 {
        ctx.intrinsic_memo.insert(memo_key, computed);
    }
    computed
}

fn measure_intrinsic_uncached(
    node: &RenderNode,
    avail_w: Option<f32>,
    avail_h: Option<f32>,
    ctx: &mut LayoutPassCtx<'_>,
) -> (f32, f32) {
    let pad_w = node.style.padding.horizontal();
    let pad_h = node.style.padding.vertical();

    let explicit_w = resolve_constrained_width(node, avail_w);
    let explicit_h = resolve_dim(node.style.height, avail_h);

    let max_outer_w = explicit_w.or_else(|| {
        avail_w.map(|aw| match node.style.max_width {
            Some(mw) => aw.min(mw),
            None => aw,
        })
    });
    let max_inner_w = max_outer_w.map(|w| (w - pad_w).max(0.0));

    let font_fam = node.style.font_family.as_draw_family();
    let ff = font_fam.as_deref();
    let (text_w, text_h) = node
        .text
        .as_deref()
        .map(|raw| {
            let transformed = node.style.text_transform.apply(raw);
            let line_h = effective_line_height(&node.style);
            if node.style.whitespace_nowrap || node.style.truncate {
                let (w, _) = estimate_text_size_for_font(
                    &transformed,
                    node.style.font_size,
                    node.style.font_bold,
                    ff,
                );
                let clamped_w = match max_inner_w {
                    Some(mw) if node.style.truncate => w.min(mw),
                    _ => w,
                };
                (clamped_w, line_h)
            } else if let Some(mw) = max_inner_w {
                let mut lines = wrap_text_for_font(
                    &transformed,
                    mw,
                    node.style.font_size,
                    node.style.font_bold,
                    ff,
                );
                if let Some(clamp) = node.style.line_clamp {
                    lines.truncate(clamp as usize);
                }
                let max_lw = lines
                    .iter()
                    .map(|l| {
                        estimate_text_size_for_font(
                            l,
                            node.style.font_size,
                            node.style.font_bold,
                            ff,
                        )
                        .0
                    })
                    .fold(0.0, f32::max);
                (max_lw, line_h * lines.len().max(1) as f32)
            } else {
                let (w, _) = estimate_text_size_for_font(
                    &transformed,
                    node.style.font_size,
                    node.style.font_bold,
                    ff,
                );
                (w, line_h)
            }
        })
        .unwrap_or_else(|| {
            if node.tag == "input" {
                (160.0, effective_line_height(&node.style))
            } else if node.image_src.is_some() {
                (48.0, 48.0)
            } else if node.svg_markup.is_some() {
                (24.0, 24.0)
            } else {
                (0.0, 0.0)
            }
        });

    let flow_children: Vec<&RenderNode> = if node.children.is_empty() {
        Vec::new()
    } else {
        node.children.iter().filter(|c| is_flow_child(c)).collect()
    };
    if flow_children.is_empty() {
        let mut w = explicit_w.unwrap_or_else(|| {
            let nat = text_w + pad_w;
            match max_outer_w {
                Some(mw) if !node.style.position_fixed && !node.style.position_absolute => {
                    nat.min(mw)
                }
                _ => nat,
            }
        });
        if let Some(min_w) = resolve_dim(node.style.min_width, avail_w) {
            w = w.max(min_w);
        }
        let h = apply_height_constraints(
            &node.style,
            explicit_h.unwrap_or(text_h + pad_h),
            w,
            avail_h,
        );
        return (w, h);
    }

    if node.style.display_grid {
        let cols = node.style.grid_cols.max(1) as usize;
        let gx = eff_gap_x(&node.style);
        let gy = eff_gap_y(&node.style);
        let grid_w = max_inner_w.unwrap_or(400.0);
        let col_w = ((grid_w - gx * (cols.saturating_sub(1) as f32)) / cols as f32).max(0.0);

        let mut col_idx = 0usize;
        let mut cur_row_h = 0.0f32;
        let mut total_h = 0.0f32;
        let mut row_count = 0usize;
        for c in &flow_children {
            let span = (c.style.col_span.max(1) as usize).min(cols);
            if col_idx > 0 && col_idx + span > cols {
                if row_count > 0 {
                    total_h += gy;
                }
                total_h += cur_row_h;
                row_count += 1;
                col_idx = 0;
                cur_row_h = 0.0;
            }
            let span_w = col_w * span as f32 + gx * (span.saturating_sub(1) as f32);
            let (_, ch) = measure_intrinsic(
                c,
                Some((span_w - c.style.margin.horizontal()).max(0.0)),
                avail_h,
                ctx,
            );
            cur_row_h = cur_row_h.max(ch + c.style.margin.vertical());
            col_idx += span;
            if col_idx >= cols {
                if row_count > 0 {
                    total_h += gy;
                }
                total_h += cur_row_h;
                row_count += 1;
                col_idx = 0;
                cur_row_h = 0.0;
            }
        }
        if col_idx > 0 {
            if row_count > 0 {
                total_h += gy;
            }
            total_h += cur_row_h;
        }
        let mut w = explicit_w.or(max_outer_w).unwrap_or(grid_w + pad_w);
        if let Some(min_w) = resolve_dim(node.style.min_width, avail_w) {
            w = w.max(min_w);
        }
        let h = apply_height_constraints(
            &node.style,
            explicit_h.unwrap_or(total_h + pad_h),
            w,
            avail_h,
        );
        return (w, h);
    }

    let child_sizes: Vec<(f32, f32)> = flow_children
        .iter()
        .map(|c| {
            let child_aw = max_inner_w.map(|iw| (iw - c.style.margin.horizontal()).max(0.0));
            let (cw, ch) = measure_intrinsic(c, child_aw, avail_h, ctx);
            (
                cw + c.style.margin.horizontal(),
                ch + c.style.margin.vertical(),
            )
        })
        .collect();

    let gx = eff_gap_x(&node.style);
    let gy = eff_gap_y(&node.style);

    let (content_w, content_h) = match node.style.flex_direction {
        FlexDirection::Row if node.style.flex_wrap => {
            if let Some(row_limit) = max_inner_w {
                let mut total_h = 0.0f32;
                let mut max_row_w = 0.0f32;
                let mut cur_w = 0.0f32;
                let mut cur_h = 0.0f32;
                for (i, (cw, ch)) in child_sizes.iter().enumerate() {
                    let needed = if i == 0 || cur_w == 0.0 {
                        *cw
                    } else {
                        cur_w + gx + *cw
                    };
                    if cur_w > 0.0 && needed > row_limit {
                        max_row_w = max_row_w.max(cur_w);
                        if total_h > 0.0 {
                            total_h += gy;
                        }
                        total_h += cur_h;
                        cur_w = *cw;
                        cur_h = *ch;
                    } else {
                        cur_w = needed;
                        cur_h = cur_h.max(*ch);
                    }
                }
                if cur_w > 0.0 {
                    max_row_w = max_row_w.max(cur_w);
                    if total_h > 0.0 {
                        total_h += gy;
                    }
                    total_h += cur_h;
                }
                (max_row_w, total_h)
            } else {
                let gaps = if flow_children.len() > 1 {
                    gx * (flow_children.len() as f32 - 1.0)
                } else {
                    0.0
                };
                let sum_w: f32 = child_sizes.iter().map(|(w, _)| *w).sum();
                let max_h: f32 = child_sizes.iter().map(|(_, h)| *h).fold(0.0, f32::max);
                (sum_w + gaps, max_h)
            }
        }
        FlexDirection::Row => {
            let gaps = if flow_children.len() > 1 {
                gx * (flow_children.len() as f32 - 1.0)
            } else {
                0.0
            };
            let sum_w: f32 = child_sizes.iter().map(|(w, _)| *w).sum();
            let max_h: f32 = child_sizes.iter().map(|(_, h)| *h).fold(0.0, f32::max);
            (sum_w + gaps, max_h)
        }
        FlexDirection::Column => {
            let gaps = if flow_children.len() > 1 {
                gy * (flow_children.len() as f32 - 1.0)
            } else {
                0.0
            };
            let max_w: f32 = child_sizes.iter().map(|(w, _)| *w).fold(0.0, f32::max);
            let sum_h: f32 = child_sizes.iter().map(|(_, h)| *h).sum();
            (max_w, sum_h + gaps)
        }
    };

    let mut w = explicit_w.unwrap_or_else(|| {
        let nat = content_w.max(text_w) + pad_w;
        match max_outer_w {
            Some(mw) if !node.style.position_fixed && !node.style.position_absolute => nat.min(mw),
            _ => nat,
        }
    });
    if let Some(min_w) = resolve_dim(node.style.min_width, avail_w) {
        w = w.max(min_w);
    }
    let h = apply_height_constraints(
        &node.style,
        explicit_h.unwrap_or(content_h.max(text_h) + pad_h),
        w,
        avail_h,
    );
    (w, h)
}

#[allow(clippy::too_many_arguments)]
fn layout_node(
    node: &RenderNode,
    origin_x: f32,
    origin_y: f32,
    avail_w: Option<f32>,
    avail_h: Option<f32>,
    forced_w: Option<f32>,
    forced_h: Option<f32>,
    is_root: bool,
    viewport_w: f32,
    viewport_h: f32,
    ctx: &mut LayoutPassCtx<'_>,
) -> LayoutNode {
    if node.style.display_none {
        return LayoutNode {
            id: node.id,
            dom_id: node.dom_id.clone(),
            tag: node.tag.clone(),
            rect: LayoutRect::default(),
            style: node.style.clone(),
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
            portal: None,
            virtual_scroll_id: None,
            a11y_role: None,
            a11y_set_size: None,
            a11y_pos_in_set: None,
            children: Vec::new(),
        };
    }

    let x = origin_x + node.style.margin.left;
    let y = origin_y + node.style.margin.top;

    let sig = ctx.sig_for(node);
    let subtree_key = SubtreeLayoutKey {
        sig,
        avail_w: avail_w.map(quantize_tenths),
        avail_h: avail_h.map(quantize_tenths),
        forced_w: forced_w.map(quantize_tenths),
        forced_h: forced_h.map(quantize_tenths),
        is_root,
        viewport_w: quantize_tenths(viewport_w),
        viewport_h: quantize_tenths(viewport_h),
    };

    if sig != 0 {
        if let Some(prev_map) = ctx.prev_subtrees {
            if let Some(cached) = prev_map.get(&subtree_key) {
                METRIC_SUBTREE_HITS.fetch_add(1, Ordering::Relaxed);
                let mut reused = cached.clone();
                let dx = x - reused.rect.x;
                let dy = y - reused.rect.y;
                if dx.abs() > 0.01 || dy.abs() > 0.01 {
                    shift_layout_node(&mut reused, dx, dy);
                }
                if ctx.next_subtrees.len() < SUBTREE_CACHE_CAP {
                    ctx.next_subtrees.insert(subtree_key, reused.clone());
                }
                return reused;
            }
        }
    }
    METRIC_SUBTREE_MISSES.fetch_add(1, Ordering::Relaxed);

    let (intrinsic_w, intrinsic_h) = measure_intrinsic(node, avail_w, avail_h, ctx);
    let mut width = if is_root {
        avail_w.unwrap_or(intrinsic_w)
    } else {
        forced_w
            .or_else(|| resolve_constrained_width(node, avail_w))
            .unwrap_or_else(|| match avail_w {
                Some(aw) if !node.style.position_fixed && !node.style.position_absolute => {
                    intrinsic_w.min(aw)
                }
                _ => intrinsic_w,
            })
    };
    if let Some(min_w) = resolve_dim(node.style.min_width, avail_w) {
        width = width.max(min_w);
    }

    let raw_height = forced_h
        .or_else(|| resolve_dim(node.style.height, avail_h))
        .unwrap_or(intrinsic_h);
    let mut height = apply_height_constraints(&node.style, raw_height, width, avail_h);
    if is_root {
        if let Some(vh) = avail_h {
            height = height.max(vh);
        }
    }

    let inner_x = x + node.style.padding.left;
    let inner_y = y + node.style.padding.top;
    let inner_w = (width - node.style.padding.horizontal()).max(0.0);
    let inner_h = (height - node.style.padding.vertical()).max(0.0);

    let mut children = layout_children(
        node, x, y, width, height, inner_x, inner_y, inner_w, inner_h, viewport_w, viewport_h, ctx,
    );

    let (virtual_scroll_id, a11y_role, a11y_set_size) = if let Some(v) = &node.virtual_spec {
        let role = match v.kind {
            pingnative_runtime::VirtualKind::List => "list",
            pingnative_runtime::VirtualKind::Grid => "grid",
            pingnative_runtime::VirtualKind::SectionList => "list",
        };
        if let Some(win) = children.first_mut() {
            let mut item_pos = 1usize;
            for ch in &mut win.children {
                if ch.tag == "__section_header" {
                    ch.a11y_role = Some("heading".into());
                } else {
                    if ch.a11y_role.is_none() {
                        ch.a11y_role = Some("listitem".into());
                    }
                    ch.a11y_set_size = Some(v.total_count);
                    ch.a11y_pos_in_set = Some(item_pos);
                    item_pos += 1;
                }
            }
        }
        (
            Some(v.scroll_id),
            Some(role.to_string()),
            Some(v.total_count),
        )
    } else if let Some(p) = &node.portal {
        let role = match p.kind.as_str() {
            "tooltip" => "tooltip",
            "dropdown" | "popover" | "contextmenu" | "menu" => "menu",
            _ => "dialog",
        };
        (None, Some(role.to_string()), None)
    } else if node.tag == "__section_header" {
        (None, Some("sectionheader".to_string()), None)
    } else {
        (None, None, None)
    };

    let result = LayoutNode {
        id: node.id,
        dom_id: node.dom_id.clone(),
        tag: node.tag.clone(),
        rect: LayoutRect {
            x,
            y,
            width,
            height,
        },
        style: node.style.clone(),
        text: node.text.clone(),
        image_src: node.image_src.clone(),
        svg_markup: node.svg_markup.clone(),
        on_click: node.on_click,
        on_click_nav: node.on_click_nav.clone(),
        input_slot: node.input_slot,
        on_change: node.on_change,
        on_submit: node.on_submit,
        is_password: node.is_password,
        placeholder: node.placeholder.clone(),
        portal: node.portal.clone(),
        virtual_scroll_id,
        a11y_role,
        a11y_set_size,
        a11y_pos_in_set: None,
        children,
    };
    if sig != 0 && ctx.prev_subtrees.is_some() && ctx.next_subtrees.len() < SUBTREE_CACHE_CAP {
        ctx.next_subtrees.insert(subtree_key, result.clone());
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn layout_positioned_node(
    child: &RenderNode,
    box_x: f32,
    box_y: f32,
    box_w: f32,
    box_h: f32,
    viewport_w: f32,
    viewport_h: f32,
    ctx: &mut LayoutPassCtx<'_>,
) -> LayoutNode {
    let left_px = child.style.left.and_then(|d| resolve_dim(d, Some(box_w)));
    let right_px = child.style.right.and_then(|d| resolve_dim(d, Some(box_w)));
    let top_px = child.style.top.and_then(|d| resolve_dim(d, Some(box_h)));
    let bottom_px = child.style.bottom.and_then(|d| resolve_dim(d, Some(box_h)));

    let forced_w = if matches!(child.style.width, Dimension::Auto) {
        match (left_px, right_px) {
            (Some(l), Some(r)) => Some((box_w - l - r).max(0.0)),
            _ => None,
        }
    } else {
        None
    };

    let forced_h = if matches!(child.style.height, Dimension::Auto) {
        match (top_px, bottom_px) {
            (Some(t), Some(b)) => Some((box_h - t - b).max(0.0)),
            _ => None,
        }
    } else {
        None
    };

    let mut laid_out = layout_node(
        child,
        box_x,
        box_y,
        Some(box_w),
        Some(box_h),
        forced_w,
        forced_h,
        false,
        viewport_w,
        viewport_h,
        ctx,
    );

    let final_x = match (left_px, right_px) {
        (Some(l), _) => box_x + l + child.style.margin.left,
        (None, Some(r)) => box_x + box_w - r - laid_out.rect.width - child.style.margin.right,
        (None, None) => laid_out.rect.x,
    };
    let final_y = match (top_px, bottom_px) {
        (Some(t), _) => box_y + t + child.style.margin.top,
        (None, Some(b)) => box_y + box_h - b - laid_out.rect.height - child.style.margin.bottom,
        (None, None) => laid_out.rect.y,
    };

    let dx = final_x - laid_out.rect.x;
    let dy = final_y - laid_out.rect.y;
    if dx.abs() > 0.01 || dy.abs() > 0.01 {
        shift_layout_node(&mut laid_out, dx, dy);
    }
    laid_out
}

fn shift_layout_node(node: &mut LayoutNode, dx: f32, dy: f32) {
    node.rect.x += dx;
    node.rect.y += dy;
    for c in &mut node.children {
        shift_layout_node(c, dx, dy);
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_children(
    parent: &RenderNode,
    parent_x: f32,
    parent_y: f32,
    parent_w: f32,
    parent_h: f32,
    inner_x: f32,
    inner_y: f32,
    inner_w: f32,
    inner_h: f32,
    viewport_w: f32,
    viewport_h: f32,
    ctx: &mut LayoutPassCtx<'_>,
) -> Vec<LayoutNode> {
    if parent.children.is_empty() {
        return Vec::new();
    }

    if parent.style.display_grid {
        return layout_grid_children(
            parent, parent_x, parent_y, parent_w, parent_h, inner_x, inner_y, inner_w, inner_h,
            viewport_w, viewport_h, ctx,
        );
    }

    if parent.style.flex_direction == FlexDirection::Row && parent.style.flex_wrap {
        return layout_wrapped_row_children(
            parent, parent_x, parent_y, parent_w, parent_h, inner_x, inner_y, inner_w, inner_h,
            viewport_w, viewport_h, ctx,
        );
    }

    let mut flow_indices: Vec<usize> = parent
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| is_flow_child(c))
        .map(|(idx, _)| idx)
        .collect();
    if parent.style.flex_reverse {
        flow_indices.reverse();
    }

    let is_row = parent.style.flex_direction == FlexDirection::Row;
    let main_gap = if is_row {
        eff_gap_x(&parent.style)
    } else {
        eff_gap_y(&parent.style)
    };
    let count = flow_indices.len();
    let total_gap = if count > 1 {
        main_gap * (count as f32 - 1.0)
    } else {
        0.0
    };

    let measured: Vec<(f32, f32)> = flow_indices
        .iter()
        .map(|&idx| measure_intrinsic(&parent.children[idx], Some(inner_w), Some(inner_h), ctx))
        .collect();

    let total_main: f32 = flow_indices
        .iter()
        .zip(measured.iter())
        .map(|(&idx, (cw, ch))| {
            let c = &parent.children[idx];
            if is_row {
                cw + c.style.margin.horizontal()
            } else {
                ch + c.style.margin.vertical()
            }
        })
        .sum::<f32>()
        + total_gap;

    let main_space = if is_row { inner_w } else { inner_h };
    let free_main = (main_space - total_main).max(0.0);
    let total_grow: f32 = flow_indices
        .iter()
        .map(|&idx| parent.children[idx].style.flex_grow)
        .sum();
    let max_row_cross = if is_row && parent.style.align_items == AlignItems::Stretch {
        measured.iter().map(|(_, ch)| *ch).fold(0.0, f32::max)
    } else {
        0.0
    };

    let (mut cursor_main, extra_between) = if total_grow > 0.0 {
        (0.0, 0.0)
    } else {
        match parent.style.justify_content {
            JustifyContent::FlexStart => (0.0, 0.0),
            JustifyContent::Center => (free_main / 2.0, 0.0),
            JustifyContent::FlexEnd => (free_main, 0.0),
            JustifyContent::SpaceBetween => {
                if count > 1 {
                    (0.0, free_main / (count as f32 - 1.0))
                } else {
                    (0.0, 0.0)
                }
            }
            JustifyContent::SpaceAround => {
                let step = free_main / count.max(1) as f32;
                (step / 2.0, step)
            }
            JustifyContent::SpaceEvenly => {
                let step = free_main / (count as f32 + 1.0);
                (step, step)
            }
        }
    };

    let mut out = Vec::with_capacity(parent.children.len());
    for (flow_pos, &idx) in flow_indices.iter().enumerate() {
        let child = &parent.children[idx];
        let (cw, ch) = measured[flow_pos];
        let grows = total_grow > 0.0 && child.style.flex_grow > 0.0;
        let grow_extra = if grows {
            free_main * (child.style.flex_grow / total_grow)
        } else {
            0.0
        };

        let child_main_size = if is_row { cw } else { ch } + grow_extra;
        let child_cross_size = if is_row { ch } else { cw };
        let cross_space = if is_row { inner_h } else { inner_w };
        let eff_align = child.style.align_self.unwrap_or(parent.style.align_items);

        let (mut cross_offset, resolved_cross, stretched_cross) = match eff_align {
            AlignItems::FlexStart => (0.0, child_cross_size, false),
            AlignItems::Center => (
                (cross_space - child_cross_size).max(0.0) / 2.0,
                child_cross_size,
                false,
            ),
            AlignItems::FlexEnd => (
                (cross_space - child_cross_size).max(0.0),
                child_cross_size,
                false,
            ),
            AlignItems::Stretch => {
                if is_row {
                    let target_h = resolve_dim(child.style.height, Some(inner_h))
                        .unwrap_or_else(|| max_row_cross.max(ch));
                    (0.0, target_h, true)
                } else {
                    let target_w =
                        resolve_constrained_width(child, Some(inner_w)).unwrap_or_else(|| {
                            if child.style.display_inline
                                || child.style.margin_auto[1]
                                || child.style.margin_auto[3]
                            {
                                cw.min(cross_space)
                            } else {
                                cross_space
                            }
                        });
                    (0.0, target_w, true)
                }
            }
        };

        if !is_row {
            match (child.style.margin_auto[3], child.style.margin_auto[1]) {
                (true, true) => {
                    cross_offset = (cross_space - resolved_cross).max(0.0) / 2.0;
                }
                (true, false) => {
                    cross_offset = (cross_space - resolved_cross).max(0.0);
                }
                (false, true) => {
                    cross_offset = 0.0;
                }
                (false, false) => {}
            }
        }

        if is_row && child.style.margin_auto[3] && total_grow == 0.0 {
            cursor_main += free_main;
        }

        let (cx, cy, c_avail_w, c_avail_h, forced_w, forced_h) = if is_row {
            (
                inner_x + cursor_main,
                inner_y + cross_offset,
                Some(child_main_size),
                Some(resolved_cross),
                if grows { Some(child_main_size) } else { None },
                if stretched_cross {
                    Some(resolved_cross)
                } else {
                    None
                },
            )
        } else {
            (
                inner_x + cross_offset,
                inner_y + cursor_main,
                Some(resolved_cross),
                Some(child_main_size),
                if stretched_cross {
                    Some(resolved_cross)
                } else {
                    None
                },
                if grows { Some(child_main_size) } else { None },
            )
        };

        let laid_out = layout_node(
            child, cx, cy, c_avail_w, c_avail_h, forced_w, forced_h, false, viewport_w, viewport_h,
            ctx,
        );
        let advance = if is_row {
            laid_out.rect.width + child.style.margin.horizontal()
        } else {
            laid_out.rect.height + child.style.margin.vertical()
        };
        out.push(laid_out);

        cursor_main += advance;
        if flow_pos + 1 < count {
            cursor_main += main_gap + extra_between;
        }
    }

    for child in &parent.children {
        append_non_flow_child(
            child, parent_x, parent_y, parent_w, parent_h, viewport_w, viewport_h, ctx, &mut out,
        );
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn layout_grid_children(
    parent: &RenderNode,
    parent_x: f32,
    parent_y: f32,
    parent_w: f32,
    parent_h: f32,
    inner_x: f32,
    inner_y: f32,
    inner_w: f32,
    inner_h: f32,
    viewport_w: f32,
    viewport_h: f32,
    ctx: &mut LayoutPassCtx<'_>,
) -> Vec<LayoutNode> {
    let cols = parent.style.grid_cols.max(1) as usize;
    let gx = eff_gap_x(&parent.style);
    let gy = eff_gap_y(&parent.style);
    let col_w = ((inner_w - gx * (cols.saturating_sub(1) as f32)) / cols as f32).max(0.0);

    let flow_indices: Vec<usize> = parent
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| is_flow_child(c))
        .map(|(idx, _)| idx)
        .collect();

    let mut rows: Vec<Vec<(usize, usize, usize, f32)>> = Vec::new();
    let mut cur_row: Vec<(usize, usize, usize, f32)> = Vec::new();
    let mut col_idx = 0usize;
    for &idx in &flow_indices {
        let child = &parent.children[idx];
        let span = (child.style.col_span.max(1) as usize).min(cols);
        if col_idx > 0 && col_idx + span > cols {
            rows.push(std::mem::take(&mut cur_row));
            col_idx = 0;
        }
        let span_w = col_w * span as f32 + gx * (span.saturating_sub(1) as f32);
        let (_, ch) = measure_intrinsic(
            child,
            Some((span_w - child.style.margin.horizontal()).max(0.0)),
            Some(inner_h),
            ctx,
        );
        cur_row.push((idx, col_idx, span, ch + child.style.margin.vertical()));
        col_idx += span;
        if col_idx >= cols {
            rows.push(std::mem::take(&mut cur_row));
            col_idx = 0;
        }
    }
    if !cur_row.is_empty() {
        rows.push(cur_row);
    }

    let mut out = Vec::with_capacity(parent.children.len());
    let mut cursor_y = inner_y;
    for row in rows {
        let row_h = row.iter().map(|(_, _, _, h)| *h).fold(0.0, f32::max);
        for (idx, start_col, span, _) in row {
            let child = &parent.children[idx];
            let span_w = col_w * span as f32 + gx * (span.saturating_sub(1) as f32);
            let cell_x = inner_x + start_col as f32 * (col_w + gx);
            let target_w = (span_w - child.style.margin.horizontal()).max(0.0);
            let target_h = resolve_dim(child.style.height, Some(row_h))
                .unwrap_or_else(|| (row_h - child.style.margin.vertical()).max(0.0));
            out.push(layout_node(
                child,
                cell_x,
                cursor_y,
                Some(target_w),
                Some(row_h),
                Some(target_w),
                Some(target_h),
                false,
                viewport_w,
                viewport_h,
                ctx,
            ));
        }
        cursor_y += row_h + gy;
    }

    for child in &parent.children {
        append_non_flow_child(
            child, parent_x, parent_y, parent_w, parent_h, viewport_w, viewport_h, ctx, &mut out,
        );
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn layout_wrapped_row_children(
    parent: &RenderNode,
    parent_x: f32,
    parent_y: f32,
    parent_w: f32,
    parent_h: f32,
    inner_x: f32,
    inner_y: f32,
    inner_w: f32,
    inner_h: f32,
    viewport_w: f32,
    viewport_h: f32,
    ctx: &mut LayoutPassCtx<'_>,
) -> Vec<LayoutNode> {
    let gx = eff_gap_x(&parent.style);
    let gy = eff_gap_y(&parent.style);
    let mut out = Vec::with_capacity(parent.children.len());
    let mut flow_indices: Vec<usize> = parent
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| is_flow_child(c))
        .map(|(idx, _)| idx)
        .collect();
    if parent.style.flex_reverse {
        flow_indices.reverse();
    }

    let measured: Vec<(f32, f32)> = flow_indices
        .iter()
        .map(|&idx| measure_intrinsic(&parent.children[idx], Some(inner_w), Some(inner_h), ctx))
        .collect();

    let mut rows: Vec<Vec<(usize, f32, f32)>> = Vec::new();
    let mut cur_row: Vec<(usize, f32, f32)> = Vec::new();
    let mut cur_w = 0.0f32;
    for (pos, &idx) in flow_indices.iter().enumerate() {
        let c = &parent.children[idx];
        let (cw, ch) = measured[pos];
        let full_w = cw + c.style.margin.horizontal();
        let full_h = ch + c.style.margin.vertical();
        let needed = if cur_row.is_empty() {
            full_w
        } else {
            cur_w + gx + full_w
        };
        if !cur_row.is_empty() && needed > inner_w {
            rows.push(std::mem::take(&mut cur_row));
            cur_w = full_w;
        } else {
            cur_w = needed;
        }
        cur_row.push((idx, cw.min(inner_w), full_h));
    }
    if !cur_row.is_empty() {
        rows.push(cur_row);
    }

    let mut cursor_y = inner_y;
    for row in rows {
        let row_count = row.len();
        let row_gap = if row_count > 1 {
            gx * (row_count as f32 - 1.0)
        } else {
            0.0
        };
        let row_sum_w: f32 = row
            .iter()
            .map(|(idx, cw, _)| *cw + parent.children[*idx].style.margin.horizontal())
            .sum::<f32>()
            + row_gap;
        let row_h: f32 = row.iter().map(|(_, _, h)| *h).fold(0.0, f32::max);
        let free_w = (inner_w - row_sum_w).max(0.0);
        let (mut cursor_x, extra_between) = match parent.style.justify_content {
            JustifyContent::FlexStart => (0.0, 0.0),
            JustifyContent::Center => (free_w / 2.0, 0.0),
            JustifyContent::FlexEnd => (free_w, 0.0),
            JustifyContent::SpaceBetween => {
                if row_count > 1 {
                    (0.0, free_w / (row_count as f32 - 1.0))
                } else {
                    (0.0, 0.0)
                }
            }
            JustifyContent::SpaceAround => {
                let step = free_w / row_count.max(1) as f32;
                (step / 2.0, step)
            }
            JustifyContent::SpaceEvenly => {
                let step = free_w / (row_count as f32 + 1.0);
                (step, step)
            }
        };

        for (pos, (idx, cw, ch)) in row.into_iter().enumerate() {
            let child = &parent.children[idx];
            let eff_align = child.style.align_self.unwrap_or(parent.style.align_items);
            let cross_off = match eff_align {
                AlignItems::Center => (row_h - ch).max(0.0) / 2.0,
                AlignItems::FlexEnd => (row_h - ch).max(0.0),
                _ => 0.0,
            };
            let laid_out = layout_node(
                child,
                inner_x + cursor_x,
                cursor_y + cross_off,
                Some(cw),
                Some(row_h),
                None,
                None,
                false,
                viewport_w,
                viewport_h,
                ctx,
            );
            cursor_x += laid_out.rect.width + child.style.margin.horizontal();
            if pos + 1 < row_count {
                cursor_x += gx + extra_between;
            }
            out.push(laid_out);
        }
        cursor_y += row_h + gy;
    }

    for child in &parent.children {
        append_non_flow_child(
            child, parent_x, parent_y, parent_w, parent_h, viewport_w, viewport_h, ctx, &mut out,
        );
    }
    out
}
