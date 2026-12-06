//! Lightweight zero-dependency SVG parser for PingRenderer vector drawing.

use pingnative_css::{parse_color, Color};

use crate::layout::LayoutRect;

#[derive(Debug, Clone, PartialEq)]
pub enum SvgPrimitive {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rx: f32,
        fill: Option<Color>,
        stroke: Option<Color>,
        stroke_width: f32,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        fill: Option<Color>,
        stroke: Option<Color>,
        stroke_width: f32,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke: Color,
        stroke_width: f32,
    },
    Polyline {
        points: Vec<(f32, f32)>,
        closed: bool,
        fill: Option<Color>,
        stroke: Option<Color>,
        stroke_width: f32,
    },
}

pub fn parse_svg_primitives(markup: &str, target: LayoutRect) -> Vec<SvgPrimitive> {
    let mut view_x = 0.0f32;
    let mut view_y = 0.0f32;
    let mut view_w = 24.0f32;
    let mut view_h = 24.0f32;

    if let Some(svg_tag_start) = markup.find("<svg") {
        if let Some(rel_end) = markup[svg_tag_start..].find('>') {
            let tag = &markup[svg_tag_start..svg_tag_start + rel_end];
            if let Some(vb) = extract_attr(tag, "viewBox") {
                let nums: Vec<f32> = vb
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse::<f32>().ok())
                    .collect();
                if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                    view_x = nums[0];
                    view_y = nums[1];
                    view_w = nums[2];
                    view_h = nums[3];
                }
            }
        }
    }

    let scale_x = target.width / view_w.max(1.0);
    let scale_y = target.height / view_h.max(1.0);
    let uniform = scale_x.min(scale_y);
    let tx = |x: f32| target.x + (x - view_x) * scale_x;
    let ty = |y: f32| target.y + (y - view_y) * scale_y;

    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel_lt) = markup[cursor..].find('<') {
        let start = cursor + rel_lt;
        let Some(rel_gt) = markup[start..].find('>') else {
            break;
        };
        let end = start + rel_gt + 1;
        let tag = &markup[start..end];
        cursor = end;

        let trimmed = tag.trim_start_matches('<').trim();
        if trimmed.starts_with('/') || trimmed.starts_with("svg") {
            continue;
        }
        let name: String = trimmed
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();

        let fill = parse_svg_paint(extract_attr(tag, "fill"));
        let stroke = parse_svg_paint(extract_attr(tag, "stroke"));
        let sw = extract_attr(tag, "stroke-width")
            .or_else(|| extract_attr(tag, "strokeWidth"))
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(1.5)
            * uniform;

        match name.as_str() {
            "rect" => {
                let x = tx(attr_f32(tag, "x", 0.0));
                let y = ty(attr_f32(tag, "y", 0.0));
                let w = attr_f32(tag, "width", view_w) * scale_x;
                let h = attr_f32(tag, "height", view_h) * scale_y;
                let rx = attr_f32(tag, "rx", 0.0) * uniform;
                out.push(SvgPrimitive::Rect {
                    x,
                    y,
                    w,
                    h,
                    rx,
                    fill: fill.or(Some(Color::BLACK)),
                    stroke,
                    stroke_width: sw,
                });
            }
            "circle" => {
                let cx = tx(attr_f32(tag, "cx", 0.0));
                let cy = ty(attr_f32(tag, "cy", 0.0));
                let r = attr_f32(tag, "r", 1.0) * uniform;
                out.push(SvgPrimitive::Circle {
                    cx,
                    cy,
                    r,
                    fill: fill.or(Some(Color::BLACK)),
                    stroke,
                    stroke_width: sw,
                });
            }
            "ellipse" => {
                let cx = tx(attr_f32(tag, "cx", 0.0));
                let cy = ty(attr_f32(tag, "cy", 0.0));
                let r = ((attr_f32(tag, "rx", 1.0) + attr_f32(tag, "ry", 1.0)) * 0.5) * uniform;
                out.push(SvgPrimitive::Circle {
                    cx,
                    cy,
                    r,
                    fill: fill.or(Some(Color::BLACK)),
                    stroke,
                    stroke_width: sw,
                });
            }
            "line" => {
                out.push(SvgPrimitive::Line {
                    x1: tx(attr_f32(tag, "x1", 0.0)),
                    y1: ty(attr_f32(tag, "y1", 0.0)),
                    x2: tx(attr_f32(tag, "x2", 0.0)),
                    y2: ty(attr_f32(tag, "y2", 0.0)),
                    stroke: stroke.unwrap_or(Color::BLACK),
                    stroke_width: sw,
                });
            }
            "polyline" | "polygon" => {
                if let Some(pts_str) = extract_attr(tag, "points") {
                    let nums: Vec<f32> = pts_str
                        .split(|c: char| c.is_whitespace() || c == ',')
                        .filter(|s| !s.is_empty())
                        .filter_map(|s| s.parse::<f32>().ok())
                        .collect();
                    let pts: Vec<(f32, f32)> = nums
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| (tx(pair[0]), ty(pair[1])))
                        .collect();
                    if !pts.is_empty() {
                        out.push(SvgPrimitive::Polyline {
                            points: pts,
                            closed: name == "polygon",
                            fill,
                            stroke: stroke.or(if fill.is_none() {
                                Some(Color::BLACK)
                            } else {
                                None
                            }),
                            stroke_width: sw,
                        });
                    }
                }
            }
            "path" => {
                if let Some(d) = extract_attr(tag, "d") {
                    for (pts, closed) in parse_path_subpaths(d) {
                        let mapped: Vec<(f32, f32)> =
                            pts.into_iter().map(|(x, y)| (tx(x), ty(y))).collect();
                        if !mapped.is_empty() {
                            out.push(SvgPrimitive::Polyline {
                                points: mapped,
                                closed,
                                fill,
                                stroke: stroke.or(if fill.is_none() {
                                    Some(Color::BLACK)
                                } else {
                                    None
                                }),
                                stroke_width: sw,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn attr_f32(tag: &str, name: &str, default: f32) -> f32 {
    extract_attr(tag, name)
        .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
        .unwrap_or(default)
}

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    for quote in ['"', '\''] {
        let pat = format!("{name}={quote}");
        if let Some(pos) = tag.find(&pat) {
            let rest = &tag[pos + pat.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(&rest[..end]);
            }
        }
    }
    None
}

fn parse_svg_paint(raw: Option<&str>) -> Option<Color> {
    let val = raw?.trim();
    if val.is_empty() || val.eq_ignore_ascii_case("none") {
        return None;
    }
    if val.eq_ignore_ascii_case("currentColor") {
        return Some(Color::BLACK);
    }
    if val.starts_with('#') {
        return parse_color(&format!("[{val}]"));
    }
    match val.to_ascii_lowercase().as_str() {
        "white" => Some(Color::WHITE),
        "black" => Some(Color::BLACK),
        "red" => Some(Color::rgb(239, 68, 68)),
        "blue" => Some(Color::rgb(37, 99, 235)),
        "green" => Some(Color::rgb(16, 185, 129)),
        _ => parse_color(val),
    }
}

fn parse_path_subpaths(d: &str) -> Vec<(Vec<(f32, f32)>, bool)> {
    let mut tokens = Vec::new();
    let mut num_buf = String::new();
    for ch in d.chars() {
        if ch.is_ascii_alphabetic() {
            if !num_buf.is_empty() {
                tokens.push(std::mem::take(&mut num_buf));
            }
            tokens.push(ch.to_string());
        } else if ch == ',' || ch.is_whitespace() {
            if !num_buf.is_empty() {
                tokens.push(std::mem::take(&mut num_buf));
            }
        } else if (ch == '-' || ch == '+') && !num_buf.is_empty() && !num_buf.ends_with(['e', 'E'])
        {
            tokens.push(std::mem::take(&mut num_buf));
            num_buf.push(ch);
        } else {
            num_buf.push(ch);
        }
    }
    if !num_buf.is_empty() {
        tokens.push(num_buf);
    }

    let mut subpaths = Vec::new();
    let mut cur_pts: Vec<(f32, f32)> = Vec::new();
    let mut closed = false;
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let mut sx = 0.0f32;
    let mut sy = 0.0f32;
    let mut cmd = 'M';
    let mut idx = 0usize;

    let next_f32 = |tokens: &[String], i: &mut usize| -> Option<f32> {
        let s = tokens.get(*i)?;
        if s.len() == 1 && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        let v = s.parse::<f32>().ok()?;
        *i += 1;
        Some(v)
    };

    while idx < tokens.len() {
        if tokens[idx].len() == 1
            && tokens[idx]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
        {
            cmd = tokens[idx].chars().next().unwrap();
            idx += 1;
            if cmd == 'Z' || cmd == 'z' {
                closed = true;
                cx = sx;
                cy = sy;
                continue;
            }
        }
        match cmd {
            'M' | 'm' => {
                let (Some(x), Some(y)) = (next_f32(&tokens, &mut idx), next_f32(&tokens, &mut idx))
                else {
                    break;
                };
                if !cur_pts.is_empty() {
                    subpaths.push((std::mem::take(&mut cur_pts), closed));
                    closed = false;
                }
                if cmd == 'm' {
                    cx += x;
                    cy += y;
                } else {
                    cx = x;
                    cy = y;
                }
                sx = cx;
                sy = cy;
                cur_pts.push((cx, cy));
                cmd = if cmd == 'm' { 'l' } else { 'L' };
            }
            'L' | 'l' => {
                let (Some(x), Some(y)) = (next_f32(&tokens, &mut idx), next_f32(&tokens, &mut idx))
                else {
                    idx += 1;
                    continue;
                };
                if cmd == 'l' {
                    cx += x;
                    cy += y;
                } else {
                    cx = x;
                    cy = y;
                }
                cur_pts.push((cx, cy));
            }
            'H' | 'h' => {
                let Some(x) = next_f32(&tokens, &mut idx) else {
                    idx += 1;
                    continue;
                };
                cx = if cmd == 'h' { cx + x } else { x };
                cur_pts.push((cx, cy));
            }
            'V' | 'v' => {
                let Some(y) = next_f32(&tokens, &mut idx) else {
                    idx += 1;
                    continue;
                };
                cy = if cmd == 'v' { cy + y } else { y };
                cur_pts.push((cx, cy));
            }
            'Q' | 'q' => {
                let (Some(_), Some(_), Some(x), Some(y)) = (
                    next_f32(&tokens, &mut idx),
                    next_f32(&tokens, &mut idx),
                    next_f32(&tokens, &mut idx),
                    next_f32(&tokens, &mut idx),
                ) else {
                    break;
                };
                if cmd == 'q' {
                    cx += x;
                    cy += y;
                } else {
                    cx = x;
                    cy = y;
                }
                cur_pts.push((cx, cy));
            }
            'C' | 'c' => {
                let (Some(_), Some(_), Some(_), Some(_), Some(x), Some(y)) = (
                    next_f32(&tokens, &mut idx),
                    next_f32(&tokens, &mut idx),
                    next_f32(&tokens, &mut idx),
                    next_f32(&tokens, &mut idx),
                    next_f32(&tokens, &mut idx),
                    next_f32(&tokens, &mut idx),
                ) else {
                    break;
                };
                if cmd == 'c' {
                    cx += x;
                    cy += y;
                } else {
                    cx = x;
                    cy = y;
                }
                cur_pts.push((cx, cy));
            }
            _ => {
                idx += 1;
            }
        }
    }
    if !cur_pts.is_empty() {
        subpaths.push((cur_pts, closed));
    }
    subpaths
}
