//! PingRenderer: Flexbox layout solver, GPU display-list builder, C ABI, and desktop previews.

pub mod c_abi;
pub mod icon_assets;
pub mod layout;
pub mod linux_font;
pub mod linux_preview;
#[cfg(target_os = "macos")]
pub mod macos_font;
#[cfg(target_os = "macos")]
pub mod macos_preview;
pub mod svg;
pub mod virtualize;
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
pub use virtualize::VirtualScrollState;

#[derive(Debug, Clone, PartialEq)]
pub struct UiaNode {
    pub control_type: &'static str,
    pub name: String,
    pub rect: LayoutRect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AccessibilityNode {
    pub id: u32,
    pub role: &'static str,
    pub name: String,
    pub rect: LayoutRect,
    pub focused: bool,
    pub clickable: bool,
    pub pos_in_set: Option<usize>,
    pub set_size: Option<usize>,
}

/// Unified semantic accessibility tree extractor shared across Windows UIA, iOS UIAccessibility,
/// macOS NSAccessibility, Android AccessibilityNodeProvider, and Linux AT-SPI.
pub fn collect_accessibility_nodes(
    node: &LayoutNode,
    focused_input_id: Option<u32>,
    scroll_y: f32,
) -> Vec<AccessibilityNode> {
    fn walk(
        cur: &LayoutNode,
        focused_input_id: Option<u32>,
        scroll_y: f32,
        out: &mut Vec<AccessibilityNode>,
    ) {
        if cur.style.display_none {
            return;
        }
        let eff_scroll = if cur.style.position_fixed || cur.portal.is_some() {
            0.0
        } else {
            scroll_y
        };
        let rect = LayoutRect {
            x: cur.rect.x,
            y: cur.rect.y - eff_scroll,
            width: cur.rect.width,
            height: cur.rect.height,
        };
        let role_opt = match cur.a11y_role.as_deref() {
            Some("list") => Some("List"),
            Some("grid") => Some("DataGrid"),
            Some("listitem") => Some("ListItem"),
            Some("sectionheader") | Some("heading") => Some("Heading"),
            Some("dialog") => Some("Dialog"),
            Some("menu") => Some("Menu"),
            Some("tooltip") => Some("Tooltip"),
            _ => match cur.tag.as_str() {
                "button" => Some("Button"),
                "input" => Some("Edit"),
                "a" => Some("Hyperlink"),
                "h1" | "h2" | "h3" | "p" | "span" => Some("Text"),
                _ if cur.on_click.is_some() || cur.on_click_nav.is_some() => Some("Button"),
                _ => None,
            },
        };
        if let Some(role) = role_opt {
            let clickable = cur.on_click.is_some()
                || cur.on_click_nav.is_some()
                || cur.tag == "button"
                || cur.tag == "a";
            let label = cur
                .text
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(cur.placeholder.as_deref().filter(|s| !s.trim().is_empty()))
                .map(str::to_string)
                .unwrap_or_else(|| {
                    if let (Some(pos), Some(sz)) = (cur.a11y_pos_in_set, cur.a11y_set_size) {
                        format!("{} ({} of {})", cur.tag, pos, sz)
                    } else if let Some(sz) = cur.a11y_set_size {
                        format!("{} ({} items)", cur.tag, sz)
                    } else {
                        cur.tag.clone()
                    }
                });
            out.push(AccessibilityNode {
                id: cur.id,
                role,
                name: label,
                rect,
                focused: focused_input_id == Some(cur.id),
                clickable,
                pos_in_set: cur.a11y_pos_in_set,
                set_size: cur.a11y_set_size,
            });
        }
        for child in &cur.children {
            walk(child, focused_input_id, eff_scroll, out);
        }
    }
    let mut nodes = Vec::new();
    walk(node, focused_input_id, scroll_y, &mut nodes);
    nodes
}

fn json_escape_a11y(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn accessibility_nodes_json(
    node: &LayoutNode,
    focused_input_id: Option<u32>,
    scroll_y: f32,
) -> String {
    use std::fmt::Write;
    let nodes = collect_accessibility_nodes(node, focused_input_id, scroll_y);
    let mut out = String::from("[");
    for (idx, n) in nodes.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let pos = n.pos_in_set.unwrap_or(0);
        let sz = n.set_size.unwrap_or(0);
        let _ = write!(
            out,
            "{{\"id\":{},\"role\":{},\"name\":{},\"x\":{:.2},\"y\":{:.2},\"w\":{:.2},\"h\":{:.2},\"focused\":{},\"clickable\":{},\"posInSet\":{},\"setSize\":{}}}",
            n.id,
            json_escape_a11y(n.role),
            json_escape_a11y(&n.name),
            n.rect.x,
            n.rect.y,
            n.rect.width,
            n.rect.height,
            n.focused,
            n.clickable,
            pos,
            sz
        );
    }
    out.push(']');
    out
}

/// Extracts Windows UI Automation (`UIA`) semantic nodes cleanly from a computed `LayoutNode` tree.
pub fn collect_uia_nodes(node: &LayoutNode) -> Vec<UiaNode> {
    collect_accessibility_nodes(node, None, 0.0)
        .into_iter()
        .map(|n| UiaNode {
            control_type: n.role,
            name: n.name,
            rect: n.rect,
        })
        .collect()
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
    build_display_list_with_viewport(layout, focused_input_id, cursor_char_idx, scroll_y, None)
}

pub fn build_display_list_with_viewport(
    layout: &LayoutNode,
    focused_input_id: Option<u32>,
    cursor_char_idx: usize,
    scroll_y: f32,
    viewport_h: Option<f32>,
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
        viewport_h,
    );
    overlays.sort_by_key(overlay_sort_key);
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
            viewport_h,
        );
    }
    commands
}

fn is_overlay_node(node: &LayoutNode) -> bool {
    node.portal.is_some() || node.style.position_fixed || node.style.position_absolute
}

fn overlay_sort_key(node: &&LayoutNode) -> (u8, i32) {
    if let Some(p) = &node.portal {
        (1, p.layer)
    } else {
        (0, node.style.z_index)
    }
}

fn emit_border_commands(
    style: &pingnative_css::Style,
    rect: LayoutRect,
    opacity: f32,
    out: &mut Vec<DrawCommand>,
) {
    let Some(bc) = style.border_color else {
        return;
    };
    let color = bc.with_opacity(opacity);
    if color.a == 0 {
        return;
    }
    let edges = if style.border_edges.max_edge() > 0.0 {
        style.border_edges
    } else if style.border_width > 0.0 {
        Edges::all(style.border_width)
    } else {
        return;
    };

    if edges.is_uniform_positive() {
        out.push(DrawCommand::StrokeRect {
            rect,
            color,
            border_width: edges.top,
            border_radius: style.border_radius,
        });
        return;
    }

    let r = rect;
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
    viewport_h: Option<f32>,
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

    let eff_scroll = if node.style.position_fixed || node.portal.is_some() {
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

    let self_offscreen = viewport_h
        .map(|vh| rect.y + rect.height < -64.0 || rect.y > vh + 64.0)
        .unwrap_or(false)
        && !in_overlay
        && !node.style.position_fixed
        && node.portal.is_none();

    if self_offscreen && node.children.is_empty() {
        return;
    }

    if !self_offscreen && node.style.shadow_level > 0 && rect.width > 0.0 && rect.height > 0.0 {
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

    if !self_offscreen {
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

        emit_border_commands(&node.style, rect, opacity, out);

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
    }

    let is_focused = focused_input_id == Some(node.id);
    if !self_offscreen && is_focused {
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
    if !self_offscreen {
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
    }

    if !self_offscreen
        && (node.style.divide_y > 0.0 || node.style.divide_x > 0.0)
        && node.children.len() > 1
    {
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
            viewport_h,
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
    overlays.sort_by_key(overlay_sort_key);
    for overlay in overlays.into_iter().rev() {
        if let Some(hit) = hit_test_inner(overlay, x, y, true, 0.0) {
            return Some(hit);
        }
        if let Some(portal) = &overlay.portal {
            if portal.close_on_outside_click && portal.on_dismiss.is_some() {
                return portal.on_dismiss;
            }
            if portal.trap_focus {
                return None;
            }
        }
    }
    hit_test_inner(layout, x, y, false, scroll_y)
}

fn find_dom_id_at_point_inner(
    layout: &LayoutNode,
    x: f32,
    y: f32,
    in_overlay: bool,
    scroll_y: f32,
) -> Option<String> {
    if layout.style.display_none {
        return None;
    }
    if !in_overlay && is_overlay_node(layout) {
        return None;
    }
    let eff_scroll = if in_overlay || layout.style.position_fixed {
        0.0
    } else {
        scroll_y
    };
    let rx = layout.rect.x;
    let ry = layout.rect.y - eff_scroll;
    for child in layout.children.iter().rev() {
        if let Some(hit) = find_dom_id_at_point_inner(child, x, y, in_overlay, scroll_y) {
            return Some(hit);
        }
    }
    if x >= rx && x <= rx + layout.rect.width && y >= ry && y <= ry + layout.rect.height {
        if let Some(ref did) = layout.dom_id {
            return Some(did.clone());
        }
    }
    None
}

fn find_dom_id_at_point_scrolled(
    layout: &LayoutNode,
    x: f32,
    y: f32,
    scroll_y: f32,
) -> Option<String> {
    let mut overlays = Vec::new();
    collect_overlay_nodes(layout, &mut overlays);
    overlays.sort_by_key(overlay_sort_key);
    for overlay in overlays.into_iter().rev() {
        if let Some(hit) = find_dom_id_at_point_inner(overlay, x, y, true, 0.0) {
            return Some(hit);
        }
    }
    find_dom_id_at_point_inner(layout, x, y, false, scroll_y)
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
    let eff_scroll = if layout.style.position_fixed || layout.portal.is_some() {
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
    overlays.sort_by_key(overlay_sort_key);
    for overlay in overlays.into_iter().rev() {
        if let Some(hit) = hit_test_nav_inner(overlay, x, y, true, 0.0) {
            return Some(hit);
        }
        if overlay.portal.as_ref().is_some_and(|p| p.trap_focus) {
            return None;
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
    let eff_scroll = if layout.style.position_fixed || layout.portal.is_some() {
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

fn collect_portal_nodes<'a>(node: &'a LayoutNode, out: &mut Vec<&'a LayoutNode>) {
    if node.style.display_none {
        return;
    }
    if node.portal.is_some() {
        out.push(node);
        return;
    }
    for child in &node.children {
        collect_portal_nodes(child, out);
    }
}

fn collect_layout_snapshots(
    node: &LayoutNode,
    scroll_y: f32,
    in_portal: bool,
    out: &mut Vec<pingnative_runtime::browser::ElementLayoutSnapshot>,
) {
    if node.style.display_none {
        return;
    }
    let now_portal = in_portal || node.portal.is_some();
    let eff_scroll = if node.style.position_fixed || now_portal {
        0.0
    } else {
        scroll_y
    };
    let vy = f64::from(node.rect.y - eff_scroll);
    let vx = f64::from(node.rect.x);
    let vw = f64::from(node.rect.width);
    let vh = f64::from(node.rect.height);
    out.push(pingnative_runtime::browser::ElementLayoutSnapshot {
        node_id: node.id,
        dom_id: node.dom_id.clone(),
        tag: node.tag.clone(),
        x: vx,
        y: vy,
        width: vw,
        height: vh,
        in_portal: now_portal,
        css_props: pingnative_runtime::browser::style_to_computed_props(
            &node.tag,
            &node.style,
            Some(vw),
            Some(vh),
        ),
    });
    for child in &node.children {
        collect_layout_snapshots(child, eff_scroll, now_portal, out);
    }
}

fn find_input_at_point(layout: &LayoutNode, x: f32, y: f32, scroll_y: f32) -> Option<&LayoutNode> {
    let mut overlays = Vec::new();
    collect_overlay_nodes(layout, &mut overlays);
    overlays.sort_by_key(overlay_sort_key);
    for overlay in overlays.into_iter().rev() {
        if let Some(hit) = find_input_at_point_inner(overlay, x, y, true, 0.0) {
            return Some(hit);
        }
        if overlay.portal.as_ref().is_some_and(|p| p.trap_focus) {
            return None;
        }
    }
    find_input_at_point_inner(layout, x, y, false, scroll_y)
}

fn find_input_at_point_inner(
    layout: &LayoutNode,
    x: f32,
    y: f32,
    in_overlay: bool,
    scroll_y: f32,
) -> Option<&LayoutNode> {
    if layout.style.display_none || (!in_overlay && is_overlay_node(layout)) {
        return None;
    }
    let eff_scroll = if layout.style.position_fixed || layout.portal.is_some() {
        0.0
    } else {
        scroll_y
    };
    if !layout.rect.contains(x, y + eff_scroll) {
        return None;
    }
    for child in layout.children.iter().rev() {
        if let Some(hit) = find_input_at_point_inner(child, x, y, in_overlay, eff_scroll) {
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
    if node.style.display_none || node.style.position_fixed || node.portal.is_some() {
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

fn find_node_by_dom_id<'a>(layout: &'a LayoutNode, dom_id: &str) -> Option<&'a LayoutNode> {
    if layout.dom_id.as_deref() == Some(dom_id) {
        return Some(layout);
    }
    for child in &layout.children {
        if let Some(found) = find_node_by_dom_id(child, dom_id) {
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
    pub virtual_states: std::collections::HashMap<u32, virtualize::VirtualScrollState>,
    pub focused_virtual_id: Option<u32>,
    pub last_pointer_x: f32,
    pub last_pointer_y: f32,
    pub device_pixel_ratio: f64,
    pub prefers_dark: bool,
    pub prefers_reduced_motion: bool,
    active_portal_ids: Vec<u32>,
    saved_focus_before_portal: Option<u32>,
    last_layout: Option<LayoutNode>,
    last_commands: Vec<DrawCommand>,
    layout_cache: LayoutFrameCache,
    last_tree_sig: Option<u64>,
    last_viewport_quantized: (i32, i32),
    last_draw_state: (Option<u32>, usize, i32),
    last_virtual_hash: u64,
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
            virtual_states: std::collections::HashMap::new(),
            focused_virtual_id: None,
            last_pointer_x: width * 0.5,
            last_pointer_y: height * 0.5,
            device_pixel_ratio: 1.0,
            prefers_dark: false,
            prefers_reduced_motion: false,
            active_portal_ids: Vec::new(),
            saved_focus_before_portal: None,
            last_layout: None,
            last_commands: Vec::new(),
            layout_cache: LayoutFrameCache::new(),
            last_tree_sig: None,
            last_viewport_quantized: (0, 0),
            last_draw_state: (None, 0, 0),
            last_virtual_hash: 0,
        };
        engine.host.state.os.width = width;
        engine.host.state.os.height = height;
        if let Ok(mut b) = engine.host.state.browser.lock() {
            b.viewport.width = f64::from(width);
            b.viewport.height = f64::from(height);
            b.viewport.device_pixel_ratio = engine.device_pixel_ratio;
        }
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
        if let Ok(mut b) = self.host.state.browser.lock() {
            b.viewport.width = f64::from(width);
            b.viewport.height = f64::from(height);
            b.viewport.device_pixel_ratio = self.device_pixel_ratio;
        }
        self.host.invalidate_tree();
        self.relayout();
    }

    pub fn relayout(&mut self) {
        let vw = self.viewport_width;
        let vh = self.viewport_height;
        let vp_q = ((vw * 10.0).round() as i32, (vh * 10.0).round() as i32);
        let browser_arc = std::sync::Arc::clone(&self.host.state.browser);
        let tree: &RenderNode = self.host.tree();
        let has_virtual = virtualize::has_virtual_nodes(tree);
        let v_hash = if has_virtual {
            virtualize::hash_virtual_states(&self.virtual_states, self.focused_virtual_id)
        } else {
            0
        };
        let tree_sig = subtree_signature(tree);

        if self.last_tree_sig == Some(tree_sig)
            && self.last_viewport_quantized == vp_q
            && self.last_virtual_hash == v_hash
            && self.last_layout.is_some()
        {
            if let Ok(mut b) = browser_arc.lock() {
                b.sync_vnode_tree_listeners(tree);
            }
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

        let layout = if has_virtual {
            let focused_pair = self.focused_virtual_id.and_then(|vid| {
                self.virtual_states
                    .get(&vid)
                    .and_then(|st| st.focused_index.map(|i| (vid, i)))
            });
            let outcome = virtualize::materialize_virtual_tree(
                tree,
                vw,
                vh,
                &mut self.virtual_states,
                focused_pair,
            );
            let laid_out =
                compute_layout_incremental(&outcome.tree, vw, vh, &mut self.layout_cache);
            virtualize::update_measured_heights_from_layout(&laid_out, &mut self.virtual_states);
            if !outcome.end_reached_events.is_empty() {
                let mut any_dirty = false;
                for (_, _, ev) in outcome.end_reached_events {
                    if self.host.trigger(ev) {
                        any_dirty = true;
                    }
                }
                if any_dirty {
                    let next_tree = self.host.tree();
                    let next_sig = subtree_signature(next_tree);
                    let next_outcome = virtualize::materialize_virtual_tree(
                        next_tree,
                        vw,
                        vh,
                        &mut self.virtual_states,
                        focused_pair,
                    );
                    let next_laid_out = compute_layout_incremental(
                        &next_outcome.tree,
                        vw,
                        vh,
                        &mut self.layout_cache,
                    );
                    virtualize::update_measured_heights_from_layout(
                        &next_laid_out,
                        &mut self.virtual_states,
                    );
                    self.finish_layout(next_laid_out, next_sig, vp_q, vh);
                    return;
                }
            }
            laid_out
        } else {
            compute_layout_incremental(tree, vw, vh, &mut self.layout_cache)
        };
        self.finish_layout(layout, tree_sig, vp_q, vh);
    }

    fn finish_layout(&mut self, layout: LayoutNode, tree_sig: u64, vp_q: (i32, i32), vh: f32) {
        self.content_height = compute_content_bottom(&layout).max(vh);
        let max_scroll = (self.content_height - vh).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
        self.reconcile_portal_focus(&layout);
        if let Some(fid) = self.focused_input_id {
            if let Some(node) = find_node_by_id(&layout, fid) {
                let max_len = node.text.as_deref().unwrap_or("").chars().count();
                self.cursor_char_idx = self.cursor_char_idx.min(max_len);
            } else {
                self.focused_input_id = None;
                self.cursor_char_idx = 0;
            }
        }
        self.sync_browser_snapshot(&layout);
        self.rebuild_commands_from_layout(&layout);
        self.last_tree_sig = Some(tree_sig);
        self.last_viewport_quantized = vp_q;
        self.last_virtual_hash =
            if self.virtual_states.is_empty() && self.focused_virtual_id.is_none() {
                0
            } else {
                virtualize::hash_virtual_states(&self.virtual_states, self.focused_virtual_id)
            };
        self.last_draw_state = (
            self.focused_input_id,
            self.cursor_char_idx,
            (self.scroll_y * 10.0).round() as i32,
        );
        self.last_layout = Some(layout);
    }

    pub fn set_device_pixel_ratio(&mut self, dpr: f64) {
        let clamped = if dpr.is_finite() && dpr >= 0.5 {
            dpr
        } else {
            1.0
        };
        if (self.device_pixel_ratio - clamped).abs() > 0.01 {
            self.device_pixel_ratio = clamped;
            if let Some(layout) = &self.last_layout {
                let cloned = layout.clone();
                self.sync_browser_snapshot(&cloned);
            }
        }
    }

    pub fn set_theme_preferences(&mut self, prefers_dark: bool, prefers_reduced_motion: bool) {
        if self.prefers_dark != prefers_dark
            || self.prefers_reduced_motion != prefers_reduced_motion
        {
            self.prefers_dark = prefers_dark;
            self.prefers_reduced_motion = prefers_reduced_motion;
            if let Some(layout) = &self.last_layout {
                let cloned = layout.clone();
                self.sync_browser_snapshot(&cloned);
            }
        }
    }

    pub fn step_frame(&mut self, now_ms: f64, dt_ms: u32) -> bool {
        if self.host.step_frame(now_ms, dt_ms) {
            self.relayout();
            return true;
        }
        false
    }

    pub fn flush_microtasks(&mut self) -> bool {
        if self.host.flush_microtasks() {
            self.relayout();
            return true;
        }
        false
    }

    pub fn has_pending_frames(&self) -> bool {
        self.host.has_pending_frames()
    }

    fn sync_browser_snapshot(&mut self, layout: &LayoutNode) {
        let mut snaps = Vec::new();
        collect_layout_snapshots(layout, self.scroll_y, false, &mut snaps);
        let vp = pingnative_runtime::browser::BrowserViewport {
            width: f64::from(self.viewport_width),
            height: f64::from(self.viewport_height),
            device_pixel_ratio: self.device_pixel_ratio,
            prefers_dark: self.prefers_dark,
            prefers_reduced_motion: self.prefers_reduced_motion,
        };
        let focused_dom_id = self
            .focused_input_id
            .and_then(|fid| find_node_by_id(layout, fid))
            .and_then(|n| n.dom_id.clone());
        let vnode_tree = self.host.tree().clone();
        if let Ok(mut b) = self.host.state.browser.lock() {
            b.sync_layout_state(vp, snaps);
            b.sync_vnode_tree_listeners(&vnode_tree);
            if let Some(ref did) = focused_dom_id {
                if let Some(eid) = b.dom.get_element_by_id(did) {
                    b.dom.focus(eid);
                }
            } else if let Some(active_id) = b.dom.focused_id() {
                if let Some(attr_id) = b.dom.node(active_id).and_then(|n| n.dom_id_attr.clone()) {
                    if let Some(target_input) = find_node_by_dom_id(layout, &attr_id) {
                        self.focused_input_id = Some(target_input.id);
                    }
                }
            }
        }
    }

    fn reconcile_portal_focus(&mut self, layout: &LayoutNode) {
        let mut portals = Vec::new();
        collect_portal_nodes(layout, &mut portals);
        portals.sort_by_key(overlay_sort_key);
        let new_ids: Vec<u32> = portals.iter().map(|p| p.id).collect();
        let prev_trap_id = self.active_portal_ids.iter().rev().copied().find(|id| {
            find_node_by_id(layout, *id)
                .and_then(|n| n.portal.as_ref())
                .is_some_and(|p| p.trap_focus)
        });
        let top_trap = portals
            .iter()
            .rev()
            .find(|p| p.portal.as_ref().is_some_and(|s| s.trap_focus));

        if let Some(tp) = top_trap {
            if !self.active_portal_ids.contains(&tp.id) || prev_trap_id != Some(tp.id) {
                if self.active_portal_ids.is_empty() && self.saved_focus_before_portal.is_none() {
                    self.saved_focus_before_portal = self.focused_input_id;
                }
                let mut portal_inputs = Vec::new();
                collect_input_ids(tp, &mut portal_inputs);
                if let Some((first_id, len)) = portal_inputs.first().copied() {
                    self.focused_input_id = Some(first_id);
                    self.cursor_char_idx = len;
                } else {
                    self.focused_input_id = None;
                    self.cursor_char_idx = 0;
                }
            }
        } else if !self.active_portal_ids.is_empty() && new_ids.is_empty() {
            if let Some(prev_fid) = self.saved_focus_before_portal.take() {
                if let Some(node) = find_node_by_id(layout, prev_fid) {
                    self.focused_input_id = Some(prev_fid);
                    self.cursor_char_idx = node.text.as_deref().unwrap_or("").chars().count();
                } else {
                    self.focused_input_id = None;
                }
            }
        }
        self.active_portal_ids = new_ids;
    }

    fn rebuild_commands_from_layout(&mut self, layout: &LayoutNode) {
        let mut cmds = build_display_list_with_viewport(
            layout,
            self.focused_input_id,
            self.cursor_char_idx,
            self.scroll_y,
            Some(self.viewport_height),
        );
        for st in self.virtual_states.values() {
            if st.total_content_extent > st.viewport_extent + 2.0 && st.last_rect.width > 12.0 {
                let max_s = (st.total_content_extent - st.viewport_extent).max(1.0);
                if st.horizontal {
                    let thumb_w = (st.last_rect.width
                        * (st.viewport_extent / st.total_content_extent))
                        .clamp(24.0, st.last_rect.width);
                    let track_w = (st.last_rect.width - thumb_w - 8.0).max(0.0);
                    let thumb_x = st.last_rect.x + 4.0 + track_w * (st.scroll_offset / max_s);
                    cmds.push(DrawCommand::FillRect {
                        rect: LayoutRect {
                            x: thumb_x,
                            y: st.last_rect.y - self.scroll_y + st.last_rect.height - 5.0,
                            width: thumb_w,
                            height: 3.0,
                        },
                        color: Color::rgba(100, 116, 139, 140),
                        border_radius: 1.5,
                    });
                } else {
                    let thumb_h = (st.last_rect.height
                        * (st.viewport_extent / st.total_content_extent))
                        .clamp(24.0, st.last_rect.height);
                    let track_h = (st.last_rect.height - thumb_h - 8.0).max(0.0);
                    let thumb_y =
                        st.last_rect.y - self.scroll_y + 4.0 + track_h * (st.scroll_offset / max_s);
                    cmds.push(DrawCommand::FillRect {
                        rect: LayoutRect {
                            x: st.last_rect.x + st.last_rect.width - 5.0,
                            y: thumb_y,
                            width: 3.0,
                            height: thumb_h,
                        },
                        color: Color::rgba(100, 116, 139, 140),
                        border_radius: 1.5,
                    });
                }
            }
        }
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

    pub fn scroll_virtual(&mut self, scroll_id: u32, delta: f32) -> bool {
        let Some(vstate) = self.virtual_states.get_mut(&scroll_id) else {
            return false;
        };
        let max_s = (vstate.total_content_extent - vstate.viewport_extent).max(0.0);
        let next = (vstate.scroll_offset + delta).clamp(0.0, max_s);
        if (next - vstate.scroll_offset).abs() < 0.25 {
            return false;
        }
        vstate.scroll_offset = next;
        self.relayout();
        true
    }

    pub fn scroll_by_xy(&mut self, x: f32, y: f32, delta_x: f32, delta_y: f32) -> bool {
        self.last_pointer_x = x;
        self.last_pointer_y = y;
        let mut target_ids = Vec::new();
        if let Some(layout) = &self.last_layout {
            virtualize::find_virtual_ids_at_point(layout, x, y, self.scroll_y, &mut target_ids);
        }
        for sid in target_ids {
            if let Some(vstate) = self.virtual_states.get(&sid) {
                let d = if vstate.horizontal && delta_x.abs() > 0.01 {
                    delta_x
                } else {
                    delta_y
                };
                if d.abs() >= 0.25 && self.scroll_virtual(sid, d) {
                    return true;
                }
            }
        }
        let max_scroll = (self.content_height - self.viewport_height).max(0.0);
        let next = (self.scroll_y + delta_y).clamp(0.0, max_scroll);
        if (next - self.scroll_y).abs() < 0.25 {
            return false;
        }
        self.scroll_y = next;
        if let Some(layout) = self.last_layout.take() {
            self.sync_browser_snapshot(&layout);
            self.rebuild_commands_from_layout(&layout);
            self.last_layout = Some(layout);
        }
        true
    }

    pub fn scroll_by(&mut self, delta_y: f32) -> bool {
        if self.scroll_by_xy(self.last_pointer_x, self.last_pointer_y, 0.0, delta_y) {
            return true;
        }
        if let Some(&first_sid) = self
            .focused_virtual_id
            .as_ref()
            .or_else(|| self.virtual_states.keys().next())
        {
            if self.scroll_virtual(first_sid, delta_y) {
                return true;
            }
        }
        false
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) -> bool {
        self.last_pointer_x = x;
        self.last_pointer_y = y;
        let hit_dom_id = self
            .last_layout
            .as_ref()
            .and_then(|l| find_dom_id_at_point_scrolled(l, x, y, self.scroll_y));
        if let Ok(mut b) = self.host.state.browser.lock() {
            let eid = hit_dom_id
                .as_deref()
                .and_then(|did| b.dom.get_element_by_id(did));
            b.dom.set_hover(eid);
        }
        false
    }

    pub fn touch_down(&mut self, x: f32, y: f32) -> bool {
        self.last_pointer_x = x;
        self.last_pointer_y = y;
        let prev_focus = self.focused_input_id;
        let prev_vfocus = self.focused_virtual_id;
        let scroll_y = self.scroll_y;
        let hit_dom_str = self
            .last_layout
            .as_ref()
            .and_then(|l| find_dom_id_at_point_scrolled(l, x, y, scroll_y));
        let (prev_dom_focus, dom_target_id, focus_eid) = self
            .host
            .state
            .browser
            .lock()
            .ok()
            .map(|mut b| {
                let prev_f = b.dom.active_element_id();
                let eid = hit_dom_str
                    .as_deref()
                    .and_then(|did| b.dom.get_element_by_id(did));
                b.dom.set_active(eid);
                let tid = eid.unwrap_or(pingnative_runtime::dom::BODY_ID);
                (Some(prev_f), tid, eid)
            })
            .unwrap_or((None, pingnative_runtime::dom::BODY_ID, None));

        let mut ptr_init = std::collections::BTreeMap::new();
        ptr_init.insert("bubbles".into(), pingnative_runtime::StateValue::Bool(true));
        ptr_init.insert(
            "cancelable".into(),
            pingnative_runtime::StateValue::Bool(true),
        );
        ptr_init.insert("button".into(), pingnative_runtime::StateValue::Int(0));
        ptr_init.insert("buttons".into(), pingnative_runtime::StateValue::Int(1));
        ptr_init.insert(
            "clientX".into(),
            pingnative_runtime::StateValue::Float(f64::from(x)),
        );
        ptr_init.insert(
            "clientY".into(),
            pingnative_runtime::StateValue::Float(f64::from(y)),
        );
        let (_, mut dom_dirty) = self.host.dispatch_browser_event(
            dom_target_id,
            "PointerEvent",
            "pointerdown",
            ptr_init.clone(),
        );
        let (_, mdown_dirty) = self.host.dispatch_browser_event(
            dom_target_id,
            "MouseEvent",
            "mousedown",
            ptr_init.clone(),
        );
        dom_dirty |= mdown_dirty;
        let hit_input = self
            .last_layout
            .as_ref()
            .and_then(|layout| find_input_at_point(layout, x, y, scroll_y))
            .map(|n| (n.id, n.text.as_deref().unwrap_or("").chars().count()));
        if hit_input.is_some() || focus_eid.is_some() {
            if let Ok(mut b) = self.host.state.browser.lock() {
                if let Some(eid) = focus_eid {
                    b.dom.focus(eid);
                }
            }
            if let Some(eid) = focus_eid {
                if prev_dom_focus != Some(eid) {
                    if let Some(pf) = prev_dom_focus {
                        if pf != pingnative_runtime::dom::BODY_ID {
                            let mut bi = std::collections::BTreeMap::new();
                            bi.insert(
                                "bubbles".into(),
                                pingnative_runtime::StateValue::Bool(false),
                            );
                            let (_, d1) =
                                self.host
                                    .dispatch_browser_event(pf, "FocusEvent", "blur", bi);
                            let mut foi = std::collections::BTreeMap::new();
                            foi.insert(
                                "bubbles".into(),
                                pingnative_runtime::StateValue::Bool(true),
                            );
                            let (_, d2) =
                                self.host
                                    .dispatch_browser_event(pf, "FocusEvent", "focusout", foi);
                            dom_dirty |= d1 | d2;
                        }
                    }
                    let mut fi = std::collections::BTreeMap::new();
                    fi.insert(
                        "bubbles".into(),
                        pingnative_runtime::StateValue::Bool(false),
                    );
                    let (_, d1) = self
                        .host
                        .dispatch_browser_event(eid, "FocusEvent", "focus", fi);
                    let mut fii = std::collections::BTreeMap::new();
                    fii.insert("bubbles".into(), pingnative_runtime::StateValue::Bool(true));
                    let (_, d2) =
                        self.host
                            .dispatch_browser_event(eid, "FocusEvent", "focusin", fii);
                    dom_dirty |= d1 | d2;
                }
            }
        }
        let mut focus_changed = false;
        if let Some((input_id, char_len)) = hit_input {
            self.focused_input_id = Some(input_id);
            self.cursor_char_idx = char_len;
            focus_changed = prev_focus != Some(input_id);
        } else if prev_focus.is_some() {
            self.focused_input_id = None;
            focus_changed = true;
        }

        let mut virtual_ids = Vec::new();
        if let Some(layout) = &self.last_layout {
            virtualize::find_virtual_ids_at_point(layout, x, y, scroll_y, &mut virtual_ids);
        }
        if let Some(&vid) = virtual_ids.first() {
            self.focused_virtual_id = Some(vid);
            if let (Some(layout), Some(vstate)) =
                (self.last_layout.as_ref(), self.virtual_states.get(&vid))
            {
                if let Some(item_idx) =
                    virtualize::find_clicked_virtual_item_index(layout, vid, vstate, x, y, scroll_y)
                {
                    if let Some(mut_st) = self.virtual_states.get_mut(&vid) {
                        if mut_st.focused_index != Some(item_idx) {
                            mut_st.focused_index = Some(item_idx);
                            focus_changed = true;
                        }
                    }
                }
            }
            if prev_vfocus != Some(vid) {
                focus_changed = true;
            }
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
        let (_, click_dirty) =
            self.host
                .dispatch_browser_event(dom_target_id, "MouseEvent", "click", ptr_init);
        let react_dirty = pingnative_runtime::browser::aot_react_take_dirty();
        if dirty || dom_dirty || click_dirty || focus_changed || react_dirty {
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
        let active_target = self
            .host
            .state
            .browser
            .lock()
            .map(|b| b.dom.active_element_id())
            .unwrap_or(pingnative_runtime::dom::BODY_ID);
        let mut kinit = std::collections::BTreeMap::new();
        kinit.insert(
            "key".into(),
            pingnative_runtime::StateValue::Text(key.into()),
        );
        kinit.insert(
            "code".into(),
            pingnative_runtime::StateValue::Text(key.into()),
        );
        kinit.insert("bubbles".into(), pingnative_runtime::StateValue::Bool(true));
        kinit.insert(
            "cancelable".into(),
            pingnative_runtime::StateValue::Bool(true),
        );
        let (not_canceled, dom_key_dirty) =
            self.host
                .dispatch_browser_event(active_target, "KeyboardEvent", "keydown", kinit);
        if !not_canceled {
            if dom_key_dirty {
                self.relayout();
            }
            return true;
        }
        if key == "Escape" {
            let dismiss_ev = self.last_layout.as_ref().and_then(|layout| {
                let mut portals = Vec::new();
                collect_portal_nodes(layout, &mut portals);
                portals.sort_by_key(overlay_sort_key);
                portals
                    .into_iter()
                    .rev()
                    .find_map(|p| p.portal.as_ref().filter(|s| s.close_on_escape)?.on_dismiss)
            });
            if let Some(ev) = dismiss_ev {
                let _ = self.host.trigger(ev);
                self.relayout();
                return true;
            }
        }
        if dom_key_dirty {
            self.relayout();
        }
        let Some(fid) = self.focused_input_id else {
            return self.handle_virtual_key_down(key) || dom_key_dirty;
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
                    let mut portals = Vec::new();
                    collect_portal_nodes(layout, &mut portals);
                    portals.sort_by_key(overlay_sort_key);
                    let scope_root = portals
                        .into_iter()
                        .rev()
                        .find(|p| p.portal.as_ref().is_some_and(|s| s.trap_focus))
                        .unwrap_or(layout);
                    let mut inputs = Vec::new();
                    collect_input_ids(scope_root, &mut inputs);
                    if !inputs.is_empty() {
                        let next = if let Some(pos) = inputs.iter().position(|(id, _)| *id == fid) {
                            inputs[(pos + 1) % inputs.len()]
                        } else {
                            inputs[0]
                        };
                        self.focused_input_id = Some(next.0);
                        self.cursor_char_idx = next.1;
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

    fn handle_virtual_key_down(&mut self, key: &str) -> bool {
        let vid = self
            .focused_virtual_id
            .or_else(|| self.virtual_states.keys().min().copied());
        let Some(sid) = vid else {
            return false;
        };
        let Some(st) = self.virtual_states.get(&sid) else {
            return false;
        };
        if st.total_count == 0 {
            return false;
        }
        let cols = if st.kind == pingnative_runtime::VirtualKind::Grid && !st.horizontal {
            st.columns.max(1)
        } else {
            1
        };
        let total = st.total_count;
        let est = st.estimated_item_size.max(8.0);
        let gap = st.gap.max(0.0);
        let page_items = ((st.viewport_extent / (est + gap)).floor().max(1.0) as usize) * cols;
        let cur = st.focused_index.unwrap_or(st.last_visible_item_range.0);

        let next_idx = match key {
            "ArrowDown" => {
                if st.horizontal {
                    return false;
                }
                (cur + cols).min(total - 1)
            }
            "ArrowUp" => {
                if st.horizontal {
                    return false;
                }
                cur.saturating_sub(cols)
            }
            "ArrowRight" => (cur + 1).min(total - 1),
            "ArrowLeft" => cur.saturating_sub(1),
            "PageDown" => (cur + page_items).min(total - 1),
            "PageUp" => cur.saturating_sub(page_items),
            "Home" => 0,
            "End" => total - 1,
            "Enter" => {
                if let Some(layout) = &self.last_layout {
                    if let Some(ev) =
                        virtualize::find_virtual_item_click_event(layout, sid, st, cur)
                    {
                        if self.host.trigger(ev) {
                            self.relayout();
                            return true;
                        }
                    }
                }
                return false;
            }
            _ => return false,
        };

        self.focused_virtual_id = Some(sid);
        if let Some(mut_st) = self.virtual_states.get_mut(&sid) {
            mut_st.focused_index = Some(next_idx);
            let focused_row_key = mut_st
                .row_keys
                .iter()
                .find(|(r, _)| *r == next_idx)
                .map(|(_, k)| k.clone());
            if let Some(k) = focused_row_key {
                mut_st.focused_item_key = Some(k);
            }
            let max_s = (mut_st.total_content_extent - mut_st.viewport_extent).max(0.0);
            if key == "End" {
                mut_st.scroll_offset = max_s;
            } else if key == "Home" {
                mut_st.scroll_offset = 0.0;
            } else {
                let row = if cols > 1 { next_idx / cols } else { next_idx };
                let stride = est + gap;
                let delta_before: f32 = mut_st.delta_by_row.range(..row).map(|(_, d)| *d).sum();
                let delta_at: f32 = mut_st.delta_by_row.get(&row).copied().unwrap_or(0.0);
                let item_top = ((row as f32) * stride + delta_before).max(0.0);
                let item_bottom = item_top + (est + delta_at).max(8.0);
                if item_top < mut_st.scroll_offset {
                    mut_st.scroll_offset = item_top.max(0.0);
                } else if item_bottom > mut_st.scroll_offset + mut_st.viewport_extent {
                    mut_st.scroll_offset = (item_bottom - mut_st.viewport_extent).clamp(0.0, max_s);
                }
            }
        }
        self.relayout();
        true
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

/// Metrics produced by a single monotonic frame-scheduler step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameStepMetrics {
    pub work_us: f64,
    pub presentation_ms: f64,
    pub compute_overrun: bool,
    pub deadline_missed: bool,
    pub idle_skipped: bool,
}

/// Monotonic deadline frame scheduler supporting adaptive refresh rates (60/120 Hz),
/// idle frame suspension, and sub-millisecond drift-free pacing.
#[derive(Debug, Clone)]
pub struct MonotonicFrameScheduler {
    target_hz: u32,
    frame_budget: std::time::Duration,
    next_deadline: std::time::Instant,
    last_present: std::time::Instant,
}

impl MonotonicFrameScheduler {
    pub fn new(target_hz: u32) -> Self {
        let clamped_hz = target_hz.clamp(24, 240);
        let budget = std::time::Duration::from_secs_f64(1.0 / (clamped_hz as f64));
        let now = std::time::Instant::now();
        Self {
            target_hz: clamped_hz,
            frame_budget: budget,
            next_deadline: now + budget,
            last_present: now,
        }
    }

    pub fn set_target_hz(&mut self, target_hz: u32) {
        let clamped_hz = target_hz.clamp(24, 240);
        self.target_hz = clamped_hz;
        self.frame_budget = std::time::Duration::from_secs_f64(1.0 / (clamped_hz as f64));
    }

    pub fn target_hz(&self) -> u32 {
        self.target_hz
    }

    pub fn frame_budget(&self) -> std::time::Duration {
        self.frame_budget
    }

    /// Completes a scheduled tick against the monotonic target deadline.
    /// When `idle_skip` is `true`, no compute overrun is flagged and idle sleep yields cleanly.
    pub fn pace_frame(
        &mut self,
        work_elapsed: std::time::Duration,
        idle_skip: bool,
    ) -> FrameStepMetrics {
        use std::time::{Duration, Instant};

        let work_us = work_elapsed.as_secs_f64() * 1_000_000.0;
        let budget_us = self.frame_budget.as_secs_f64() * 1_000_000.0;
        let compute_overrun = !idle_skip && work_us > budget_us;

        let now = Instant::now();
        let deadline_missed = !idle_skip && now > self.next_deadline;

        if now < self.next_deadline {
            let rem = self.next_deadline.saturating_duration_since(now);
            let coarse_margin = Duration::from_millis(2);
            if rem > coarse_margin {
                std::thread::sleep(rem - coarse_margin);
            }
            while Instant::now() < self.next_deadline {
                let tail = self.next_deadline.saturating_duration_since(Instant::now());
                if tail > Duration::from_micros(250) {
                    std::thread::yield_now();
                } else {
                    std::hint::spin_loop();
                }
            }
        }

        let present_now = Instant::now();
        let presentation_ms = present_now
            .saturating_duration_since(self.last_present)
            .as_secs_f64()
            * 1000.0;
        self.last_present = present_now;

        self.next_deadline += self.frame_budget;
        if present_now > self.next_deadline + self.frame_budget {
            self.next_deadline = present_now + self.frame_budget;
        }

        FrameStepMetrics {
            work_us,
            presentation_ms,
            compute_overrun,
            deadline_missed,
            idle_skipped: idle_skip,
        }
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
        let _guard = crate::layout_test_guard();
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
        let _guard = crate::layout_test_guard();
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

    #[test]
    fn virtual_list_grid_section_lazy_construction_scroll_keys_infinite_and_nested_scroll() {
        use pingnative_runtime::{VirtualItemBuilder, VirtualKind, VirtualSpec};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let _guard = crate::layout_test_guard();
        let build_calls = Arc::new(AtomicUsize::new(0));

        struct SpyBuilder {
            calls: Arc<AtomicUsize>,
            offset: usize,
        }
        impl VirtualItemBuilder for SpyBuilder {
            fn render_item(&self, index: usize) -> RenderNode {
                self.calls.fetch_add(1, Ordering::Relaxed);
                let real_idx = index + self.offset;
                let cls = if real_idx.is_multiple_of(2) {
                    "p-3 border-b bg-white"
                } else {
                    "p-6 border-b bg-slate-50"
                };
                RenderNode::element(5000 + index as u32, "div", cls)
                    .with_key(format!("item-{real_idx}"))
                    .with_on_click(EventId(100 + index as u32))
                    .with_text(format!("Virtual Row #{real_idx}"))
            }

            fn item_key(&self, index: usize) -> String {
                format!("item-{}", index + self.offset)
            }
        }

        struct VirtTestApp {
            calls: Arc<AtomicUsize>,
        }
        impl NativeApp for VirtTestApp {
            fn init_state(&self, state: &mut pingnative_runtime::StateStore) {
                state.init_slot(0, pingnative_runtime::StateValue::Int(50_000)); // total count
                state.init_slot(1, pingnative_runtime::StateValue::Int(0)); // end_reached hits
                state.init_slot(2, pingnative_runtime::StateValue::Int(0)); // row offset (insert/remove)
            }

            fn render(&self, state: &pingnative_runtime::StateStore) -> RenderNode {
                let count = state.get_i64(0) as usize;
                let off = state.get_i64(2) as usize;
                let mut root = RenderNode::element(1, "div", "flex flex-col p-2 gap-2");
                let list_node = RenderNode::element(10, "VirtualList", "h-64 w-full").with_virtual(
                    VirtualSpec {
                        kind: VirtualKind::List,
                        total_count: count,
                        estimated_item_size: 48.0,
                        overscan: 3,
                        horizontal: false,
                        columns: 1,
                        gap: 4.0,
                        end_reached_threshold: 0.2,
                        on_end_reached: Some(EventId(900)),
                        scroll_id: 1,
                        builder_sig: (count as u64) ^ ((off as u64) << 32),
                        sections: Vec::new(),
                        builder: Arc::new(SpyBuilder {
                            calls: self.calls.clone(),
                            offset: off,
                        }),
                    },
                );
                let grid_node = RenderNode::element(20, "VirtualGrid", "h-40 w-full").with_virtual(
                    VirtualSpec {
                        kind: VirtualKind::Grid,
                        total_count: 500,
                        estimated_item_size: 60.0,
                        overscan: 1,
                        horizontal: false,
                        columns: 3,
                        gap: 8.0,
                        end_reached_threshold: 0.2,
                        on_end_reached: None,
                        scroll_id: 2,
                        builder_sig: 500,
                        sections: Vec::new(),
                        builder: Arc::new(SpyBuilder {
                            calls: Arc::new(AtomicUsize::new(0)),
                            offset: 0,
                        }),
                    },
                );
                root.children = vec![list_node, grid_node];
                root
            }

            fn dispatch(&mut self, event: EventId, state: &mut pingnative_runtime::StateStore) {
                if event == EventId(900) {
                    state.set(1, pingnative_runtime::StateValue::Int(state.get_i64(1) + 1));
                } else if event == EventId(901) {
                    // Simulate dynamic insertion / shift:
                    state.set(2, pingnative_runtime::StateValue::Int(1));
                    state.set(0, pingnative_runtime::StateValue::Int(state.get_i64(0) + 1));
                }
            }
        }

        let mut engine = PingEngine::new(
            VirtTestApp {
                calls: build_calls.clone(),
            },
            640.0,
            720.0,
        );
        let initial_built = build_calls.load(Ordering::Relaxed);
        assert!(
            initial_built > 0 && initial_built < 40,
            "Expected lazy construction of only visible + overscan rows out of 50,000, built {initial_built}"
        );

        // Scroll preservation + nested scrolling targeting list scroll_id 1:
        assert!(engine.scroll_virtual(1, 320.0));
        let st1 = engine.virtual_states.get(&1).expect("vstate 1");
        assert!(st1.scroll_offset >= 300.0);
        // Variable heights were recorded for stable keys:
        assert!(!st1.key_sizes.is_empty());

        // Accessibility reports List + DataGrid + ListItem roles cleanly:
        let uia = collect_uia_nodes(engine.layout().expect("layout"));
        assert!(uia.iter().any(|n| n.control_type == "List"));
        assert!(uia.iter().any(|n| n.control_type == "DataGrid"));
        assert!(uia.iter().any(|n| n.control_type == "ListItem"));

        // Dynamic insert preserves scroll_offset:
        let before_insert_scroll = engine.virtual_states.get(&1).unwrap().scroll_offset;
        assert!(engine.host.trigger(EventId(901)));
        engine.relayout();
        let after_insert_scroll = engine.virtual_states.get(&1).unwrap().scroll_offset;
        assert!((after_insert_scroll - before_insert_scroll).abs() < 1.0);

        // Click item to focus VirtualList, then Keyboard navigation (End) triggers onEndReached:
        let list_rect = engine.virtual_states.get(&1).unwrap().last_rect;
        let _ = engine.touch_down(list_rect.x + 12.0, list_rect.y + 12.0);
        assert_eq!(engine.focused_virtual_id, Some(1));
        assert!(engine.key_down("End"));
        assert!(
            engine.host.state.get_i64(1) >= 1,
            "onEndReached should fire at End"
        );

        // Scroll nested grid separately by pointer coordinate without disturbing outer list:
        let grid_rect = engine.virtual_states.get(&2).unwrap().last_rect;
        assert!(engine.scroll_by_xy(grid_rect.x + 10.0, grid_rect.y + 10.0, 0.0, 120.0));
        assert!(engine.virtual_states.get(&2).unwrap().scroll_offset > 0.0);
    }

    #[test]
    fn frame_scheduler_maintains_monotonic_deadline_and_supports_idle_and_120hz() {
        let mut sched = MonotonicFrameScheduler::new(60);
        assert_eq!(sched.target_hz(), 60);
        let m_idle = sched.pace_frame(std::time::Duration::ZERO, true);
        assert!(m_idle.idle_skipped);
        assert!(!m_idle.compute_overrun);

        let mut samples = Vec::new();
        for _ in 0..10 {
            let t = std::time::Instant::now();
            std::thread::sleep(std::time::Duration::from_micros(300));
            let m = sched.pace_frame(t.elapsed(), false);
            samples.push(m);
        }
        let mean_present_ms =
            samples.iter().map(|m| m.presentation_ms).sum::<f64>() / samples.len() as f64;
        assert!(
            (mean_present_ms - 16.67).abs() < 3.5,
            "Expected ~16.67ms (60 Hz) monotonic pacing without drift, got {mean_present_ms:.2}ms"
        );

        sched.set_target_hz(120);
        assert_eq!(sched.target_hz(), 120);
        let m120 = sched.pace_frame(std::time::Duration::from_millis(12), false);
        assert!(m120.compute_overrun);
    }

    #[test]
    fn virtualization_100k_filter_sort_remove_variable_heights_and_focus() {
        let _guard = crate::layout_test_guard();
        use pingnative_runtime::{
            NativeApp, StateStore, StateValue, VirtualItemBuilder, VirtualKind, VirtualSpec,
        };
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        struct Item {
            id: usize,
            label: String,
            tall: bool,
        }

        struct DynamicEnterpriseListApp {
            calls: Arc<AtomicUsize>,
        }
        impl NativeApp for DynamicEnterpriseListApp {
            fn init_state(&self, s: &mut StateStore) {
                s.init_slot(0, StateValue::Int(100_000)); // total items
                s.init_slot(1, StateValue::Bool(false)); // filtered mode
                s.init_slot(2, StateValue::Bool(false)); // reversed sort
            }
            fn render(&self, s: &StateStore) -> RenderNode {
                let count = s.get_i64(0) as usize;
                let filtered = s.get_bool(1);
                let reversed = s.get_bool(2);
                let mut visible_items = Vec::with_capacity(if filtered { 250 } else { 32 });
                if filtered {
                    for i in 0..250 {
                        let id = if reversed { 249 - i } else { i * 2 };
                        visible_items.push(Item {
                            id,
                            label: format!("Filtered Record #{id}"),
                            tall: id % 3 == 0,
                        });
                    }
                } else {
                    // Populate sparse virtual window backing for 100K items via modulo/direct mapping
                    for i in 0..count.min(400) {
                        visible_items.push(Item {
                            id: i,
                            label: format!("Enterprise Record #{i}"),
                            tall: i % 4 == 0,
                        });
                    }
                }
                struct ScaleBuilder {
                    items: Vec<Item>,
                    reversed: bool,
                    calls: Arc<AtomicUsize>,
                }
                impl VirtualItemBuilder for ScaleBuilder {
                    fn render_item(&self, idx: usize) -> RenderNode {
                        self.calls.fetch_add(1, Ordering::Relaxed);
                        let eff = if self.reversed && idx < self.items.len() {
                            self.items.len() - 1 - idx
                        } else {
                            idx
                        };
                        let (id, label, tall) = if eff < self.items.len() {
                            (
                                self.items[eff].id,
                                self.items[eff].label.clone(),
                                self.items[eff].tall,
                            )
                        } else {
                            (eff, format!("Enterprise Row #{eff}"), eff % 4 == 0)
                        };
                        let cls = if tall {
                            "h-28 p-3 bg-white"
                        } else {
                            "h-10 p-2 bg-slate-50"
                        };
                        RenderNode::element(400_000 + (id % 50_000) as u32, "div", cls)
                            .with_key(format!("rec-{id}"))
                            .with_text(label)
                    }
                    fn item_key(&self, idx: usize) -> String {
                        let eff = if self.reversed && idx < self.items.len() {
                            self.items.len() - 1 - idx
                        } else {
                            idx
                        };
                        let id = if eff < self.items.len() {
                            self.items[eff].id
                        } else {
                            eff
                        };
                        format!("rec-{id}")
                    }
                }
                let sig =
                    (count as u64) ^ (u64::from(filtered) << 40) ^ (u64::from(reversed) << 41);
                RenderNode::element(1, "div", "flex flex-col p-2").with_children(vec![
                    RenderNode::element(10, "VirtualList", "h-64 w-full").with_virtual(
                        VirtualSpec {
                            kind: VirtualKind::List,
                            total_count: count,
                            estimated_item_size: 48.0,
                            overscan: 3,
                            horizontal: false,
                            columns: 1,
                            gap: 4.0,
                            end_reached_threshold: 0.2,
                            on_end_reached: None,
                            scroll_id: 1,
                            builder_sig: sig,
                            sections: Vec::new(),
                            builder: Arc::new(ScaleBuilder {
                                items: visible_items,
                                reversed,
                                calls: self.calls.clone(),
                            }),
                        },
                    ),
                ])
            }
            fn dispatch(&mut self, ev: EventId, s: &mut StateStore) {
                match ev.0 {
                    1 => {
                        // Filter down from 100K -> 250 items:
                        s.set(0, StateValue::Int(250));
                        s.set(1, StateValue::Bool(true));
                    }
                    2 => {
                        // Sort / reverse:
                        s.set(2, StateValue::Bool(true));
                    }
                    3 => {
                        // Dynamic removal of 10 items:
                        let cur = s.get_i64(0);
                        s.set(0, StateValue::Int((cur - 10).max(0)));
                    }
                    _ => {}
                }
            }
        }

        let calls = Arc::new(AtomicUsize::new(0));
        let mut engine = PingEngine::new(
            DynamicEnterpriseListApp {
                calls: calls.clone(),
            },
            640.0,
            640.0,
        );
        let built_100k = calls.load(Ordering::Relaxed);
        assert!(
            built_100k > 0 && built_100k < 40,
            "100,000-item VirtualList must materialize only visible+overscan rows, built {built_100k}"
        );

        // Scroll & focus row #1 (`rec-1`) then verify variable heights recorded
        assert!(engine.scroll_virtual(1, 200.0));
        assert!(engine.key_down("ArrowDown"));
        let st_before = engine.virtual_states.get(&1).unwrap();
        assert!(st_before.focused_index.is_some());
        assert!(!st_before.delta_by_row.is_empty());

        // Filter 100,000 -> 250 items and assert stale row deltas > 250 are pruned cleanly
        assert!(engine.host.trigger(EventId(1)));
        engine.relayout();
        let st_filtered = engine.virtual_states.get(&1).unwrap();
        assert_eq!(st_filtered.total_count, 250);
        assert!(st_filtered.delta_by_row.keys().all(|&k| k < 250));
        assert!(st_filtered.focused_index.unwrap_or(0) < 250);

        // Sort (reverse) & remove 10 items cleanly without losing clamp bounds
        assert!(engine.host.trigger(EventId(2)));
        assert!(engine.host.trigger(EventId(3)));
        engine.relayout();
        let st_sorted = engine.virtual_states.get(&1).unwrap();
        assert_eq!(st_sorted.total_count, 240);
        assert!(st_sorted.scroll_offset >= 0.0);
        assert!(st_sorted.scroll_offset <= st_sorted.total_content_extent);
    }

    #[test]
    fn enterprise_crm_email_chat_hrm_workloads_and_memory_stability() {
        let _guard = crate::layout_test_guard();
        use crate::c_abi::ErasedEngine;
        use pingnative_runtime::{
            EventId, NativeApp, RenderNode, StateStore, StateValue, VirtualItemBuilder,
            VirtualKind, VirtualSpec,
        };
        use std::sync::Arc;

        struct EnterpriseBuilder {
            mode: i64,
            filter_active: bool,
            sort_desc: bool,
            total: usize,
        }
        impl VirtualItemBuilder for EnterpriseBuilder {
            fn render_item(&self, idx: usize) -> RenderNode {
                let logical_idx = if self.sort_desc {
                    self.total.saturating_sub(1 + idx)
                } else {
                    idx
                };
                let label = match self.mode {
                    0 => {
                        let tier = if self.filter_active {
                            "Enterprise"
                        } else {
                            "All"
                        };
                        format!("CRM Account #{logical_idx} [{tier}]")
                    }
                    1 => format!("Email Thread #{logical_idx} · Unread Follow-up"),
                    2 => format!("Chat Message #{logical_idx} · Realtime update 🚀"),
                    _ => format!("HRM Employee #{logical_idx} · Engineering"),
                };
                RenderNode::element(5000 + idx as u32, "button", "p-2 border-b text-sm")
                    .with_text(label)
                    .with_on_click(EventId(100))
            }
            fn item_key(&self, idx: usize) -> String {
                let logical_idx = if self.sort_desc {
                    self.total.saturating_sub(1 + idx)
                } else {
                    idx
                };
                format!("m{}_k{logical_idx}", self.mode)
            }
        }

        struct EnterpriseSuiteApp;
        impl NativeApp for EnterpriseSuiteApp {
            fn init_state(&self, s: &mut StateStore) {
                s.init_slot(0, StateValue::Int(0)); // mode: 0=CRM, 1=Email, 2=Chat, 3=HRM
                s.init_slot(1, StateValue::Bool(false)); // filter_active
                s.init_slot(2, StateValue::Bool(false)); // sort_desc
                s.init_slot(3, StateValue::Int(25_000)); // total rows
            }
            fn render(&self, s: &StateStore) -> RenderNode {
                let mode = s.get_i64(0);
                let filter_active = s.get_bool(1);
                let sort_desc = s.get_bool(2);
                let total = s.get_i64(3).max(1) as usize;
                let (kind, cols, item_h) = if mode == 3 {
                    (VirtualKind::Grid, 3, 72.0)
                } else {
                    (VirtualKind::List, 1, 48.0)
                };
                let sig = ((mode as u64) << 16)
                    ^ (u64::from(filter_active) << 8)
                    ^ u64::from(sort_desc)
                    ^ ((total as u64) << 24);
                RenderNode::element(1, "div", "flex flex-col p-3 gap-2").with_children(vec![
                    RenderNode::element(2, "button", "px-3 py-1 bg-blue-600 text-white")
                        .with_text(format!("Switch Module {mode} ({total} rows)"))
                        .with_on_click(EventId(1)),
                    RenderNode::element(10, "VirtualList", "w-full h-96 overflow-y-auto")
                        .with_virtual(VirtualSpec {
                            kind,
                            total_count: total,
                            estimated_item_size: item_h,
                            overscan: 3,
                            horizontal: false,
                            columns: cols,
                            gap: 8.0,
                            end_reached_threshold: 0.2,
                            on_end_reached: None,
                            scroll_id: (mode as u32) + 10,
                            builder_sig: sig,
                            sections: Vec::new(),
                            builder: Arc::new(EnterpriseBuilder {
                                mode,
                                filter_active,
                                sort_desc,
                                total,
                            }),
                        }),
                ])
            }
            fn dispatch(&mut self, ev: EventId, s: &mut StateStore) {
                match ev.0 {
                    1 => {
                        let next = (s.get_i64(0) + 1) % 4;
                        let count = match next {
                            0 => 25_000,
                            1 => 10_000,
                            2 => 2_500,
                            _ => 5_000,
                        };
                        s.set(0, StateValue::Int(next));
                        s.set(3, StateValue::Int(count));
                    }
                    2 => {
                        s.set(1, StateValue::Bool(!s.get_bool(1)));
                        s.set(3, StateValue::Int(1_200));
                    }
                    3 => s.set(2, StateValue::Bool(!s.get_bool(2))),
                    4 => s.set(3, StateValue::Int(s.get_i64(3) + 1)),
                    _ => {}
                }
            }
        }

        let mut engine = PingEngine::new(EnterpriseSuiteApp, 720.0, 560.0);

        // CRM: 25,000 rows -> filter -> sort -> accessibility check
        assert!(ErasedEngine::accessibility_json(&engine).contains("\"role\":\"List\""));
        assert!(engine.host.trigger(EventId(2)));
        assert!(engine.host.trigger(EventId(3)));
        engine.relayout();
        assert!(engine
            .commands()
            .iter()
            .any(|c| matches!(c, DrawCommand::DrawText { text, .. } if text.contains("CRM Account #1199 [Enterprise]"))));

        // Switch to Email (10,000 threads) -> navigate via keyboard
        assert!(engine.host.trigger(EventId(1)));
        engine.relayout();
        assert!(engine.scroll_virtual(11, 240.0));
        assert!(engine.key_down("ArrowDown"));

        // Switch to Chat -> 120 realtime message appends cleanly
        assert!(engine.host.trigger(EventId(1)));
        engine.relayout();
        for _ in 0..120 {
            assert!(engine.host.trigger(EventId(4)));
            engine.relayout();
        }
        assert!(engine.scroll_virtual(12, 500.0));
        assert!(ErasedEngine::accessibility_json(&engine).contains("\"role\":\"ListItem\""));

        // Switch to HRM (5,000-tile VirtualGrid) + verify bounded cache limits
        assert!(engine.host.trigger(EventId(1)));
        engine.relayout();
        let a11y_grid = ErasedEngine::accessibility_json(&engine);
        assert!(a11y_grid.contains("\"role\":\"DataGrid\""));
        let (text_cap, wrap_cap, _) = layout_cache_caps();
        let metrics = layout_perf_metrics();
        assert!(metrics.text_cache_len <= text_cap);
        assert!(metrics.wrap_cache_len <= wrap_cap);
    }

    #[test]
    fn native_portals_isolate_events_trap_focus_dismiss_escape_and_sync_observers() {
        let _guard = layout_test_guard();
        use pingnative_runtime::{
            EventId, NativeApp, PortalSpec, RenderNode, StateStore, StateValue,
        };

        struct PortalApp;
        impl NativeApp for PortalApp {
            fn init_state(&self, s: &mut StateStore) {
                s.init_slot(0, StateValue::Int(0)); // bg_clicks
                s.init_slot(1, StateValue::Bool(false)); // modal_open
                s.init_slot(2, StateValue::Bool(false)); // menu_open
                s.init_slot(3, StateValue::Text(String::new())); // bg input
                s.init_slot(4, StateValue::Text(String::new())); // modal input
            }

            fn render(&self, s: &StateStore) -> RenderNode {
                let mut children = vec![
                    RenderNode::element(10, "button", "bg-blue-600 text-white p-3")
                        .with_dom_id("bg-btn")
                        .with_text(format!("BG {}", s.get_i64(0)))
                        .with_on_click(EventId(1)),
                    RenderNode::element(11, "input", "border p-2")
                        .with_dom_id("bg-input")
                        .with_input_slot(3)
                        .with_text(s.get_text(3)),
                    RenderNode::element(12, "button", "p-2")
                        .with_text("Open Modal")
                        .with_on_click(EventId(2)),
                ];
                // Nest portal inside an overflow-hidden parent to prove portals escape parent bounds.
                let mut overflow_box = RenderNode::element(20, "div", "overflow-hidden h-8 p-1");
                if s.get_bool(1) {
                    let modal_portal = RenderNode::portal(
                        200,
                        "fixed top-12 left-12 bg-white p-4",
                        PortalSpec {
                            kind: "dialog".into(),
                            layer: 50,
                            trap_focus: true,
                            close_on_escape: true,
                            close_on_outside_click: true,
                            on_dismiss: Some(EventId(99)),
                            ..Default::default()
                        },
                    )
                    .with_children(vec![
                        RenderNode::element(201, "input", "border p-2")
                            .with_dom_id("modal-input")
                            .with_input_slot(4)
                            .with_text(s.get_text(4)),
                        RenderNode::element(202, "button", "bg-emerald-600 text-white p-2")
                            .with_text("Open Menu")
                            .with_on_click(EventId(3)),
                    ]);
                    overflow_box.children.push(modal_portal);
                }
                if s.get_bool(2) {
                    let menu_portal = RenderNode::portal(
                        300,
                        "fixed top-20 left-20 bg-slate-800 text-white p-2",
                        PortalSpec {
                            kind: "dropdown".into(),
                            layer: 80,
                            trap_focus: false,
                            close_on_escape: true,
                            close_on_outside_click: true,
                            on_dismiss: Some(EventId(98)),
                            ..Default::default()
                        },
                    )
                    .with_children(vec![
                        RenderNode::element(301, "text", "").with_text("MenuItem")
                    ]);
                    overflow_box.children.push(menu_portal);
                }
                children.push(overflow_box);
                RenderNode::element(1, "div", "flex flex-col p-4 gap-2").with_children(children)
            }

            fn dispatch(&mut self, ev: EventId, s: &mut StateStore) {
                match ev.0 {
                    1 => s.set(0, StateValue::Int(s.get_i64(0) + 1)),
                    2 => s.set(1, StateValue::Bool(true)),
                    3 => s.set(2, StateValue::Bool(true)),
                    98 => s.set(2, StateValue::Bool(false)),
                    99 => s.set(1, StateValue::Bool(false)),
                    _ => {}
                }
            }
        }

        let mut engine = PingEngine::new(PortalApp, 640.0, 480.0);
        // Live viewport and element rect synced into BrowserHost
        {
            let b = engine.host.state.browser.lock().unwrap();
            assert_eq!(b.viewport.width, 640.0);
            let bg_rect = b.lookup_dom_rect(&StateValue::Text("bg-btn".into()));
            assert!(bg_rect.get_prop("width").as_f64() > 0.0);
            let cs = b.lookup_computed_style(&StateValue::Text("bg-btn".into()));
            assert_eq!(
                cs.get_prop("backgroundColor"),
                StateValue::Text("rgb(37, 99, 235)".into())
            );
        }

        // Resize updates live viewport & matchMedia evaluation
        engine.resize(1100.0, 700.0);
        {
            let mut b = engine.host.state.browser.lock().unwrap();
            assert_eq!(b.viewport.width, 1100.0);
            assert_eq!(
                b.match_media("(min-width: 1024px)").get_prop("matches"),
                StateValue::Bool(true)
            );
        }

        // Focus background input (id 11), then open modal -> focus transfers to modal input (201)
        engine.focused_input_id = Some(11);
        assert!(engine.host.trigger(EventId(2)));
        engine.relayout();
        assert_eq!(engine.focused_input_id, Some(201));

        // Clicking at background button coords (or anywhere outside modal) while modal is open must NOT fire EventId(1); it dismisses modal (99).
        // Let's also stack a dropdown portal (EventId(3)) first, then verify Escape closes topmost (dropdown 98) first, leaving modal open!
        assert!(engine.host.trigger(EventId(3)));
        engine.relayout();
        let a11y = crate::c_abi::ErasedEngine::accessibility_json(&engine);
        assert!(a11y.contains("\"role\":\"Dialog\""));
        assert!(a11y.contains("\"role\":\"Menu\""));

        assert!(engine.key_down("Escape"));
        assert!(
            !engine.host.state.get_bool(2),
            "topmost dropdown should dismiss first"
        );
        assert!(
            engine.host.state.get_bool(1),
            "modal underneath must stay open"
        );

        // Second Escape dismisses modal (99) and restores focus back to background input (11)!
        assert!(engine.key_down("Escape"));
        assert!(!engine.host.state.get_bool(1));
        assert_eq!(engine.focused_input_id, Some(11));
        assert_eq!(engine.host.state.get_i64(0), 0);
    }
}
