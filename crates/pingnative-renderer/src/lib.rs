//! PingRenderer: Flexbox layout solver, GPU display-list builder, C ABI, and desktop previews.

pub mod c_abi;
pub mod layout;
pub mod linux_font;
pub mod linux_preview;
#[cfg(target_os = "macos")]
pub mod macos_font;
#[cfg(target_os = "macos")]
pub mod macos_preview;
pub mod svg;
#[cfg(target_os = "windows")]
pub mod win32_font;
#[cfg(target_os = "windows")]
pub mod win32_preview;

use pingnative_css::{Color, Edges};
use pingnative_runtime::{EventId, NativeApp, RenderNode, RuntimeHost};

pub use layout::{
    clear_layout_caches, compute_layout, compute_layout_incremental,
    compute_layout_uncached_for_bench, layout_cache_caps, layout_perf_metrics,
    record_display_list_reuse, reset_layout_perf_metrics, set_layout_display_scale,
    subtree_signature, LayoutFrameCache, LayoutNode, LayoutPerfMetrics, LayoutRect,
};

#[derive(Debug, Clone, PartialEq)]
pub struct UiaNode {
    pub control_type: &'static str,
    pub name: String,
    pub rect: LayoutRect,
}

/// Extracts Windows UI Automation (`UIA`) semantic nodes cleanly from a computed `LayoutNode` tree.
pub fn collect_uia_nodes(node: &LayoutNode) -> Vec<UiaNode> {
    fn walk(cur: &LayoutNode, out: &mut Vec<UiaNode>) {
        let ctrl_type = match cur.tag.as_str() {
            "button" => Some("Button"),
            "input" => Some("Edit"),
            "a" => Some("Hyperlink"),
            "h1" | "h2" | "h3" | "p" | "span" => Some("Text"),
            _ if cur.on_click.is_some() || cur.on_click_nav.is_some() => Some("Button"),
            _ => None,
        };
        if let Some(ct) = ctrl_type {
            let label = cur
                .text
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(cur.placeholder.as_deref())
                .unwrap_or(cur.tag.as_str())
                .to_string();
            out.push(UiaNode {
                control_type: ct,
                name: label,
                rect: cur.rect,
            });
        }
        for child in &cur.children {
            walk(child, out);
        }
    }
    let mut nodes = Vec::new();
    walk(node, &mut nodes);
    nodes
}

#[derive(Debug, Clone, PartialEq)]
pub enum DrawCommand {
    FillRect {
        rect: LayoutRect,
        color: Color,
        border_radius: f32,
    },
    StrokeRect {
        rect: LayoutRect,
        color: Color,
        border_width: f32,
        border_radius: f32,
    },
    DrawText {
        x: f32,
        y: f32,
        box_rect: LayoutRect,
        center_x: bool,
        center_y: bool,
        text: String,
        color: Color,
        font_size: f32,
        bold: bool,
        font_family: Option<String>,
    },
    PushClip {
        rect: LayoutRect,
    },
    PopClip,
    DrawImage {
        rect: LayoutRect,
        src: String,
        border_radius: f32,
    },
    DrawSvg {
        rect: LayoutRect,
        markup: String,
    },
}

pub fn build_display_list(layout: &LayoutNode) -> Vec<DrawCommand> {
    build_display_list_with_state(layout, None, 0, 0.0)
}

pub fn build_display_list_with_focus(
    layout: &LayoutNode,
    focused_input_id: Option<u32>,
    cursor_char_idx: usize,
) -> Vec<DrawCommand> {
    build_display_list_with_state(layout, focused_input_id, cursor_char_idx, 0.0)
}

pub fn build_display_list_with_state(
    layout: &LayoutNode,
    focused_input_id: Option<u32>,
    cursor_char_idx: usize,
    scroll_y: f32,
) -> Vec<DrawCommand> {
    let mut commands = Vec::new();
    let mut overlays = Vec::new();
    collect_commands(
        layout,
        &mut commands,
        &mut overlays,
        false,
        focused_input_id,
        cursor_char_idx,
        scroll_y,
        None,
    );
    overlays.sort_by_key(|n| n.style.z_index);
    for overlay in overlays {
        collect_commands(
            overlay,
            &mut commands,
            &mut Vec::new(),
            true,
            focused_input_id,
            cursor_char_idx,
            0.0,
            None,
        );
    }
    commands
}

fn is_overlay_node(node: &LayoutNode) -> bool {
    node.style.position_fixed || node.style.position_absolute
}

fn emit_border_commands(node: &LayoutNode, opacity: f32, out: &mut Vec<DrawCommand>) {
    let Some(bc) = node.style.border_color else {
        return;
    };
    let color = bc.with_opacity(opacity);
    if color.a == 0 {
        return;
    }
    let edges = if node.style.border_edges.max_edge() > 0.0 {
        node.style.border_edges
    } else if node.style.border_width > 0.0 {
        Edges::all(node.style.border_width)
    } else {
        return;
    };

    if edges.is_uniform_positive() {
        out.push(DrawCommand::StrokeRect {
            rect: node.rect,
            color,
            border_width: edges.top,
            border_radius: node.style.border_radius,
        });
        return;
    }

    let r = node.rect;
    if edges.top > 0.0 {
        out.push(DrawCommand::FillRect {
            rect: LayoutRect {
                x: r.x,
                y: r.y,
                width: r.width,
                height: edges.top,
            },
            color,
            border_radius: 0.0,
        });
    }
    if edges.bottom > 0.0 {
        out.push(DrawCommand::FillRect {
            rect: LayoutRect {
                x: r.x,
                y: r.y + r.height - edges.bottom,
                width: r.width,
                height: edges.bottom,
            },
            color,
            border_radius: 0.0,
        });
    }
    if edges.left > 0.0 {
        out.push(DrawCommand::FillRect {
            rect: LayoutRect {
                x: r.x,
                y: r.y,
                width: edges.left,
                height: r.height,
            },
            color,
            border_radius: 0.0,
        });
    }
    if edges.right > 0.0 {
        out.push(DrawCommand::FillRect {
            rect: LayoutRect {
                x: r.x + r.width - edges.right,
                y: r.y,
                width: edges.right,
                height: r.height,
            },
            color,
            border_radius: 0.0,
        });
    }
}

fn intersect_rect(a: LayoutRect, b: LayoutRect) -> Option<LayoutRect> {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.width).min(b.x + b.width);
    let y2 = (a.y + a.height).min(b.y + b.height);
    if x2 > x1 && y2 > y1 {
        Some(LayoutRect {
            x: x1,
            y: y1,
            width: x2 - x1,
            height: y2 - y1,
        })
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_commands<'a>(
    node: &'a LayoutNode,
    out: &mut Vec<DrawCommand>,
    overlays: &mut Vec<&'a LayoutNode>,
    in_overlay: bool,
    focused_input_id: Option<u32>,
    cursor_char_idx: usize,
    scroll_y: f32,
    clip_rect: Option<LayoutRect>,
) {
    if node.style.display_none {
        return;
    }
    if !in_overlay && is_overlay_node(node) {
        overlays.push(node);
        return;
    }

    let opacity = node.style.opacity.clamp(0.0, 1.0);
    if opacity <= 0.001 {
        return;
    }

    let eff_scroll = if node.style.position_fixed {
        0.0
    } else {
        scroll_y
    };
    let rect = LayoutRect {
        x: node.rect.x,
        y: node.rect.y - eff_scroll,
        width: node.rect.width,
        height: node.rect.height,
    };
    if let Some(clip) = clip_rect {
        if rect.y + rect.height <= clip.y
            || rect.y >= clip.y + clip.height
            || rect.x + rect.width <= clip.x
            || rect.x >= clip.x + clip.width
        {
            return;
        }
    }

    if node.style.shadow_level > 0 && rect.width > 0.0 && rect.height > 0.0 {
        let (y_off, spread, alpha) = match node.style.shadow_level {
            1 => (1.5, 0.5, 14),
            2 => (2.5, 1.0, 22),
            3 => (4.0, 1.5, 30),
            _ => (6.0, 2.0, 38),
        };
        out.push(DrawCommand::FillRect {
            rect: LayoutRect {
                x: rect.x - spread * 0.5,
                y: rect.y + y_off,
                width: rect.width + spread,
                height: rect.height + spread * 0.5,
            },
            color: Color::rgba(15, 23, 42, alpha).with_opacity(opacity),
            border_radius: node.style.border_radius,
        });
    }

    if let Some(bg) = node.style.background_color {
        let fill = bg.with_opacity(opacity);
        if fill.a > 0 {
            let clipped = clip_rect.map_or(Some(rect), |c| intersect_rect(rect, c));
            if let Some(draw_r) = clipped {
                out.push(DrawCommand::FillRect {
                    rect: draw_r,
                    color: fill,
                    border_radius: node.style.border_radius,
                });
            }
        }
    }

    let mut scrolled_node = node.clone();
    scrolled_node.rect = rect;
    emit_border_commands(&scrolled_node, opacity, out);

    if let Some(src) = &node.image_src {
        if rect.width > 0.0 && rect.height > 0.0 {
            out.push(DrawCommand::DrawImage {
                rect,
                src: src.clone(),
                border_radius: node.style.border_radius,
            });
        }
    }
    if let Some(markup) = &node.svg_markup {
        if rect.width > 0.0 && rect.height > 0.0 {
            out.push(DrawCommand::DrawSvg {
                rect,
                markup: markup.clone(),
            });
        }
    }

    let is_focused = focused_input_id == Some(node.id);
    if is_focused {
        out.push(DrawCommand::StrokeRect {
            rect: LayoutRect {
                x: rect.x - 1.0,
                y: rect.y - 1.0,
                width: rect.width + 2.0,
                height: rect.height + 2.0,
            },
            color: Color::rgb(59, 130, 246).with_opacity(opacity),
            border_width: 2.0,
            border_radius: node.style.border_radius + 1.0,
        });
    } else if node.style.ring_width > 0.0 {
        if let Some(rc) = node.style.ring_color {
            let color = rc.with_opacity(opacity);
            if color.a > 0 {
                out.push(DrawCommand::StrokeRect {
                    rect: LayoutRect {
                        x: rect.x - node.style.ring_width * 0.5,
                        y: rect.y - node.style.ring_width * 0.5,
                        width: rect.width + node.style.ring_width,
                        height: rect.height + node.style.ring_width,
                    },
                    color,
                    border_width: node.style.ring_width,
                    border_radius: node.style.border_radius + node.style.ring_width * 0.5,
                });
            }
        }
    }

    let is_input_node = node.tag == "input";
    let display_owned: Option<(String, bool)> = if is_input_node {
        let raw_val = node.text.as_deref().unwrap_or("");
        if raw_val.is_empty() {
            node.placeholder.clone().map(|ph| (ph, true))
        } else if node.is_password {
            let len = raw_val.chars().count();
            Some(("•".repeat(len), false))
        } else {
            Some((raw_val.to_string(), false))
        }
    } else {
        node.text.clone().map(|t| (t, false))
    };

    if let Some((raw_text, is_placeholder)) = display_owned {
        let transformed = node.style.text_transform.apply(&raw_text);
        let max_text_w = (rect.width - node.style.padding.horizontal()).max(0.0);
        let font_family = node.style.font_family.as_draw_family();
        let ff = font_family.as_deref();
        let lines = if node.style.truncate || is_input_node {
            vec![layout::truncate_text_to_width_for_font(
                &transformed,
                max_text_w,
                node.style.font_size,
                node.style.font_bold,
                ff,
            )]
        } else if node.style.whitespace_nowrap {
            vec![transformed.clone()]
        } else {
            let mut wrapped = layout::wrap_text_for_font(
                &transformed,
                max_text_w,
                node.style.font_size,
                node.style.font_bold,
                ff,
            );
            if let Some(clamp) = node.style.line_clamp {
                wrapped.truncate(clamp as usize);
            }
            wrapped
        };
        let line_count = lines.len();
        let line_h = layout::effective_line_height(&node.style);
        let total_h = line_h * line_count.max(1) as f32;
        let center_x = node.style.justify_content == pingnative_css::JustifyContent::Center
            || node.style.text_align == pingnative_css::TextAlign::Center;
        let center_y =
            node.style.align_items == pingnative_css::AlignItems::Center || is_input_node;
        let base_y = if center_y {
            rect.y + (rect.height - total_h).max(0.0) / 2.0
        } else {
            rect.y + node.style.padding.top
        };
        let text_color = if is_placeholder {
            Color::rgb(148, 163, 184).with_opacity(opacity)
        } else {
            node.style.text_color.with_opacity(opacity)
        };
        let mut first_line_origin = None;
        for (line_idx, line) in lines.into_iter().enumerate() {
            let est_w = layout::estimate_text_size_for_font(
                &line,
                node.style.font_size,
                node.style.font_bold,
                ff,
            )
            .0;
            let text_x = if center_x {
                rect.x + (rect.width - est_w).max(0.0) / 2.0
            } else if node.style.text_align == pingnative_css::TextAlign::Right {
                (rect.x + rect.width - node.style.padding.right - est_w).max(rect.x)
            } else {
                rect.x + node.style.padding.left
            };
            let text_y = base_y + (line_idx as f32) * line_h;
            if first_line_origin.is_none() {
                first_line_origin = Some((text_x, text_y));
            }
            let line_visible = clip_rect
                .map(|c| text_y + line_h > c.y && text_y < c.y + c.height)
                .unwrap_or(true);
            if !line.is_empty() && line_visible {
                out.push(DrawCommand::DrawText {
                    x: text_x,
                    y: text_y,
                    box_rect: rect,
                    center_x,
                    center_y: center_y && line_count == 1,
                    text: line,
                    color: text_color,
                    font_size: node.style.font_size,
                    bold: node.style.font_bold,
                    font_family: font_family.clone(),
                });
            }
        }
        if is_focused && is_input_node {
            let (base_x, caret_y) = first_line_origin.unwrap_or((
                rect.x + node.style.padding.left,
                rect.y + (rect.height - line_h).max(0.0) / 2.0,
            ));
            let caret_offset = if is_placeholder || transformed.is_empty() {
                0.0
            } else {
                let clamped = cursor_char_idx.min(transformed.chars().count());
                let prefix: String = transformed.chars().take(clamped).collect();
                layout::estimate_text_size_for_font(
                    &prefix,
                    node.style.font_size,
                    node.style.font_bold,
                    ff,
                )
                .0
            };
            out.push(DrawCommand::FillRect {
                rect: LayoutRect {
                    x: (base_x + caret_offset).min(rect.x + rect.width - 3.0),
                    y: caret_y + 1.0,
                    width: 1.5,
                    height: (line_h - 2.0).max(12.0),
                },
                color: Color::rgb(37, 99, 235),
                border_radius: 0.0,
            });
        }
    } else if is_focused && is_input_node {
        let line_h = layout::effective_line_height(&node.style);
        out.push(DrawCommand::FillRect {
            rect: LayoutRect {
                x: rect.x + node.style.padding.left,
                y: rect.y + (rect.height - line_h).max(0.0) / 2.0 + 1.0,
                width: 1.5,
                height: (line_h - 2.0).max(12.0),
            },
            color: Color::rgb(37, 99, 235),
            border_radius: 0.0,
        });
    }

    let flow_children: Vec<&LayoutNode> = node
        .children
        .iter()
        .filter(|c| !c.style.display_none && !is_overlay_node(c))
        .collect();
    if node.style.divide_y > 0.0 && flow_children.len() > 1 {
        let div_color = node
            .style
            .divide_color
            .unwrap_or(Color::rgb(226, 232, 240))
            .with_opacity(opacity);
        let inner_w = (rect.width - node.style.padding.horizontal()).max(0.0);
        let inner_x = rect.x + node.style.padding.left;
        for child in flow_children.iter().skip(1) {
            out.push(DrawCommand::FillRect {
                rect: LayoutRect {
                    x: inner_x,
                    y: child.rect.y - eff_scroll,
                    width: inner_w,
                    height: node.style.divide_y,
                },
                color: div_color,
                border_radius: 0.0,
            });
        }
    }
    if node.style.divide_x > 0.0 && flow_children.len() > 1 {
        let div_color = node
            .style
            .divide_color
            .unwrap_or(Color::rgb(226, 232, 240))
            .with_opacity(opacity);
        let inner_h = (rect.height - node.style.padding.vertical()).max(0.0);
        let inner_y = rect.y + node.style.padding.top;
        for child in flow_children.iter().skip(1) {
            out.push(DrawCommand::FillRect {
                rect: LayoutRect {
                    x: child.rect.x,
                    y: inner_y,
                    width: node.style.divide_x,
                    height: inner_h,
                },
                color: div_color,
                border_radius: 0.0,
            });
        }
    }

    let pushed_clip = if node.style.overflow_hidden && !node.children.is_empty() {
        let clip_r = match clip_rect {
            Some(prev) => intersect_rect(rect, prev).unwrap_or(rect),
            None => rect,
        };
        out.push(DrawCommand::PushClip { rect: clip_r });
        Some(clip_r)
    } else {
        None
    };

    let child_clip = pushed_clip.or(clip_rect);

    for child in &node.children {
        collect_commands(
            child,
            out,
            overlays,
            in_overlay,
            focused_input_id,
            cursor_char_idx,
            eff_scroll,
            child_clip,
        );
    }

    if pushed_clip.is_some() {
        out.push(DrawCommand::PopClip);
    }
}

pub fn hit_test(layout: &LayoutNode, x: f32, y: f32) -> Option<EventId> {
    hit_test_scrolled(layout, x, y, 0.0)
}

pub fn hit_test_scrolled(layout: &LayoutNode, x: f32, y: f32, scroll_y: f32) -> Option<EventId> {
    let mut overlays = Vec::new();
    collect_overlay_nodes(layout, &mut overlays);
    overlays.sort_by_key(|n| n.style.z_index);
    for overlay in overlays.into_iter().rev() {
        if let Some(hit) = hit_test_inner(overlay, x, y, true, 0.0) {
            return Some(hit);
        }
    }
    hit_test_inner(layout, x, y, false, scroll_y)
}

fn collect_overlay_nodes<'a>(node: &'a LayoutNode, out: &mut Vec<&'a LayoutNode>) {
    if node.style.display_none {
        return;
    }
    if is_overlay_node(node) {
        out.push(node);
        return;
    }
    for child in &node.children {
        collect_overlay_nodes(child, out);
    }
}

fn hit_test_inner(
    layout: &LayoutNode,
    x: f32,
    y: f32,
    in_overlay: bool,
    scroll_y: f32,
) -> Option<EventId> {
    if layout.style.display_none {
        return None;
    }
    if !in_overlay && is_overlay_node(layout) {
        return None;
    }
    let eff_scroll = if layout.style.position_fixed {
        0.0
    } else {
        scroll_y
    };
    let shifted_y = y + eff_scroll;
    if !layout.rect.contains(x, shifted_y) {
        return None;
    }
    for child in layout.children.iter().rev() {
        if let Some(hit) = hit_test_inner(child, x, y, in_overlay, eff_scroll) {
            return Some(hit);
        }
    }
    layout.on_click
}

fn hit_test_nav_scrolled(layout: &LayoutNode, x: f32, y: f32, scroll_y: f32) -> Option<String> {
    let mut overlays = Vec::new();
    collect_overlay_nodes(layout, &mut overlays);
    overlays.sort_by_key(|n| n.style.z_index);
    for overlay in overlays.into_iter().rev() {
        if let Some(hit) = hit_test_nav_inner(overlay, x, y, true, 0.0) {
            return Some(hit);
        }
    }
    hit_test_nav_inner(layout, x, y, false, scroll_y)
}

fn hit_test_nav_inner(
    layout: &LayoutNode,
    x: f32,
    y: f32,
    in_overlay: bool,
    scroll_y: f32,
) -> Option<String> {
    if layout.style.display_none || (!in_overlay && is_overlay_node(layout)) {
        return None;
    }
    let eff_scroll = if layout.style.position_fixed {
        0.0
    } else {
        scroll_y
    };
    if !layout.rect.contains(x, y + eff_scroll) {
        return None;
    }
    for child in layout.children.iter().rev() {
        if let Some(hit) = hit_test_nav_inner(child, x, y, in_overlay, eff_scroll) {
            return Some(hit);
        }
    }
    layout.on_click_nav.clone()
}

fn find_input_at_point(layout: &LayoutNode, x: f32, y: f32, scroll_y: f32) -> Option<&LayoutNode> {
    if layout.style.display_none {
        return None;
    }
    let eff_scroll = if layout.style.position_fixed {
        0.0
    } else {
        scroll_y
    };
    if !layout.rect.contains(x, y + eff_scroll) {
        return None;
    }
    for child in layout.children.iter().rev() {
        if let Some(hit) = find_input_at_point(child, x, y, eff_scroll) {
            return Some(hit);
        }
    }
    if layout.tag == "input" {
        Some(layout)
    } else {
        None
    }
}

fn compute_content_bottom(node: &LayoutNode) -> f32 {
    if node.style.display_none || node.style.position_fixed {
        return 0.0;
    }
    let mut max_b = node.rect.y + node.rect.height;
    for c in &node.children {
        max_b = max_b.max(compute_content_bottom(c));
    }
    max_b
}

fn find_node_by_id(layout: &LayoutNode, id: u32) -> Option<&LayoutNode> {
    if layout.id == id {
        return Some(layout);
    }
    for child in &layout.children {
        if let Some(found) = find_node_by_id(child, id) {
            return Some(found);
        }
    }
    None
}

fn collect_input_ids(layout: &LayoutNode, out: &mut Vec<(u32, usize)>) {
    if layout.style.display_none {
        return;
    }
    if layout.tag == "input" {
        let len = layout.text.as_deref().unwrap_or("").chars().count();
        out.push((layout.id, len));
    }
    for child in &layout.children {
        collect_input_ids(child, out);
    }
}

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

fn is_indic_virama(c: char) -> bool {
    matches!(
        c as u32,
        0x094D | 0x09CD | 0x0A4D | 0x0ACD | 0x0B4D | 0x0BCD | 0x0C4D | 0x0CCD | 0x0D4D
    )
}

fn is_indic_consonant(c: char) -> bool {
    let cp = c as u32;
    (0x0915..=0x0939).contains(&cp)
        || (0x0958..=0x095F).contains(&cp)
        || (0x0995..=0x09B9).contains(&cp)
        || (0x0A15..=0x0A39).contains(&cp)
        || (0x0A95..=0x0AB9).contains(&cp)
        || (0x0B15..=0x0B39).contains(&cp)
        || (0x0B95..=0x0BB9).contains(&cp)
        || (0x0C15..=0x0C39).contains(&cp)
        || (0x0C95..=0x0CB9).contains(&cp)
        || (0x0D15..=0x0D3A).contains(&cp)
}

fn is_grapheme_extend_or_spacing(c: char) -> bool {
    let cp = c as u32;
    (0x0300..=0x036F).contains(&cp)
        || (0x0483..=0x0489).contains(&cp)
        || (0x0591..=0x05BD).contains(&cp)
        || cp == 0x05BF
        || (0x05C1..=0x05C2).contains(&cp)
        || (0x05C4..=0x05C5).contains(&cp)
        || cp == 0x05C7
        || (0x0610..=0x061A).contains(&cp)
        || (0x064B..=0x065F).contains(&cp)
        || cp == 0x0670
        || (0x06D6..=0x06DC).contains(&cp)
        || (0x06DF..=0x06E4).contains(&cp)
        || (0x06E7..=0x06E8).contains(&cp)
        || (0x06EA..=0x06ED).contains(&cp)
        || (0x0900..=0x0903).contains(&cp)
        || (0x093A..=0x094F).contains(&cp)
        || (0x0951..=0x0957).contains(&cp)
        || (0x0962..=0x0963).contains(&cp)
        || (0x0981..=0x0983).contains(&cp)
        || (0x09BC..=0x09CD).contains(&cp)
        || cp == 0x09D7
        || (0x0A01..=0x0A03).contains(&cp)
        || (0x0A3C..=0x0A4D).contains(&cp)
        || (0x0A81..=0x0A83).contains(&cp)
        || (0x0ABC..=0x0ACD).contains(&cp)
        || (0x0B01..=0x0B03).contains(&cp)
        || (0x0B3C..=0x0B4D).contains(&cp)
        || (0x0B82..=0x0B83).contains(&cp)
        || (0x0BBE..=0x0BCD).contains(&cp)
        || (0x0C00..=0x0C04).contains(&cp)
        || (0x0C3E..=0x0C56).contains(&cp)
        || (0x0C62..=0x0C63).contains(&cp)
        || (0x0C81..=0x0C83).contains(&cp)
        || (0x0CBC..=0x0CCD).contains(&cp)
        || (0x0D00..=0x0D03).contains(&cp)
        || (0x0D3E..=0x0D4D).contains(&cp)
        || (0x1AB0..=0x1AFF).contains(&cp)
        || (0x1DC0..=0x1DFF).contains(&cp)
        || (0x20D0..=0x20FF).contains(&cp)
        || (0xFE00..=0xFE0F).contains(&cp)
        || (0xFE20..=0xFE2F).contains(&cp)
        || (0x1F3FB..=0x1F3FF).contains(&cp)
        || (0xE0100..=0xE01EF).contains(&cp)
}

fn is_grapheme_boundary(chars: &[char], idx: usize) -> bool {
    if idx == 0 || idx >= chars.len() {
        return true;
    }
    let prev = chars[idx - 1];
    let curr = chars[idx];
    if prev == '\r' && curr == '\n' {
        return false;
    }
    if prev == '\r'
        || prev == '\n'
        || prev.is_control()
        || curr == '\r'
        || curr == '\n'
        || curr.is_control()
    {
        return true;
    }
    if curr == '\u{200D}' || is_grapheme_extend_or_spacing(curr) {
        return false;
    }
    if prev == '\u{200D}' {
        return false;
    }
    if is_indic_virama(prev) && is_indic_consonant(curr) && idx >= 2 {
        let mut j = idx - 2;
        loop {
            let c = chars[j];
            if is_indic_consonant(c) {
                return false;
            }
            if !is_grapheme_extend_or_spacing(c) || j == 0 {
                break;
            }
            j -= 1;
        }
    }
    if is_regional_indicator(prev) && is_regional_indicator(curr) {
        let mut count = 0usize;
        let mut j = idx;
        while j > 0 && is_regional_indicator(chars[j - 1]) {
            count += 1;
            j -= 1;
        }
        if count % 2 == 1 {
            return false;
        }
    }
    true
}

fn prev_grapheme_boundary(chars: &[char], idx: usize) -> usize {
    let mut pos = idx.min(chars.len());
    if pos == 0 {
        return 0;
    }
    pos -= 1;
    while pos > 0 && !is_grapheme_boundary(chars, pos) {
        pos -= 1;
    }
    pos
}

fn next_grapheme_boundary(chars: &[char], idx: usize) -> usize {
    let len = chars.len();
    let mut pos = idx.min(len);
    if pos >= len {
        return len;
    }
    pos += 1;
    while pos < len && !is_grapheme_boundary(chars, pos) {
        pos += 1;
    }
    pos
}

pub struct PingEngine<A: NativeApp> {
    pub host: RuntimeHost<A>,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub scroll_y: f32,
    pub content_height: f32,
    pub focused_input_id: Option<u32>,
    pub cursor_char_idx: usize,
    last_layout: Option<LayoutNode>,
    last_commands: Vec<DrawCommand>,
    layout_cache: LayoutFrameCache,
    last_tree_sig: Option<u64>,
    last_viewport_quantized: (i32, i32),
    last_draw_state: (Option<u32>, usize, i32),
}

impl<A: NativeApp> PingEngine<A> {
    pub fn new(app: A, width: f32, height: f32) -> Self {
        let mut engine = Self {
            host: RuntimeHost::new(app),
            viewport_width: width,
            viewport_height: height,
            scroll_y: 0.0,
            content_height: height,
            focused_input_id: None,
            cursor_char_idx: 0,
            last_layout: None,
            last_commands: Vec::new(),
            layout_cache: LayoutFrameCache::new(),
            last_tree_sig: None,
            last_viewport_quantized: (0, 0),
            last_draw_state: (None, 0, 0),
        };
        engine.host.state.os.width = width;
        engine.host.state.os.height = height;
        engine.relayout();
        engine
    }

    pub fn perf_metrics(&self) -> LayoutPerfMetrics {
        layout_perf_metrics()
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        if (self.viewport_width - width).abs() < 0.05
            && (self.viewport_height - height).abs() < 0.05
            && self.last_layout.is_some()
        {
            return;
        }
        self.viewport_width = width;
        self.viewport_height = height;
        self.host.state.os.width = width;
        self.host.state.os.height = height;
        self.relayout();
    }

    pub fn relayout(&mut self) {
        let vw = self.viewport_width;
        let vh = self.viewport_height;
        let vp_q = ((vw * 10.0).round() as i32, (vh * 10.0).round() as i32);
        let tree: &RenderNode = self.host.tree();
        let tree_sig = subtree_signature(tree);

        if self.last_tree_sig == Some(tree_sig)
            && self.last_viewport_quantized == vp_q
            && self.last_layout.is_some()
        {
            let draw_state = (
                self.focused_input_id,
                self.cursor_char_idx,
                (self.scroll_y * 10.0).round() as i32,
            );
            if self.last_draw_state == draw_state {
                record_display_list_reuse();
                return;
            }
            if let Some(layout) = self.last_layout.take() {
                self.rebuild_commands_from_layout(&layout);
                self.last_layout = Some(layout);
                self.last_draw_state = draw_state;
                return;
            }
        }

        let layout = compute_layout_incremental(tree, vw, vh, &mut self.layout_cache);
        self.content_height = compute_content_bottom(&layout).max(vh);
        let max_scroll = (self.content_height - vh).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
        if let Some(fid) = self.focused_input_id {
            if let Some(node) = find_node_by_id(&layout, fid) {
                let max_len = node.text.as_deref().unwrap_or("").chars().count();
                self.cursor_char_idx = self.cursor_char_idx.min(max_len);
            } else {
                self.focused_input_id = None;
                self.cursor_char_idx = 0;
            }
        }
        self.rebuild_commands_from_layout(&layout);
        self.last_tree_sig = Some(tree_sig);
        self.last_viewport_quantized = vp_q;
        self.last_draw_state = (
            self.focused_input_id,
            self.cursor_char_idx,
            (self.scroll_y * 10.0).round() as i32,
        );
        self.last_layout = Some(layout);
    }

    fn rebuild_commands_from_layout(&mut self, layout: &LayoutNode) {
        let mut cmds = build_display_list_with_state(
            layout,
            self.focused_input_id,
            self.cursor_char_idx,
            self.scroll_y,
        );
        let max_scroll = (self.content_height - self.viewport_height).max(0.0);
        if max_scroll > 2.0 && self.viewport_height > 20.0 {
            let thumb_h =
                (self.viewport_height * (self.viewport_height / self.content_height)).max(24.0);
            let track_h = (self.viewport_height - thumb_h - 8.0).max(0.0);
            let thumb_y = 4.0 + track_h * (self.scroll_y / max_scroll);
            cmds.push(DrawCommand::FillRect {
                rect: LayoutRect {
                    x: self.viewport_width - 5.0,
                    y: thumb_y,
                    width: 3.0,
                    height: thumb_h,
                },
                color: Color::rgba(100, 116, 139, 140),
                border_radius: 1.5,
            });
        }
        self.last_commands = cmds;
    }

    pub fn scroll_by(&mut self, delta_y: f32) -> bool {
        let max_scroll = (self.content_height - self.viewport_height).max(0.0);
        let next = (self.scroll_y + delta_y).clamp(0.0, max_scroll);
        if (next - self.scroll_y).abs() < 0.25 {
            return false;
        }
        self.scroll_y = next;
        if let Some(layout) = self.last_layout.take() {
            self.rebuild_commands_from_layout(&layout);
            self.last_layout = Some(layout);
        }
        true
    }

    pub fn touch_down(&mut self, x: f32, y: f32) -> bool {
        let prev_focus = self.focused_input_id;
        let scroll_y = self.scroll_y;
        let hit_input = self
            .last_layout
            .as_ref()
            .and_then(|layout| find_input_at_point(layout, x, y, scroll_y))
            .map(|n| (n.id, n.text.as_deref().unwrap_or("").chars().count()));
        let mut focus_changed = false;
        if let Some((input_id, char_len)) = hit_input {
            self.focused_input_id = Some(input_id);
            self.cursor_char_idx = char_len;
            focus_changed = prev_focus != Some(input_id);
        } else if prev_focus.is_some() {
            self.focused_input_id = None;
            focus_changed = true;
        }

        let event = self
            .last_layout
            .as_ref()
            .and_then(|layout| hit_test_scrolled(layout, x, y, scroll_y));
        let nav_href = self
            .last_layout
            .as_ref()
            .and_then(|layout| hit_test_nav_scrolled(layout, x, y, scroll_y));
        let mut dirty = false;
        if let Some(ev) = event {
            dirty = self.host.trigger(ev);
        } else if let Some(href) = nav_href {
            self.host.state.nav_push(href);
            dirty = self.host.trigger(EventId(0)) || self.host.state.is_dirty();
        }
        if dirty || focus_changed {
            self.relayout();
            return true;
        }
        false
    }

    pub fn has_focused_input(&self) -> bool {
        self.focused_input_id.is_some()
    }

    pub fn text_input(&mut self, text: &str) -> bool {
        let Some(fid) = self.focused_input_id else {
            return false;
        };
        let filtered: String = text.chars().filter(|c| !c.is_control()).collect();
        if filtered.is_empty() {
            return false;
        }
        let Some((slot, on_change, current)) = self.last_layout.as_ref().and_then(|l| {
            find_node_by_id(l, fid).map(|n| {
                (
                    n.input_slot,
                    n.on_change,
                    n.text.clone().unwrap_or_default(),
                )
            })
        }) else {
            return false;
        };
        let current = slot.map(|s| self.host.state.get_text(s)).unwrap_or(current);
        let mut chars: Vec<char> = current.chars().collect();
        let idx = self.cursor_char_idx.min(chars.len());
        let ins: Vec<char> = filtered.chars().collect();
        let ins_len = ins.len();
        chars.splice(idx..idx, ins);
        self.cursor_char_idx = idx + ins_len;
        let next: String = chars.into_iter().collect();
        self.commit_input_value(slot, on_change, next)
    }

    pub fn key_down(&mut self, key: &str) -> bool {
        let Some(fid) = self.focused_input_id else {
            return false;
        };
        let Some((slot, on_change, on_submit, current)) = self.last_layout.as_ref().and_then(|l| {
            find_node_by_id(l, fid).map(|n| {
                (
                    n.input_slot,
                    n.on_change,
                    n.on_submit,
                    n.text.clone().unwrap_or_default(),
                )
            })
        }) else {
            return false;
        };
        let current = slot.map(|s| self.host.state.get_text(s)).unwrap_or(current);
        let mut chars: Vec<char> = current.chars().collect();
        let idx = self.cursor_char_idx.min(chars.len());
        match key {
            "Backspace" => {
                if idx == 0 {
                    return false;
                }
                let prev = prev_grapheme_boundary(&chars, idx);
                chars.drain(prev..idx);
                self.cursor_char_idx = prev;
                let next: String = chars.into_iter().collect();
                self.commit_input_value(slot, on_change, next)
            }
            "Delete" => {
                if idx >= chars.len() {
                    return false;
                }
                let next_idx = next_grapheme_boundary(&chars, idx);
                chars.drain(idx..next_idx);
                let next: String = chars.into_iter().collect();
                self.commit_input_value(slot, on_change, next)
            }
            "ArrowLeft" => {
                if idx > 0 {
                    self.cursor_char_idx = prev_grapheme_boundary(&chars, idx);
                    self.relayout();
                    return true;
                }
                false
            }
            "ArrowRight" => {
                if idx < chars.len() {
                    self.cursor_char_idx = next_grapheme_boundary(&chars, idx);
                    self.relayout();
                    return true;
                }
                false
            }
            "Home" => {
                self.cursor_char_idx = 0;
                self.relayout();
                true
            }
            "End" => {
                self.cursor_char_idx = chars.len();
                self.relayout();
                true
            }
            "Escape" => {
                self.focused_input_id = None;
                self.relayout();
                true
            }
            "Tab" => {
                if let Some(layout) = &self.last_layout {
                    let mut inputs = Vec::new();
                    collect_input_ids(layout, &mut inputs);
                    if let Some(pos) = inputs.iter().position(|(id, _)| *id == fid) {
                        let (next_id, next_len) = inputs[(pos + 1) % inputs.len()];
                        self.focused_input_id = Some(next_id);
                        self.cursor_char_idx = next_len;
                        self.relayout();
                        return true;
                    }
                }
                false
            }
            "Enter" => {
                if let Some(ev) = on_submit {
                    let changed = self.host.trigger(ev);
                    if changed {
                        self.relayout();
                    }
                    return changed;
                }
                false
            }
            _ => false,
        }
    }

    fn commit_input_value(
        &mut self,
        slot: Option<usize>,
        on_change: Option<EventId>,
        next: String,
    ) -> bool {
        self.host.state.set_event_text(&next);
        if let Some(ev) = on_change {
            let _ = self.host.trigger(ev);
        }
        if let Some(s) = slot {
            self.host
                .state
                .set(s, pingnative_runtime::StateValue::Text(next));
        }
        self.relayout();
        true
    }

    pub fn poll_reload(&mut self) -> bool {
        if self.host.poll_reload() {
            self.relayout();
            return true;
        }
        false
    }

    pub fn commands(&self) -> &[DrawCommand] {
        &self.last_commands
    }

    pub fn layout(&self) -> Option<&LayoutNode> {
        self.last_layout.as_ref()
    }

    pub fn active_system_bar(&mut self) -> Option<pingnative_runtime::SystemBarStyle> {
        pingnative_runtime::find_system_bar(self.host.tree())
    }

    pub fn set_device_info(
        &mut self,
        os_version: String,
        device_model: String,
        device_manufacturer: String,
        sdk_version: String,
        is_emulator: bool,
        is_tablet: bool,
    ) {
        let info = &mut self.host.state.os;
        info.os_version = os_version;
        info.device_model = device_model;
        info.device_manufacturer = device_manufacturer;
        info.sdk_version = sdk_version;
        info.is_emulator = is_emulator;
        info.is_tablet = is_tablet;
        self.relayout();
    }

    pub fn set_storage_dir(&mut self, dir: std::path::PathBuf) {
        self.host.set_storage_dir(dir);
        self.relayout();
    }

    pub fn drain_native_calls(&mut self) -> Vec<pingnative_runtime::NativeCallRequest> {
        self.host.state.drain_native_calls()
    }

    pub fn set_native_telemetry(
        &mut self,
        battery_level: f64,
        battery_charging: bool,
        network_connected: bool,
        network_type: String,
        clipboard_text: String,
    ) {
        let rt = &mut self.host.state.native;
        rt.battery_level = battery_level;
        rt.battery_charging = battery_charging;
        rt.network_connected = network_connected;
        rt.network_type = network_type;
        if !clipboard_text.is_empty() {
            rt.clipboard_text = clipboard_text;
        }
        self.relayout();
    }

    pub fn resolve_native_async(
        &mut self,
        request_id: u64,
        ok: bool,
        value_text: &str,
        error: Option<&str>,
    ) -> bool {
        let (changed, reject_ev) = self
            .host
            .state
            .resolve_native_async_with_catch(request_id, ok, value_text, error);
        let mut any = changed;
        if let Some(ev) = reject_ev {
            any |= self.host.trigger(ev);
        }
        self.host.pump_deferred();
        if any || self.host.state.is_dirty() {
            self.relayout();
            any = true;
        }
        any
    }
}

#[cfg(test)]
pub(crate) fn layout_test_guard() -> std::sync::MutexGuard<'static, ()> {
    static M: std::sync::Mutex<()> = std::sync::Mutex::new(());
    M.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pingnative_runtime::StateStore;
    use pingnative_runtime::StateValue;

    struct CounterApp;

    impl NativeApp for CounterApp {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
        }

        fn render(&self, state: &StateStore) -> RenderNode {
            let count = state.get_i64(0);
            RenderNode::element(1, "div", "flex items-center p-4 gap-4").with_children(vec![
                RenderNode::element(2, "h1", "").with_text(format!("Counter: {count}")),
                RenderNode::element(3, "button", "bg-blue-500 text-white p-4")
                    .with_text("Increment")
                    .with_on_click(EventId(1)),
            ])
        }

        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                state.set(0, StateValue::Int(state.get_i64(0) + 1));
            }
        }
    }

    #[test]
    fn renders_layout_and_handles_button_hit_test() {
        let mut engine = PingEngine::new(CounterApp, 800.0, 600.0);
        let btn_rect = engine.layout().unwrap().children[1].rect;
        assert!(btn_rect.width > 50.0);
        assert!(btn_rect.height > 30.0);

        let cx = btn_rect.x + btn_rect.width / 2.0;
        let cy = btn_rect.y + btn_rect.height / 2.0;
        assert!(engine.touch_down(cx, cy));

        let has_counter_1 = engine.commands().iter().any(|cmd| match cmd {
            DrawCommand::DrawText { text, .. } => text == "Counter: 1",
            _ => false,
        });
        assert!(has_counter_1);
    }

    #[test]
    fn inherits_parent_text_styles_into_unclassed_children() {
        let _guard = crate::layout_test_guard();
        struct BrandApp;
        impl NativeApp for BrandApp {
            fn init_state(&self, _state: &mut StateStore) {}
            fn render(&self, _state: &StateStore) -> RenderNode {
                RenderNode::element(
                    1,
                    "Link",
                    "flex items-center gap-2 text-lg font-bold text-slate-900",
                )
                .with_children(vec![
                    RenderNode::element(2, "span", "").with_text("PingAndroid"),
                    RenderNode::element(3, "span", "text-xs font-normal text-white")
                        .with_text("Badge"),
                ])
            }
            fn dispatch(&mut self, _event: EventId, _state: &mut StateStore) {}
        }

        let engine = PingEngine::new(BrandApp, 411.0, 860.0);
        let brand = engine
            .commands()
            .iter()
            .find_map(|c| match c {
                DrawCommand::DrawText {
                    text,
                    font_size,
                    bold,
                    color,
                    ..
                } if text == "PingAndroid" => Some((*font_size, *bold, *color)),
                _ => None,
            })
            .expect("PingAndroid text");
        assert_eq!(brand.0, 18.0);
        assert!(brand.1);
        assert_eq!(brand.2, Color::rgb(15, 23, 42));

        let badge = engine
            .commands()
            .iter()
            .find_map(|c| match c {
                DrawCommand::DrawText {
                    text,
                    font_size,
                    bold,
                    color,
                    ..
                } if text == "Badge" => Some((*font_size, *bold, *color)),
                _ => None,
            })
            .expect("Badge text");
        assert_eq!(badge.0, 12.0);
        assert!(!badge.1);
        assert_eq!(badge.2, Color::WHITE);
    }

    #[test]
    fn clamps_max_width_and_wraps_long_text_on_mobile_viewport() {
        let _guard = crate::layout_test_guard();
        struct LoginCardApp;
        impl NativeApp for LoginCardApp {
            fn init_state(&self, _state: &mut StateStore) {}
            fn render(&self, _state: &StateStore) -> RenderNode {
                RenderNode::element(1, "main", "w-full flex flex-col items-center px-3 py-4")
                    .with_children(vec![RenderNode::element(
                        2,
                        "div",
                        "mx-auto max-w-md rounded-xl border border-slate-200 bg-white p-6",
                    )
                    .with_children(vec![RenderNode::element(
                        3,
                        "p",
                        "text-sm text-slate-500",
                    )
                    .with_text(
                        "Demo authentication using the local UserModel & useAuth hook.",
                    )])])
            }
            fn dispatch(&mut self, _event: EventId, _state: &mut StateStore) {}
        }

        let engine = PingEngine::new(LoginCardApp, 411.0, 860.0);
        let card_rect = engine.layout().unwrap().children[0].rect;
        assert!(
            card_rect.width <= 387.1,
            "card width {} overflowed mobile viewport",
            card_rect.width
        );
        let drawn_lines: Vec<String> = engine
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::DrawText { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert!(
            drawn_lines.len() >= 2,
            "expected wrapped multi-line text, got: {drawn_lines:?}"
        );
    }

    #[test]
    fn renders_responsive_grid_mx_auto_per_edge_borders_and_dividers() {
        struct DashboardTestApp;
        impl NativeApp for DashboardTestApp {
            fn init_state(&self, _state: &mut StateStore) {}
            fn render(&self, _state: &StateStore) -> RenderNode {
                RenderNode::element(1, "div", "w-full flex flex-col bg-slate-100").with_children(
                    vec![
                        RenderNode::element(
                            2,
                            "header",
                            "border-b border-slate-200 bg-white px-4 py-3",
                        )
                        .with_children(vec![RenderNode::element(
                            3,
                            "span",
                            "hidden md:flex",
                        )
                        .with_text("DesktopOnly")]),
                        RenderNode::element(
                            4,
                            "div",
                            "mx-auto max-w-md w-full p-4 divide-y divide-slate-100",
                        )
                        .with_children(vec![
                            RenderNode::element(5, "p", "capitalize").with_text("android target"),
                            RenderNode::element(6, "p", "uppercase").with_text("ios target"),
                        ]),
                        RenderNode::element(
                            7,
                            "div",
                            "grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4 px-4",
                        )
                        .with_children(vec![
                            RenderNode::element(8, "div", "p-4").with_text("Card 1"),
                            RenderNode::element(9, "div", "p-4").with_text("Card 2"),
                            RenderNode::element(10, "div", "p-4").with_text("Card 3"),
                            RenderNode::element(11, "div", "p-4").with_text("Card 4"),
                        ]),
                    ],
                )
            }
            fn dispatch(&mut self, _event: EventId, _state: &mut StateStore) {}
        }

        // Mobile viewport (411px): 1 grid column, `hidden md:flex` stays hidden.
        let mut engine = PingEngine::new(DashboardTestApp, 411.0, 860.0);
        let grid_mobile = &engine.layout().unwrap().children[2];
        assert_eq!(
            grid_mobile.children[0].rect.x,
            grid_mobile.children[1].rect.x
        );
        assert!(grid_mobile.children[1].rect.y > grid_mobile.children[0].rect.y);
        assert!(!engine.commands().iter().any(|c| matches!(
            c,
            DrawCommand::DrawText { text, .. } if text == "DesktopOnly"
        )));
        // `border-b` emits a 1px bottom FillRect strip rather than a full 4-sided StrokeRect.
        assert!(!engine
            .commands()
            .iter()
            .any(|c| matches!(c, DrawCommand::StrokeRect { .. })));
        // `capitalize` and `uppercase` transform drawn text.
        assert!(engine.commands().iter().any(|c| matches!(
            c,
            DrawCommand::DrawText { text, .. } if text == "Android Target"
        )));
        assert!(engine.commands().iter().any(|c| matches!(
            c,
            DrawCommand::DrawText { text, .. } if text == "IOS TARGET"
        )));

        // Desktop viewport (1100px): 4 grid columns side by side, `mx-auto max-w-md` centered,
        // and `hidden md:flex` becomes visible.
        engine.resize(1100.0, 860.0);
        let centered_card = &engine.layout().unwrap().children[1];
        assert!((centered_card.rect.width - 448.0).abs() < 0.1);
        assert!((centered_card.rect.x - ((1100.0 - 448.0) / 2.0)).abs() < 0.5);

        let grid_desktop = &engine.layout().unwrap().children[2];
        assert_eq!(
            grid_desktop.children[0].rect.y,
            grid_desktop.children[3].rect.y
        );
        assert!(grid_desktop.children[3].rect.x > grid_desktop.children[0].rect.x);
        assert!(engine.commands().iter().any(|c| matches!(
            c,
            DrawCommand::DrawText { text, .. } if text == "DesktopOnly"
        )));
    }

    #[test]
    fn focuses_input_types_masks_password_and_submits_on_enter() {
        let _guard = crate::layout_test_guard();
        struct InputFormApp;
        impl NativeApp for InputFormApp {
            fn init_state(&self, state: &mut StateStore) {
                state.init_slot(0, StateValue::Text("a".into()));
                state.init_slot(1, StateValue::Text("secret".into()));
                state.init_slot(2, StateValue::Text(String::new()));
            }
            fn render(&self, state: &StateStore) -> RenderNode {
                RenderNode::element(1, "form", "flex flex-col gap-2 p-4").with_children(vec![
                    RenderNode::element(2, "input", "border border-slate-300 px-3 py-2")
                        .with_text(state.get_text(0))
                        .with_input_slot(0)
                        .with_on_change(EventId(1))
                        .with_on_submit(EventId(2))
                        .with_placeholder("Email"),
                    RenderNode::element(3, "input", "border border-slate-300 px-3 py-2")
                        .with_text(state.get_text(1))
                        .with_input_slot(1)
                        .with_password(true),
                    RenderNode::element(4, "p", "").with_text(state.get_text(2)),
                ])
            }
            fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
                if event == EventId(1) {
                    state.set(0, state.event_value());
                } else if event == EventId(2) {
                    state.set(2, StateValue::Text(state.get_text(0)));
                }
            }
        }

        let mut engine = PingEngine::new(InputFormApp, 400.0, 400.0);
        let input_rect = engine.layout().unwrap().children[0].rect;
        assert!(engine.touch_down(input_rect.x + 10.0, input_rect.y + 10.0));
        assert!(engine.has_focused_input());
        assert!(engine.text_input("@b"));
        assert_eq!(engine.host.state.get_text(0), "a@b");
        assert!(engine.key_down("Backspace"));
        assert_eq!(engine.host.state.get_text(0), "a@");
        assert!(engine.text_input("c.io"));
        assert!(engine.key_down("Enter"));
        assert_eq!(engine.host.state.get_text(2), "a@c.io");
        // Verify dynamic 6-dot password masking ("secret"):
        assert!(engine.commands().iter().any(|c| matches!(
            c,
            DrawCommand::DrawText { text, .. } if text == "••••••"
        )));
    }

    #[test]
    fn scrolls_viewport_keeps_fixed_header_and_clicks_scrolled_button() {
        let _guard = crate::layout_test_guard();
        struct LongPageApp;
        impl NativeApp for LongPageApp {
            fn init_state(&self, state: &mut StateStore) {
                state.init_slot(0, StateValue::Int(0));
            }
            fn render(&self, state: &StateStore) -> RenderNode {
                let mut children = vec![RenderNode::element(
                    10,
                    "header",
                    "fixed top-0 left-0 right-0 h-12 bg-white",
                )
                .with_text("Header")];
                for i in 0..12u32 {
                    children.push(
                        RenderNode::element(20 + i, "div", "h-12 bg-slate-100")
                            .with_text(format!("Row {i}")),
                    );
                }
                children.push(
                    RenderNode::element(50, "button", "h-12 bg-blue-600 text-white")
                        .with_text(format!("Bottom {}", state.get_i64(0)))
                        .with_on_click(EventId(1)),
                );
                RenderNode::element(1, "div", "flex flex-col").with_children(children)
            }
            fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
                if event == EventId(1) {
                    state.set(0, StateValue::Int(1));
                }
            }
        }

        let mut engine = PingEngine::new(LongPageApp, 400.0, 240.0);
        assert!(engine.content_height > 500.0);
        assert!(engine.scroll_by(450.0));
        assert!(engine.scroll_y > 0.0);

        // Fixed header remains at y = 0 even after scrolling:
        let header_y = engine
            .commands()
            .iter()
            .find_map(|c| match c {
                DrawCommand::DrawText { text, box_rect, .. } if text == "Header" => {
                    Some(box_rect.y)
                }
                _ => None,
            })
            .expect("header present");
        assert!(header_y.abs() < 0.5);

        // Find scrolled bottom button coordinates and tap it:
        let btn_rect = engine
            .commands()
            .iter()
            .find_map(|c| match c {
                DrawCommand::FillRect { rect, color, .. }
                    if color.r == 37 && color.g == 99 && color.b == 235 =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .expect("scrolled blue button visible");
        assert!(btn_rect.y < 240.0);
        assert!(engine.touch_down(btn_rect.x + 10.0, btn_rect.y + 10.0));
        assert_eq!(engine.host.state.get_i64(0), 1);
    }

    #[test]
    fn emits_push_pop_clip_and_handles_unicode_telugu_emoji_input() {
        let _guard = crate::layout_test_guard();
        struct UnicodeClipApp;
        impl NativeApp for UnicodeClipApp {
            fn init_state(&self, state: &mut StateStore) {
                state.init_slot(0, StateValue::Text(String::new()));
            }
            fn render(&self, state: &StateStore) -> RenderNode {
                RenderNode::element(1, "div", "overflow-hidden w-64 h-12").with_children(vec![
                    RenderNode::element(2, "input", "border border-slate-300 px-2 py-1")
                        .with_text(state.get_text(0))
                        .with_input_slot(0),
                ])
            }
            fn dispatch(&mut self, _event: EventId, _state: &mut StateStore) {}
        }

        let mut engine = PingEngine::new(UnicodeClipApp, 400.0, 200.0);
        assert!(matches!(
            engine.commands().first(),
            Some(DrawCommand::PushClip { .. })
        ));
        assert!(matches!(
            engine.commands().last(),
            Some(DrawCommand::PopClip)
        ));

        let r = engine.layout().unwrap().children[0].rect;
        assert!(engine.touch_down(r.x + 8.0, r.y + 8.0));
        // Insert Telugu script + emoji, navigate & delete cleanly on Unicode grapheme boundaries:
        assert!(engine.text_input("తెలుగు🚀"));
        assert_eq!(engine.host.state.get_text(0), "తెలుగు🚀");
        assert!(engine.key_down("ArrowLeft"));
        assert!(engine.key_down("Backspace")); // deletes whole grapheme 'గు' before 🚀
        assert_eq!(engine.host.state.get_text(0), "తెలు🚀");
        assert!(engine.key_down("Home"));
        assert!(engine.text_input("A "));
        assert_eq!(engine.host.state.get_text(0), "A తెలు🚀");
        assert!(engine.key_down("ArrowRight")); // jumps across 'తె'
        assert!(engine.key_down("Delete")); // deletes whole grapheme 'లు'
        assert_eq!(engine.host.state.get_text(0), "A తె🚀");
        assert!(engine.key_down("End"));
        assert!(engine.key_down("Backspace"));
        assert_eq!(engine.host.state.get_text(0), "A తె");
        // Verify ZWJ family emoji, skin tone modifier, and regional flag delete cleanly as single clusters:
        assert!(engine.text_input("👨\u{200D}👩\u{200D}👧👍🏽🇮🇳"));
        assert!(engine.key_down("Backspace"));
        assert_eq!(engine.host.state.get_text(0), "A తె👨\u{200D}👩\u{200D}👧👍🏽");
        assert!(engine.key_down("Backspace"));
        assert_eq!(engine.host.state.get_text(0), "A తె👨\u{200D}👩\u{200D}👧");
        assert!(engine.key_down("Backspace"));
        assert_eq!(engine.host.state.get_text(0), "A తె");
    }

    #[test]
    fn emits_draw_image_and_parses_svg_vector_primitives() {
        let _guard = crate::layout_test_guard();
        struct MediaApp;
        impl NativeApp for MediaApp {
            fn init_state(&self, _state: &mut StateStore) {}
            fn render(&self, _state: &StateStore) -> RenderNode {
                RenderNode::element(1, "div", "flex flex-col p-4 gap-2").with_children(vec![
                    RenderNode::element(2, "img", "w-16 h-16 rounded-lg")
                        .with_image_src("/avatar.png"),
                    RenderNode::element(3, "svg", "w-6 h-6")
                        .with_svg_markup("<svg viewBox=\"0 0 24 24\"><rect x=\"2\" y=\"2\" width=\"20\" height=\"20\" fill=\"#2563EB\"/><circle cx=\"12\" cy=\"12\" r=\"6\" fill=\"#FFFFFF\"/><path d=\"M4 12 L10 18 L20 6\" stroke=\"#10B981\"/></svg>"),
                ])
            }
            fn dispatch(&mut self, _event: EventId, _state: &mut StateStore) {}
        }

        let engine = PingEngine::new(MediaApp, 320.0, 240.0);
        assert!(engine.commands().iter().any(|c| matches!(
            c,
            DrawCommand::DrawImage { src, .. } if src == "/avatar.png"
        )));
        let svg_cmd = engine.commands().iter().find_map(|c| match c {
            DrawCommand::DrawSvg { rect, markup } => Some((*rect, markup.as_str())),
            _ => None,
        });
        let (rect, markup) = svg_cmd.expect("expected DrawSvg command");
        let prims = svg::parse_svg_primitives(markup, rect);
        assert_eq!(prims.len(), 3);
        assert!(matches!(prims[0], svg::SvgPrimitive::Rect { .. }));
        assert!(matches!(prims[1], svg::SvgPrimitive::Circle { .. }));
        assert!(matches!(prims[2], svg::SvgPrimitive::Polyline { .. }));
    }

    #[test]
    fn incremental_layout_and_text_caches_reuse_unchanged_subtrees_and_reset_on_scale_change() {
        let _guard = crate::layout_test_guard();
        struct TwoCardApp;
        impl NativeApp for TwoCardApp {
            fn init_state(&self, state: &mut StateStore) {
                state.init_slot(0, StateValue::Int(0));
            }
            fn render(&self, state: &StateStore) -> RenderNode {
                let count = state.get_i64(0);
                RenderNode::element(1, "div", "flex flex-col p-4 gap-3").with_children(vec![
                    RenderNode::element(2, "div", "p-3 bg-white rounded-lg")
                        .with_children(vec![RenderNode::element(3, "p", "text-sm text-slate-700")
                            .with_text("Static Header Card")]),
                    RenderNode::element(4, "button", "bg-blue-600 text-white p-3 rounded-lg")
                        .with_text(format!("Count: {count}"))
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

        clear_layout_caches();
        reset_layout_perf_metrics();
        let mut engine = PingEngine::new(TwoCardApp, 480.0, 320.0);
        let first_m = engine.perf_metrics();
        assert!(first_m.text_cache_len > 0);
        assert!(first_m.subtree_cache_misses > 0);

        // Identical relayout reuses full display list without layout work:
        engine.relayout();
        let after_noop = engine.perf_metrics();
        assert!(after_noop.display_list_reuses > first_m.display_list_reuses);

        // Mutating only one card hits text cache + subtree cache for the unchanged header card:
        let btn = engine
            .commands()
            .iter()
            .find_map(|c| match c {
                DrawCommand::DrawText { text, box_rect, .. } if text == "Count: 0" => {
                    Some((box_rect.x + 4.0, box_rect.y + 4.0))
                }
                _ => None,
            })
            .expect("Count button");
        assert!(engine.touch_down(btn.0, btn.1));
        let after_mut = engine.perf_metrics();
        assert!(after_mut.subtree_cache_hits > first_m.subtree_cache_hits);
        assert!(after_mut.text_cache_hits > first_m.text_cache_hits);

        // Changing display scale invalidates bounded text/wrap caches cleanly:
        set_layout_display_scale(2.0);
        assert_eq!(engine.perf_metrics().text_cache_len, 0);
        set_layout_display_scale(1.0);
    }

    #[test]
    fn text_and_wrap_caches_stay_bounded_and_clear_on_invalidation() {
        let _guard = crate::layout_test_guard();
        let (text_cap, wrap_cap, _subtree_cap) = layout_cache_caps();
        clear_layout_caches();
        reset_layout_perf_metrics();

        // Populate beyond TEXT_CACHE_CAP via synthetic render nodes:
        let children: Vec<RenderNode> = (0..(text_cap + 64))
            .map(|i| {
                RenderNode::element(i as u32 + 10, "p", "text-sm w-40")
                    .with_text(format!("BoundedCacheEntry {i} wrapping sample"))
            })
            .collect();
        let root = RenderNode::element(1, "div", "flex flex-col").with_children(children);
        let _ = compute_layout(&root, 400.0, 600.0);
        let m = layout_perf_metrics();
        assert!(m.text_cache_len <= text_cap);
        assert!(m.wrap_cache_len <= wrap_cap);

        // Font/scale invalidation resets caches cleanly:
        clear_layout_caches();
        let after = layout_perf_metrics();
        assert_eq!(after.text_cache_len, 0);
        assert_eq!(after.wrap_cache_len, 0);
    }

    #[test]
    fn collects_win32_uia_nodes_for_buttons_inputs_and_text() {
        let _guard = crate::layout_test_guard();
        let engine = PingEngine::new(CounterApp, 480.0, 320.0);
        let uia = collect_uia_nodes(engine.layout().expect("layout"));
        assert!(uia
            .iter()
            .any(|n| n.control_type == "Text" && n.name == "Counter: 0"));
        assert!(uia
            .iter()
            .any(|n| n.control_type == "Button" && n.name == "Increment"));
    }
}
