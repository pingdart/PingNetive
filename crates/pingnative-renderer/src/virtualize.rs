//! Viewport virtualization engine for `VirtualList`, `VirtualGrid`, and `SectionList`.
//!
//! Materializes only the visible viewport slice (+ configurable `overscan`) lazily on demand
//! so trees with 500 to 100,000+ items never construct or lay out offscreen `RenderNode` items.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::{Hash, Hasher};

use pingnative_css::{Dimension, FlexDirection, Style};
use pingnative_runtime::{EventId, RenderNode, VirtualKind, VirtualSpec};

use crate::layout::{LayoutNode, LayoutRect};

const KEY_SIZE_CAP: usize = 512;
const DELTA_ROW_CAP: usize = 256;

#[derive(Debug, Clone)]
pub struct VirtualScrollState {
    pub scroll_offset: f32,
    pub focused_index: Option<usize>,
    pub key_sizes: HashMap<String, f32>,
    pub key_order: VecDeque<String>,
    pub delta_by_row: BTreeMap<usize, f32>,
    pub total_content_extent: f32,
    pub viewport_extent: f32,
    pub last_end_reached_count: Option<usize>,
    pub last_visible_item_range: (usize, usize),
    pub last_rect: LayoutRect,
    pub horizontal: bool,
    pub estimated_item_size: f32,
    pub columns: usize,
    pub gap: f32,
    pub total_count: usize,
    pub kind: VirtualKind,
    pub row_keys: Vec<(usize, String)>,
    pub last_builder_sig: u64,
    pub focused_item_key: Option<String>,
}

impl Default for VirtualScrollState {
    fn default() -> Self {
        Self {
            scroll_offset: 0.0,
            focused_index: None,
            key_sizes: HashMap::with_capacity(64),
            key_order: VecDeque::with_capacity(64),
            delta_by_row: BTreeMap::new(),
            total_content_extent: 0.0,
            viewport_extent: 0.0,
            last_end_reached_count: None,
            last_visible_item_range: (0, 0),
            last_rect: LayoutRect::default(),
            horizontal: false,
            estimated_item_size: 64.0,
            columns: 1,
            gap: 0.0,
            total_count: 0,
            kind: VirtualKind::List,
            row_keys: Vec::new(),
            last_builder_sig: 0,
            focused_item_key: None,
        }
    }
}

impl VirtualScrollState {
    pub fn record_key_size(&mut self, row_idx: usize, key: &str, measured: f32, estimated: f32) {
        if !measured.is_finite() || measured <= 1.0 {
            return;
        }
        if !self.key_sizes.contains_key(key) {
            if self.key_sizes.len() >= KEY_SIZE_CAP {
                if let Some(old) = self.key_order.pop_front() {
                    self.key_sizes.remove(&old);
                }
            }
            self.key_order.push_back(key.to_string());
        }
        self.key_sizes.insert(key.to_string(), measured);

        let delta = measured - estimated;
        if delta.abs() > 0.5 {
            if self.delta_by_row.len() >= DELTA_ROW_CAP && !self.delta_by_row.contains_key(&row_idx)
            {
                if let Some(&first_k) = self.delta_by_row.keys().next() {
                    self.delta_by_row.remove(&first_k);
                }
            }
            self.delta_by_row.insert(row_idx, delta);
        } else {
            self.delta_by_row.remove(&row_idx);
        }
    }
}

pub fn virtual_row_count(spec: &VirtualSpec) -> usize {
    let cols = if spec.kind == VirtualKind::Grid && !spec.horizontal {
        spec.columns.max(1)
    } else {
        1
    };
    if spec.total_count == 0 {
        0
    } else {
        spec.total_count.div_ceil(cols)
    }
}

pub fn row_offset(row_idx: usize, spec: &VirtualSpec, vstate: &VirtualScrollState) -> f32 {
    if row_idx == 0 {
        return 0.0;
    }
    let est = spec.estimated_item_size.max(8.0);
    let base = (row_idx as f32) * (est + spec.gap.max(0.0));
    if vstate.delta_by_row.is_empty() {
        return base;
    }
    let delta_sum: f32 = vstate.delta_by_row.range(..row_idx).map(|(_, d)| *d).sum();
    (base + delta_sum).max(0.0)
}

pub fn row_extent(row_idx: usize, spec: &VirtualSpec, vstate: &VirtualScrollState) -> f32 {
    let est = spec.estimated_item_size.max(8.0);
    let override_est = if spec.kind == VirtualKind::Grid {
        None
    } else {
        spec.builder.item_estimated_size(row_idx)
    };
    let delta = vstate.delta_by_row.get(&row_idx).copied().unwrap_or(0.0);
    (override_est.unwrap_or(est) + delta).max(8.0)
}

pub fn total_virtual_extent(spec: &VirtualSpec, vstate: &VirtualScrollState) -> f32 {
    let rows = virtual_row_count(spec);
    if rows == 0 {
        return 0.0;
    }
    let est = spec.estimated_item_size.max(8.0);
    let gap = spec.gap.max(0.0);
    let section_headers = if spec.kind == VirtualKind::SectionList {
        (spec.sections.len() as f32) * 32.0
    } else {
        0.0
    };
    let deltas: f32 = vstate.delta_by_row.values().sum();
    ((rows as f32) * est + ((rows.saturating_sub(1)) as f32) * gap + section_headers + deltas)
        .max(0.0)
}

/// Computes `(start_row, end_row_exclusive)` covering `[scroll_offset, scroll_offset + viewport_extent]` + `overscan`.
pub fn visible_row_range(
    scroll_offset: f32,
    viewport_extent: f32,
    spec: &VirtualSpec,
    vstate: &VirtualScrollState,
) -> (usize, usize) {
    let total_rows = virtual_row_count(spec);
    if total_rows == 0 {
        return (0, 0);
    }
    let est = spec.estimated_item_size.max(8.0);
    let gap = spec.gap.max(0.0);
    let stride = (est + gap).max(8.0);
    let vp = viewport_extent.max(est);

    let first_visible = if vstate.delta_by_row.is_empty() {
        (scroll_offset.max(0.0) / stride).floor() as usize
    } else {
        let mut lo = 0usize;
        let mut hi = total_rows.saturating_sub(1);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let mid_end = row_offset(mid, spec, vstate) + row_extent(mid, spec, vstate);
            if mid_end <= scroll_offset {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    };

    let mut cur = first_visible.min(total_rows.saturating_sub(1));
    let target_end = scroll_offset.max(0.0) + vp;
    if vstate.delta_by_row.is_empty() {
        let count_vis = ((vp / stride).ceil() as usize).max(1) + 1;
        cur = (first_visible + count_vis).min(total_rows);
    } else {
        while cur < total_rows && row_offset(cur, spec, vstate) < target_end {
            cur += 1;
        }
    }

    let start = first_visible.saturating_sub(spec.overscan);
    let end = (cur + spec.overscan).min(total_rows);
    (start, end.max(start))
}

pub fn has_virtual_nodes(node: &RenderNode) -> bool {
    if node.virtual_spec.is_some() {
        return true;
    }
    node.children.iter().any(has_virtual_nodes)
}

pub fn hash_virtual_states(
    states: &HashMap<u32, VirtualScrollState>,
    focused_vid: Option<u32>,
) -> u64 {
    let mut h = DefaultHasher::new();
    focused_vid.hash(&mut h);
    let mut keys: Vec<u32> = states.keys().copied().collect();
    keys.sort_unstable();
    for k in keys {
        if let Some(st) = states.get(&k) {
            k.hash(&mut h);
            ((st.scroll_offset * 10.0).round() as i64).hash(&mut h);
            st.focused_index.hash(&mut h);
            st.delta_by_row.len().hash(&mut h);
        }
    }
    h.finish()
}

pub fn resolve_virtual_viewport_extent(
    style: &Style,
    horizontal: bool,
    fallback_w: f32,
    fallback_h: f32,
) -> (f32, f32) {
    let w = match style.width {
        Dimension::Px(px) if px > 1.0 => px,
        Dimension::Percent(pct) => (fallback_w * pct / 100.0).max(40.0),
        _ => fallback_w,
    };
    let h = match style.height {
        Dimension::Px(px) if px > 1.0 => px,
        Dimension::Percent(pct) => (fallback_h * pct / 100.0).max(40.0),
        _ => {
            if let Some(mh) = style.max_height {
                mh.min(fallback_h).max(48.0)
            } else if horizontal {
                120.0f32.min(fallback_h)
            } else {
                (fallback_h - 60.0).max(160.0)
            }
        }
    };
    (w, h)
}

pub struct MaterializeOutcome {
    pub tree: RenderNode,
    pub end_reached_events: Vec<(u32, usize, EventId)>,
}

pub fn materialize_virtual_tree(
    root: &RenderNode,
    viewport_w: f32,
    viewport_h: f32,
    states: &mut HashMap<u32, VirtualScrollState>,
    focused_virtual: Option<(u32, usize)>,
) -> MaterializeOutcome {
    let mut events = Vec::new();
    let tree = materialize_rec(
        root,
        viewport_w,
        viewport_h,
        states,
        focused_virtual,
        &mut events,
    );
    MaterializeOutcome {
        tree,
        end_reached_events: events,
    }
}

fn materialize_rec(
    node: &RenderNode,
    avail_w: f32,
    avail_h: f32,
    states: &mut HashMap<u32, VirtualScrollState>,
    focused_virtual: Option<(u32, usize)>,
    end_events: &mut Vec<(u32, usize, EventId)>,
) -> RenderNode {
    if let Some(spec) = &node.virtual_spec {
        let mut out = node.clone();
        out.virtual_spec = Some(spec.clone());
        out.style.overflow_hidden = true;

        let (vp_w, vp_h) =
            resolve_virtual_viewport_extent(&out.style, spec.horizontal, avail_w, avail_h);
        if matches!(out.style.height, Dimension::Auto) && !spec.horizontal {
            out.style.height = Dimension::Px(vp_h);
        }
        let inner_w = (vp_w - out.style.padding.horizontal()).max(40.0);
        let inner_h = (vp_h - out.style.padding.vertical()).max(40.0);
        let vp_ext = if spec.horizontal { inner_w } else { inner_h };

        let vstate = states.entry(spec.scroll_id).or_default();
        if spec.builder_sig != vstate.last_builder_sig {
            vstate.delta_by_row.clear();
            vstate.last_builder_sig = spec.builder_sig;
        }
        let total_rows = virtual_row_count(spec);
        vstate.delta_by_row.retain(|&idx, _| idx < total_rows);
        vstate.horizontal = spec.horizontal;
        vstate.estimated_item_size = spec.estimated_item_size.max(8.0);
        vstate.columns = if spec.kind == VirtualKind::Grid {
            spec.columns.max(1)
        } else {
            1
        };
        vstate.gap = spec.gap.max(0.0);
        vstate.total_count = spec.total_count;
        vstate.kind = spec.kind;
        vstate.viewport_extent = vp_ext;
        if let Some(fi) = vstate.focused_index {
            if spec.total_count == 0 {
                vstate.focused_index = None;
                vstate.focused_item_key = None;
            } else if let Some(prev_key) = vstate.focused_item_key.as_deref() {
                if fi >= spec.total_count || spec.builder.item_key(fi) != prev_key {
                    let clamped_end = spec.total_count.min(200);
                    if let Some(new_idx) =
                        (0..clamped_end).find(|&i| spec.builder.item_key(i) == prev_key)
                    {
                        vstate.focused_index = Some(new_idx);
                    } else {
                        vstate.focused_index = Some(fi.min(spec.total_count - 1));
                    }
                }
            } else if fi >= spec.total_count {
                vstate.focused_index = Some(spec.total_count - 1);
            }
        }

        let total_ext = total_virtual_extent(spec, vstate);
        vstate.total_content_extent = total_ext;
        let max_scroll = (total_ext - vp_ext).max(0.0);
        vstate.scroll_offset = vstate.scroll_offset.clamp(0.0, max_scroll);

        let (start_row, end_row) = visible_row_range(vstate.scroll_offset, vp_ext, spec, vstate);
        let cols = vstate.columns;
        let start_idx = (start_row * cols).min(spec.total_count);
        let end_idx = (end_row * cols).min(spec.total_count);
        vstate.last_visible_item_range = (start_idx, end_idx);
        vstate.row_keys.clear();

        // Trigger onEndReached once per data length when scrolled near the bottom/end
        if let Some(ev) = spec.on_end_reached {
            if spec.total_count > 0 && max_scroll > 0.0 {
                let threshold_px = vp_ext * spec.end_reached_threshold.clamp(0.05, 0.95);
                if (vstate.scroll_offset + vp_ext) >= (total_ext - threshold_px)
                    && vstate.last_end_reached_count != Some(spec.total_count)
                {
                    vstate.last_end_reached_count = Some(spec.total_count);
                    end_events.push((spec.scroll_id, spec.total_count, ev));
                }
            }
        }

        let start_offset = row_offset(start_row, spec, vstate) - vstate.scroll_offset;
        let mut window_children = Vec::with_capacity(end_row.saturating_sub(start_row) + 4);

        if spec.kind == VirtualKind::Grid && !spec.horizontal {
            let cell_gap = spec.gap.max(0.0);
            let cell_w =
                ((inner_w - cell_gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(20.0);
            for r in start_row..end_row {
                let mut row_cells = Vec::with_capacity(cols);
                for c in 0..cols {
                    let idx = r * cols + c;
                    if idx >= spec.total_count {
                        break;
                    }
                    let key = spec.builder.item_key(idx);
                    let mut item_node = spec.builder.render_item(idx);
                    if item_node.key.is_none() {
                        item_node.key = Some(key.clone());
                    }
                    item_node.style.width = Dimension::Px(cell_w);
                    if focused_virtual == Some((spec.scroll_id, idx)) {
                        item_node.style.ring_width = 2.0;
                        item_node.style.ring_color = Some(pingnative_css::Color::rgb(37, 99, 235));
                    }
                    row_cells.push(item_node);
                }
                let mut row_node =
                    RenderNode::element(700_000 + (r as u32), "div", "flex flex-row");
                row_node.key = Some(format!("vrow:{r}"));
                row_node.style.flex_direction = FlexDirection::Row;
                row_node.style.gap = cell_gap;
                row_node.style.width = Dimension::Px(inner_w);
                row_node = row_node.with_children(row_cells);
                window_children.push(row_node);
                vstate.row_keys.push((r, format!("grid:{r}")));
            }
        } else {
            let mut active_section = None;
            for r in start_row..end_row {
                if r >= spec.total_count {
                    break;
                }
                if spec.kind == VirtualKind::SectionList && !spec.sections.is_empty() {
                    if let Some((sec_idx, (title, sec_start, _))) = spec
                        .sections
                        .iter()
                        .enumerate()
                        .rev()
                        .find(|(_, (_, s, len))| r >= *s && r < s + len)
                    {
                        if active_section != Some(sec_idx) && (r == *sec_start || r == start_row) {
                            active_section = Some(sec_idx);
                            let mut hdr = spec.builder.section_header(sec_idx, title);
                            hdr.tag = "__section_header".into();
                            hdr.key = Some(format!("sec-hdr:{sec_idx}"));
                            if !spec.horizontal {
                                hdr.style.width = Dimension::Px(inner_w);
                            }
                            window_children.push(hdr);
                        }
                    }
                }
                let key = spec.builder.item_key(r);
                // Re-sync sparse delta from stable key heights across dynamic insert/remove:
                if let Some(&known_size) = vstate.key_sizes.get(&key) {
                    let est = spec.estimated_item_size.max(8.0);
                    let d = known_size - est;
                    if d.abs() > 0.5 {
                        if vstate.delta_by_row.len() < DELTA_ROW_CAP
                            || vstate.delta_by_row.contains_key(&r)
                        {
                            vstate.delta_by_row.insert(r, d);
                        }
                    } else {
                        vstate.delta_by_row.remove(&r);
                    }
                }
                let mut item_node = if spec.kind == VirtualKind::SectionList {
                    let (s_idx, in_sec) = spec
                        .sections
                        .iter()
                        .enumerate()
                        .find(|(_, (_, s, len))| r >= *s && r < s + len)
                        .map(|(si, (_, s, _))| (si, r - s))
                        .unwrap_or((0, r));
                    spec.builder.render_section_item(s_idx, in_sec, r)
                } else {
                    spec.builder.render_item(r)
                };
                if item_node.key.is_none() {
                    item_node.key = Some(key.clone());
                }
                if !spec.horizontal && matches!(item_node.style.width, Dimension::Auto) {
                    item_node.style.width = Dimension::Px(inner_w);
                }
                if focused_virtual == Some((spec.scroll_id, r)) {
                    item_node.style.ring_width = 2.0;
                    item_node.style.ring_color = Some(pingnative_css::Color::rgb(37, 99, 235));
                }
                window_children.push(item_node);
                vstate.row_keys.push((r, key));
            }
        }

        let mut window_node = RenderNode::element(
            node.id.saturating_mul(31).saturating_add(7),
            "__virtual_window",
            "",
        );
        window_node.key = Some(format!("vw:{}:{}", spec.scroll_id, start_row));
        window_node.style.flex_direction = if spec.horizontal {
            FlexDirection::Row
        } else {
            FlexDirection::Column
        };
        window_node.style.gap = spec.gap.max(0.0);
        if spec.horizontal {
            window_node.style.margin.left = start_offset;
            window_node.style.height = Dimension::Px(inner_h);
        } else {
            window_node.style.margin.top = start_offset;
            window_node.style.width = Dimension::Px(inner_w);
        }
        window_node = window_node.with_children(window_children);
        out.children = vec![window_node];
        return out;
    }

    let mut out = node.clone();
    let (cw, ch) = resolve_virtual_viewport_extent(&out.style, false, avail_w, avail_h);
    out.children = node
        .children
        .iter()
        .map(|c| materialize_rec(c, cw, ch, states, focused_virtual, end_events))
        .collect();
    out
}

pub fn update_measured_heights_from_layout(
    layout: &LayoutNode,
    states: &mut HashMap<u32, VirtualScrollState>,
) {
    if let Some(sid) = layout.virtual_scroll_id {
        if let Some(vstate) = states.get_mut(&sid) {
            vstate.last_rect = layout.rect;
            if let Some(win) = layout.children.first() {
                let mut item_nodes: Vec<&LayoutNode> = Vec::new();
                for ch in &win.children {
                    if ch.a11y_role.as_deref() == Some("sectionheader") {
                        continue;
                    }
                    item_nodes.push(ch);
                }
                let est = vstate.estimated_item_size;
                for ((row_idx, key), lnode) in vstate.row_keys.iter().zip(item_nodes.iter()) {
                    let measured = if vstate.horizontal {
                        lnode.rect.width
                    } else {
                        lnode.rect.height
                    };
                    if measured > 1.0 {
                        if (measured - est).abs() > 0.5 {
                            let mut h_map = std::mem::take(&mut vstate.key_sizes);
                            let mut order = std::mem::take(&mut vstate.key_order);
                            let mut deltas = std::mem::take(&mut vstate.delta_by_row);
                            if !h_map.contains_key(key) {
                                if h_map.len() >= KEY_SIZE_CAP {
                                    if let Some(old) = order.pop_front() {
                                        h_map.remove(&old);
                                    }
                                }
                                order.push_back(key.clone());
                            }
                            h_map.insert(key.clone(), measured);
                            let delta = measured - est;
                            if deltas.len() >= DELTA_ROW_CAP && !deltas.contains_key(row_idx) {
                                if let Some(&first_k) = deltas.keys().next() {
                                    deltas.remove(&first_k);
                                }
                            }
                            deltas.insert(*row_idx, delta);
                            vstate.key_sizes = h_map;
                            vstate.key_order = order;
                            vstate.delta_by_row = deltas;
                        } else {
                            vstate.delta_by_row.remove(row_idx);
                            vstate.key_sizes.insert(key.clone(), measured);
                        }
                    }
                }
            }
        }
    }
    for ch in &layout.children {
        update_measured_heights_from_layout(ch, states);
    }
}

/// Finds deepest scrollable virtual container containing `(x, y)` (accounting for page `scroll_y`).
pub fn find_virtual_ids_at_point(
    layout: &LayoutNode,
    x: f32,
    y: f32,
    scroll_y: f32,
    out: &mut Vec<u32>,
) {
    if layout.style.display_none {
        return;
    }
    let eff_y = if layout.style.position_fixed {
        y
    } else {
        y + scroll_y
    };
    if !layout.rect.contains(x, eff_y) {
        return;
    }
    for child in layout.children.iter().rev() {
        find_virtual_ids_at_point(child, x, y, scroll_y, out);
    }
    if let Some(sid) = layout.virtual_scroll_id {
        out.push(sid);
    }
}

pub fn collect_virtual_ids(layout: &LayoutNode, out: &mut Vec<u32>) {
    if let Some(sid) = layout.virtual_scroll_id {
        out.push(sid);
    }
    for c in &layout.children {
        collect_virtual_ids(c, out);
    }
}

pub fn find_clicked_virtual_item_index(
    layout: &LayoutNode,
    scroll_id: u32,
    vstate: &VirtualScrollState,
    x: f32,
    y: f32,
    scroll_y: f32,
) -> Option<usize> {
    if layout.virtual_scroll_id == Some(scroll_id) {
        let eff_y = if layout.style.position_fixed {
            y
        } else {
            y + scroll_y
        };
        if let Some(win) = layout.children.first() {
            let mut item_cursor = 0usize;
            for ch in &win.children {
                if ch.tag == "__section_header" {
                    continue;
                }
                if ch.rect.contains(x, eff_y) {
                    if vstate.kind == VirtualKind::Grid {
                        if let Some((row_idx, _)) = vstate.row_keys.get(item_cursor) {
                            for (c_idx, cell) in ch.children.iter().enumerate() {
                                if cell.rect.contains(x, eff_y) {
                                    return Some(row_idx * vstate.columns.max(1) + c_idx);
                                }
                            }
                            return Some(row_idx * vstate.columns.max(1));
                        }
                    } else if let Some((row_idx, _)) = vstate.row_keys.get(item_cursor) {
                        return Some(*row_idx);
                    }
                }
                item_cursor += 1;
            }
        }
        return None;
    }
    for c in &layout.children {
        if let Some(found) = find_clicked_virtual_item_index(c, scroll_id, vstate, x, y, scroll_y) {
            return Some(found);
        }
    }
    None
}

pub fn find_virtual_item_click_event(
    layout: &LayoutNode,
    scroll_id: u32,
    vstate: &VirtualScrollState,
    target_idx: usize,
) -> Option<EventId> {
    if layout.virtual_scroll_id == Some(scroll_id) {
        if let Some(win) = layout.children.first() {
            let mut item_cursor = 0usize;
            for ch in &win.children {
                if ch.tag == "__section_header" {
                    continue;
                }
                if vstate.kind == VirtualKind::Grid {
                    if let Some((row_idx, _)) = vstate.row_keys.get(item_cursor) {
                        for (c_idx, cell) in ch.children.iter().enumerate() {
                            if row_idx * vstate.columns.max(1) + c_idx == target_idx {
                                return find_any_on_click(cell);
                            }
                        }
                    }
                } else if let Some((row_idx, _)) = vstate.row_keys.get(item_cursor) {
                    if *row_idx == target_idx {
                        return find_any_on_click(ch);
                    }
                }
                item_cursor += 1;
            }
        }
        return None;
    }
    for c in &layout.children {
        if let Some(ev) = find_virtual_item_click_event(c, scroll_id, vstate, target_idx) {
            return Some(ev);
        }
    }
    None
}

fn find_any_on_click(node: &LayoutNode) -> Option<EventId> {
    if node.on_click.is_some() {
        return node.on_click;
    }
    for ch in &node.children {
        if let Some(ev) = find_any_on_click(ch) {
            return Some(ev);
        }
    }
    None
}
