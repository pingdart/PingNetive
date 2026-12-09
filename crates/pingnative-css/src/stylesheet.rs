//! CSS-in-JS / CSSOM stylesheet parser, selector specificity, CSS custom properties,
//! media queries, pseudo-classes, CSS transitions, and `@keyframes` evaluation.

use std::collections::BTreeMap;

use crate::{
    AlignItems, Color, Dimension, Edges, FlexDirection, FontFamily, JustifyContent, Style,
    TextAlign, TextTransform,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct PseudoState {
    pub hover: bool,
    pub focus: bool,
    pub active: bool,
    pub disabled: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CssSpecificity {
    pub ids: u16,
    pub classes_attrs_pseudos: u16,
    pub tags: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CssDeclaration {
    pub property: String,
    pub value: String,
    pub important: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CssTransitionSpec {
    pub property: String,
    pub duration_ms: f32,
    pub delay_ms: f32,
    pub timing: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CssKeyframeStep {
    pub offset: f32,
    pub declarations: Vec<CssDeclaration>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CssKeyframes {
    pub name: String,
    pub steps: Vec<CssKeyframeStep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CssRule {
    pub selector_text: String,
    pub declarations: Vec<CssDeclaration>,
    pub media_query: Option<String>,
    pub css_text: String,
    pub order: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CssStyleSheet {
    pub id: i64,
    pub disabled: bool,
    pub rules: Vec<CssRule>,
    pub keyframes: BTreeMap<String, CssKeyframes>,
    pub next_order: u64,
}

impl CssStyleSheet {
    pub fn new(id: i64) -> Self {
        Self {
            id,
            disabled: false,
            rules: Vec::new(),
            keyframes: BTreeMap::new(),
            next_order: 1,
        }
    }

    pub fn insert_rule(&mut self, rule_text: &str, index: Option<usize>) -> Result<usize, String> {
        let stripped = strip_css_comments(rule_text);
        let trimmed = stripped.trim();
        if trimmed.is_empty() {
            return Err("SyntaxError: empty CSS rule".into());
        }
        let mut parsed_rules = Vec::new();
        let mut parsed_kf = BTreeMap::new();
        parse_stylesheet_items(
            trimmed,
            None,
            &mut self.next_order,
            &mut parsed_rules,
            &mut parsed_kf,
        );
        for (k, v) in parsed_kf {
            self.keyframes.insert(k, v);
        }
        if parsed_rules.is_empty() {
            // Valid at-rule (e.g. @keyframes / @media empty) inserted cleanly.
            let pos = index.unwrap_or(self.rules.len()).min(self.rules.len());
            return Ok(pos);
        }
        let insert_at = match index {
            Some(i) if i > self.rules.len() => {
                return Err(format!(
                    "IndexSizeError: index {i} out of bounds for cssRules length {}",
                    self.rules.len()
                ));
            }
            Some(i) => i,
            None => self.rules.len(),
        };
        let count = parsed_rules.len();
        for (offset, rule) in parsed_rules.into_iter().enumerate() {
            self.rules.insert(insert_at + offset, rule);
        }
        let _ = count;
        Ok(insert_at)
    }

    pub fn delete_rule(&mut self, index: usize) -> Result<(), String> {
        if index >= self.rules.len() {
            return Err(format!(
                "IndexSizeError: index {index} out of bounds for cssRules length {}",
                self.rules.len()
            ));
        }
        self.rules.remove(index);
        Ok(())
    }

    pub fn replace_sync(&mut self, css_text: &str) {
        self.rules.clear();
        self.keyframes.clear();
        let stripped = strip_css_comments(css_text);
        parse_stylesheet_items(
            stripped.trim(),
            None,
            &mut self.next_order,
            &mut self.rules,
            &mut self.keyframes,
        );
    }
}

pub fn strip_css_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1] as char);
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        // Preserve multi-byte UTF-8 safely when copying byte slices; fall back char-by-char.
        let rest = &input[i..];
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn find_matching_brace(s: &str, open_idx: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut i = open_idx;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn find_top_level_char(s: &str, target: u8) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            _ if b == target && paren == 0 && bracket == 0 => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

fn split_top_level(s: &str, sep: u8) -> Vec<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut quote: Option<u8> = None;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            _ if b == sep && paren == 0 && bracket == 0 => {
                out.push(s[start..i].to_string());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(s[start..].to_string());
    out
}

fn parse_stylesheet_items(
    input: &str,
    media_ctx: Option<&str>,
    next_order: &mut u64,
    rules: &mut Vec<CssRule>,
    keyframes: &mut BTreeMap<String, CssKeyframes>,
) {
    let mut rest = input.trim();
    while !rest.is_empty() {
        let brace_opt = find_top_level_char(rest, b'{');
        let semi_opt = find_top_level_char(rest, b';');
        match (brace_opt, semi_opt) {
            (Some(bi), Some(si)) if si < bi => {
                // Statement at-rule like @import / @charset / @namespace
                rest = rest[si + 1..].trim();
            }
            (None, _) => break,
            (Some(bi), _) => {
                let Some(end_brace) = find_matching_brace(rest, bi) else {
                    break;
                };
                let prelude = rest[..bi].trim();
                let body = rest[bi + 1..end_brace].trim();
                let next = rest[end_brace + 1..].trim();
                let lower_pre = prelude.to_ascii_lowercase();
                if lower_pre.starts_with("@media") {
                    let mq = prelude["@media".len()..].trim();
                    let combined = match media_ctx {
                        Some(prev) if !prev.is_empty() && !mq.is_empty() => {
                            format!("{prev} and {mq}")
                        }
                        Some(prev) if !prev.is_empty() => prev.to_string(),
                        _ => mq.to_string(),
                    };
                    parse_stylesheet_items(body, Some(&combined), next_order, rules, keyframes);
                } else if lower_pre.starts_with("@keyframes")
                    || lower_pre.starts_with("@-webkit-keyframes")
                {
                    let name = prelude
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("")
                        .trim_matches('"')
                        .trim_matches('\'')
                        .to_string();
                    if !name.is_empty() {
                        keyframes.insert(name.clone(), parse_keyframes_body(&name, body));
                    }
                } else if lower_pre.starts_with("@layer") || lower_pre.starts_with("@supports") {
                    parse_stylesheet_items(body, media_ctx, next_order, rules, keyframes);
                } else if !prelude.is_empty() {
                    let decls = parse_declarations(body);
                    if !decls.is_empty() || !body.is_empty() {
                        for sel in split_top_level(prelude, b',') {
                            let s = unescape_css_ident(sel.trim());
                            if s.is_empty() {
                                continue;
                            }
                            let order = *next_order;
                            *next_order += 1;
                            rules.push(CssRule {
                                css_text: format!("{s} {{ {body} }}"),
                                selector_text: s,
                                declarations: decls.clone(),
                                media_query: media_ctx.map(str::to_string),
                                order,
                            });
                        }
                    }
                }
                rest = next;
            }
        }
    }
}

fn unescape_css_ident(sel: &str) -> String {
    let mut out = String::with_capacity(sel.len());
    let mut chars = sel.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn parse_declarations(block: &str) -> Vec<CssDeclaration> {
    let mut out = Vec::new();
    for item in split_top_level(block, b';') {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((raw_prop, raw_val)) = trimmed.split_once(':') else {
            continue;
        };
        let prop = raw_prop.trim();
        if prop.is_empty() {
            continue;
        }
        let normalized_prop = if prop.starts_with("--") {
            prop.to_string()
        } else {
            prop.to_ascii_lowercase()
        };
        let v_trim = raw_val.trim();
        let (val, important) = if let Some(stripped) = v_trim.strip_suffix("!important") {
            (stripped.trim().to_string(), true)
        } else if let Some(idx) = v_trim.to_ascii_lowercase().rfind("!important") {
            (v_trim[..idx].trim().to_string(), true)
        } else {
            (v_trim.to_string(), false)
        };
        out.push(CssDeclaration {
            property: normalized_prop,
            value: val,
            important,
        });
    }
    out
}

fn parse_keyframes_body(name: &str, body: &str) -> CssKeyframes {
    let mut steps = Vec::new();
    let mut rest = body.trim();
    while !rest.is_empty() {
        let Some(bi) = find_top_level_char(rest, b'{') else {
            break;
        };
        let Some(end_brace) = find_matching_brace(rest, bi) else {
            break;
        };
        let prelude = rest[..bi].trim();
        let decl_block = rest[bi + 1..end_brace].trim();
        let decls = parse_declarations(decl_block);
        for part in prelude.split(',') {
            let p = part.trim().to_ascii_lowercase();
            let offset = if p == "from" {
                0.0
            } else if p == "to" {
                1.0
            } else if let Some(pct) = p.strip_suffix('%') {
                pct.trim().parse::<f32>().unwrap_or(0.0).clamp(0.0, 100.0) / 100.0
            } else {
                continue;
            };
            steps.push(CssKeyframeStep {
                offset,
                declarations: decls.clone(),
            });
        }
        rest = rest[end_brace + 1..].trim();
    }
    steps.sort_by(|a, b| {
        a.offset
            .partial_cmp(&b.offset)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    CssKeyframes {
        name: name.to_string(),
        steps,
    }
}

impl CssKeyframes {
    pub fn evaluate(&self, progress: f32, base: &Style, vars: &BTreeMap<String, String>) -> Style {
        if self.steps.is_empty() {
            return base.clone();
        }
        let p = progress.clamp(0.0, 1.0);
        let mut prev_idx = 0usize;
        let mut next_idx = self.steps.len() - 1;
        for (i, st) in self.steps.iter().enumerate() {
            if st.offset <= p {
                prev_idx = i;
            }
            if st.offset >= p {
                next_idx = i;
                break;
            }
        }
        let mut s_prev = base.clone();
        for d in &self.steps[prev_idx].declarations {
            apply_css_declaration(&mut s_prev, &d.property, &d.value, vars);
        }
        if prev_idx == next_idx {
            return s_prev;
        }
        let mut s_next = base.clone();
        for d in &self.steps[next_idx].declarations {
            apply_css_declaration(&mut s_next, &d.property, &d.value, vars);
        }
        let o0 = self.steps[prev_idx].offset;
        let o1 = self.steps[next_idx].offset;
        let local_t = if (o1 - o0).abs() < 1e-6 {
            1.0
        } else {
            ((p - o0) / (o1 - o0)).clamp(0.0, 1.0)
        };
        interpolate_style(&s_prev, &s_next, local_t)
    }
}

pub fn compute_specificity(selector: &str) -> CssSpecificity {
    let mut ids = 0u16;
    let mut cls = 0u16;
    let mut tags = 0u16;
    let s = selector.trim();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() || matches!(ch, '>' | '+' | '~' | '*') {
            i += 1;
            continue;
        }
        match ch {
            '#' => {
                ids = ids.saturating_add(1);
                i += 1;
                while i < chars.len() && !matches!(chars[i], '.' | '#' | '[' | ':' | ' ' | '>') {
                    i += 1;
                }
            }
            '.' => {
                cls = cls.saturating_add(1);
                i += 1;
                while i < chars.len() && !matches!(chars[i], '.' | '#' | '[' | ':' | ' ' | '>') {
                    i += 1;
                }
            }
            '[' => {
                cls = cls.saturating_add(1);
                while i < chars.len() && chars[i] != ']' {
                    i += 1;
                }
                i += 1;
            }
            ':' => {
                let double = i + 1 < chars.len() && chars[i + 1] == ':';
                i += if double { 2 } else { 1 };
                let start = i;
                while i < chars.len()
                    && !matches!(chars[i], '.' | '#' | '[' | ':' | '(' | ' ' | '>')
                {
                    i += 1;
                }
                let pname: String = chars[start..i].iter().collect();
                if i < chars.len() && chars[i] == '(' {
                    let mut d = 1usize;
                    i += 1;
                    let inner_start = i;
                    while i < chars.len() && d > 0 {
                        if chars[i] == '(' {
                            d += 1;
                        } else if chars[i] == ')' {
                            d -= 1;
                        }
                        i += 1;
                    }
                    let inner_end = if d == 0 { i - 1 } else { i };
                    let inner: String = chars[inner_start..inner_end].iter().collect();
                    if pname == "not" || pname == "is" {
                        let sub = compute_specificity(&inner);
                        ids = ids.saturating_add(sub.ids);
                        cls = cls.saturating_add(sub.classes_attrs_pseudos);
                        tags = tags.saturating_add(sub.tags);
                    } else if pname != "where" {
                        cls = cls.saturating_add(1);
                    }
                } else if double {
                    tags = tags.saturating_add(1);
                } else if !pname.is_empty() {
                    cls = cls.saturating_add(1);
                }
            }
            _ => {
                tags = tags.saturating_add(1);
                while i < chars.len() && !matches!(chars[i], '.' | '#' | '[' | ':' | ' ' | '>') {
                    i += 1;
                }
            }
        }
    }
    CssSpecificity {
        ids,
        classes_attrs_pseudos: cls,
        tags,
    }
}

pub fn eval_css_media(
    query: &str,
    vp_w: f32,
    vp_h: f32,
    prefers_dark: bool,
    prefers_reduced_motion: bool,
) -> bool {
    let q = query.trim();
    if q.is_empty() || q.eq_ignore_ascii_case("all") || q.eq_ignore_ascii_case("screen") {
        return true;
    }
    if q.eq_ignore_ascii_case("print") {
        return false;
    }
    for branch in q.split(',') {
        let b = branch.trim();
        if b.is_empty() {
            continue;
        }
        let mut branch_ok = true;
        for part in b.split("and") {
            let tok = part.trim();
            if tok.is_empty()
                || tok.eq_ignore_ascii_case("all")
                || tok.eq_ignore_ascii_case("screen")
            {
                continue;
            }
            if tok.eq_ignore_ascii_case("only screen") || tok.eq_ignore_ascii_case("only all") {
                continue;
            }
            if tok.eq_ignore_ascii_case("print") {
                branch_ok = false;
                break;
            }
            let inner = tok.trim_start_matches('(').trim_end_matches(')').trim();
            if let Some((feat, val)) = inner.split_once(':') {
                let fk = feat.trim().to_ascii_lowercase();
                let fv = val.trim().to_ascii_lowercase();
                let ok = match fk.as_str() {
                    "min-width" => parse_px_val(&fv).is_none_or(|px| vp_w + 0.5 >= px),
                    "max-width" => parse_px_val(&fv).is_none_or(|px| vp_w <= px + 0.5),
                    "min-height" => parse_px_val(&fv).is_none_or(|px| vp_h + 0.5 >= px),
                    "max-height" => parse_px_val(&fv).is_none_or(|px| vp_h <= px + 0.5),
                    "prefers-color-scheme" => {
                        if fv == "dark" {
                            prefers_dark
                        } else if fv == "light" {
                            !prefers_dark
                        } else {
                            true
                        }
                    }
                    "prefers-reduced-motion" => {
                        if fv == "reduce" {
                            prefers_reduced_motion
                        } else {
                            !prefers_reduced_motion
                        }
                    }
                    "orientation" => {
                        if fv == "landscape" {
                            vp_w >= vp_h
                        } else if fv == "portrait" {
                            vp_h > vp_w
                        } else {
                            true
                        }
                    }
                    _ => true,
                };
                if !ok {
                    branch_ok = false;
                    break;
                }
            }
        }
        if branch_ok {
            return true;
        }
    }
    false
}

pub fn resolve_css_vars(raw: &str, vars: &BTreeMap<String, String>) -> String {
    let mut stack = Vec::new();
    resolve_css_vars_depth(raw, vars, &mut stack, 0)
}

fn resolve_css_vars_depth(
    raw: &str,
    vars: &BTreeMap<String, String>,
    stack: &mut Vec<String>,
    depth: u8,
) -> String {
    if depth >= 16 || !raw.contains("var(") {
        return raw.to_string();
    }
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if raw[i..].starts_with("var(") {
            let inner_start = i + 4;
            let mut paren = 1usize;
            let mut j = inner_start;
            while j < bytes.len() && paren > 0 {
                match bytes[j] {
                    b'(' => paren += 1,
                    b')' => paren -= 1,
                    _ => {}
                }
                j += 1;
            }
            let inner_end = if paren == 0 { j - 1 } else { bytes.len() };
            let inner = &raw[inner_start..inner_end];
            let (var_name, fallback) = match find_top_level_char(inner, b',') {
                Some(ci) => (inner[..ci].trim(), Some(inner[ci + 1..].trim())),
                None => (inner.trim(), None),
            };
            let resolved_piece = if !stack.iter().any(|s| s == var_name) {
                if let Some(val) = vars.get(var_name).filter(|v| !v.is_empty()) {
                    stack.push(var_name.to_string());
                    let sub = resolve_css_vars_depth(val, vars, stack, depth + 1);
                    stack.pop();
                    Some(sub)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(piece) = resolved_piece {
                out.push_str(&piece);
            } else if let Some(fb) = fallback {
                out.push_str(&resolve_css_vars_depth(fb, vars, stack, depth + 1));
            }
            i = j;
        } else {
            let ch = raw[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

pub fn parse_css_color(raw: &str) -> Option<Color> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if lower == "transparent" {
        return Some(Color::rgba(0, 0, 0, 0));
    }
    if let Some(hex) = lower.strip_prefix('#') {
        match hex.len() {
            3 => {
                let b = hex.as_bytes();
                let r =
                    u8::from_str_radix(&format!("{}{}", b[0] as char, b[0] as char), 16).ok()?;
                let g =
                    u8::from_str_radix(&format!("{}{}", b[1] as char, b[1] as char), 16).ok()?;
                let bl =
                    u8::from_str_radix(&format!("{}{}", b[2] as char, b[2] as char), 16).ok()?;
                return Some(Color::rgb(r, g, bl));
            }
            4 => {
                let b = hex.as_bytes();
                let r =
                    u8::from_str_radix(&format!("{}{}", b[0] as char, b[0] as char), 16).ok()?;
                let g =
                    u8::from_str_radix(&format!("{}{}", b[1] as char, b[1] as char), 16).ok()?;
                let bl =
                    u8::from_str_radix(&format!("{}{}", b[2] as char, b[2] as char), 16).ok()?;
                let a =
                    u8::from_str_radix(&format!("{}{}", b[3] as char, b[3] as char), 16).ok()?;
                return Some(Color::rgba(r, g, bl, a));
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let bl = u8::from_str_radix(&hex[4..6], 16).ok()?;
                return Some(Color::rgb(r, g, bl));
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let bl = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                return Some(Color::rgba(r, g, bl, a));
            }
            _ => return None,
        }
    }
    if let Some(inner) = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))
        .and_then(|v| v.strip_suffix(')'))
    {
        let normalized = inner.replace(['/', ','], " ");
        let parts: Vec<&str> = normalized.split_whitespace().collect();
        if parts.len() >= 3 {
            let chan = |p: &str| -> Option<u8> {
                if let Some(pct) = p.strip_suffix('%') {
                    let f = pct.parse::<f32>().ok()?.clamp(0.0, 100.0);
                    Some(((f / 100.0) * 255.0).round() as u8)
                } else {
                    Some(p.parse::<f32>().ok()?.round().clamp(0.0, 255.0) as u8)
                }
            };
            let r = chan(parts[0])?;
            let g = chan(parts[1])?;
            let b = chan(parts[2])?;
            let a = if let Some(ap) = parts.get(3) {
                if let Some(pct) = ap.strip_suffix('%') {
                    let f = pct.parse::<f32>().ok()?.clamp(0.0, 100.0);
                    ((f / 100.0) * 255.0).round() as u8
                } else {
                    (ap.parse::<f32>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u8
                }
            } else {
                255
            };
            return Some(Color::rgba(r, g, b, a));
        }
    }
    if let Some(inner) = lower
        .strip_prefix("hsla(")
        .or_else(|| lower.strip_prefix("hsl("))
        .and_then(|v| v.strip_suffix(')'))
    {
        let normalized = inner.replace(['/', ','], " ");
        let parts: Vec<&str> = normalized.split_whitespace().collect();
        if parts.len() >= 3 {
            let h = parts[0]
                .trim_end_matches("deg")
                .parse::<f32>()
                .ok()?
                .rem_euclid(360.0);
            let s = parts[1]
                .trim_end_matches('%')
                .parse::<f32>()
                .ok()?
                .clamp(0.0, 100.0)
                / 100.0;
            let l = parts[2]
                .trim_end_matches('%')
                .parse::<f32>()
                .ok()?
                .clamp(0.0, 100.0)
                / 100.0;
            let a = if let Some(ap) = parts.get(3) {
                (ap.parse::<f32>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u8
            } else {
                255
            };
            let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
            let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
            let m = l - c / 2.0;
            let (rf, gf, bf) = match h as u32 {
                0..=59 => (c, x, 0.0),
                60..=119 => (x, c, 0.0),
                120..=179 => (0.0, c, x),
                180..=239 => (0.0, x, c),
                240..=299 => (x, 0.0, c),
                _ => (c, 0.0, x),
            };
            return Some(Color::rgba(
                ((rf + m) * 255.0).round() as u8,
                ((gf + m) * 255.0).round() as u8,
                ((bf + m) * 255.0).round() as u8,
                a,
            ));
        }
    }
    crate::parse_color(&lower)
}

fn parse_px_val(raw: &str) -> Option<f32> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "0" || s == "0px" {
        return Some(0.0);
    }
    if let Some(px) = s.strip_suffix("px") {
        return px.trim().parse::<f32>().ok();
    }
    if let Some(rem) = s.strip_suffix("rem") {
        return rem.trim().parse::<f32>().ok().map(|v| v * 16.0);
    }
    if let Some(em) = s.strip_suffix("em") {
        return em.trim().parse::<f32>().ok().map(|v| v * 16.0);
    }
    s.parse::<f32>().ok()
}

fn parse_css_dim(raw: &str) -> Option<Dimension> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "auto" {
        return Some(Dimension::Auto);
    }
    if let Some(pct) = s.strip_suffix('%') {
        return pct.trim().parse::<f32>().ok().map(Dimension::Percent);
    }
    if let Some(vw) = s.strip_suffix("vw").or_else(|| s.strip_suffix("dvw")) {
        if vw.trim() == "100" {
            return Some(Dimension::Percent(100.0));
        }
    }
    if let Some(vh) = s.strip_suffix("vh").or_else(|| s.strip_suffix("dvh")) {
        if vh.trim() == "100" {
            return Some(Dimension::Percent(100.0));
        }
    }
    parse_px_val(&s).map(Dimension::Px)
}

fn parse_box_edges(raw: &str) -> Option<(f32, f32, f32, f32, [bool; 4])> {
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    if tokens.is_empty() || tokens.len() > 4 {
        return None;
    }
    let parse_one = |t: &str| -> Option<(f32, bool)> {
        if t.eq_ignore_ascii_case("auto") {
            Some((0.0, true))
        } else {
            parse_px_val(t).map(|v| (v, false))
        }
    };
    let parsed: Vec<(f32, bool)> = tokens.iter().filter_map(|t| parse_one(t)).collect();
    if parsed.len() != tokens.len() {
        return None;
    }
    let (t, r, b, l) = match parsed.as_slice() {
        [a] => (*a, *a, *a, *a),
        [v, h] => (*v, *h, *v, *h),
        [t0, h, b0] => (*t0, *h, *b0, *h),
        [t0, r0, b0, l0] => (*t0, *r0, *b0, *l0),
        _ => return None,
    };
    Some((t.0, r.0, b.0, l.0, [t.1, r.1, b.1, l.1]))
}

pub fn parse_duration_ms(raw: &str) -> Option<f32> {
    let s = raw.trim().to_ascii_lowercase();
    if let Some(ms) = s.strip_suffix("ms") {
        ms.trim().parse::<f32>().ok()
    } else if let Some(sec) = s.strip_suffix('s') {
        sec.trim().parse::<f32>().ok().map(|v| v * 1000.0)
    } else {
        None
    }
}

pub fn parse_transition_specs(raw: &str) -> Vec<CssTransitionSpec> {
    let mut out = Vec::new();
    for part in split_top_level(raw, b',') {
        let toks: Vec<&str> = part.split_whitespace().collect();
        if toks.is_empty() {
            continue;
        }
        let mut prop = "all".to_string();
        let mut dur = 0.0f32;
        let mut delay = 0.0f32;
        let mut timing = "ease".to_string();
        let mut dur_seen = false;
        for tok in toks {
            if let Some(ms) = parse_duration_ms(tok) {
                if !dur_seen {
                    dur = ms;
                    dur_seen = true;
                } else {
                    delay = ms;
                }
            } else if matches!(
                tok.to_ascii_lowercase().as_str(),
                "ease" | "linear" | "ease-in" | "ease-out" | "ease-in-out"
            ) || tok.starts_with("cubic-bezier(")
            {
                timing = tok.to_string();
            } else if tok != "none" {
                prop = tok.to_ascii_lowercase();
            }
        }
        if dur > 0.0 {
            out.push(CssTransitionSpec {
                property: prop,
                duration_ms: dur,
                delay_ms: delay,
                timing,
            });
        }
    }
    out
}

pub fn apply_css_declaration(
    style: &mut Style,
    prop: &str,
    raw_val: &str,
    vars: &BTreeMap<String, String>,
) {
    let prop_norm = if prop.starts_with("--") {
        return;
    } else {
        camel_to_kebab_css(prop.trim())
    };
    let resolved = resolve_css_vars(raw_val.trim(), vars);
    let val = resolved.trim();
    if val.is_empty() {
        return;
    }
    let lower = val.to_ascii_lowercase();
    match prop_norm.as_str() {
        "display" => match lower.as_str() {
            "none" => style.display_none = true,
            "flex" => {
                style.display_none = false;
                style.display_flex = true;
                style.display_grid = false;
                style.display_inline = false;
                style.flex_direction = FlexDirection::Row;
            }
            "inline-flex" => {
                style.display_none = false;
                style.display_flex = true;
                style.display_grid = false;
                style.display_inline = true;
                style.flex_direction = FlexDirection::Row;
            }
            "grid" => {
                style.display_none = false;
                style.display_grid = true;
                style.display_flex = false;
                style.display_inline = false;
            }
            "block" => {
                style.display_none = false;
                style.display_flex = true;
                style.display_grid = false;
                style.display_inline = false;
                style.flex_direction = FlexDirection::Column;
            }
            "inline" | "inline-block" => {
                style.display_none = false;
                style.display_flex = true;
                style.display_grid = false;
                style.display_inline = true;
                style.flex_direction = FlexDirection::Row;
            }
            _ => {}
        },
        "visibility" => {
            if lower == "hidden" || lower == "collapse" {
                style.display_none = true;
            } else if lower == "visible" {
                style.display_none = false;
            }
        }
        "position" => match lower.as_str() {
            "fixed" => {
                style.position_fixed = true;
                style.position_absolute = false;
            }
            "absolute" => {
                style.position_absolute = true;
                style.position_fixed = false;
            }
            "relative" | "static" | "sticky" => {
                style.position_fixed = false;
                style.position_absolute = false;
            }
            _ => {}
        },
        "top" => style.top = parse_css_dim(&lower),
        "right" => style.right = parse_css_dim(&lower),
        "bottom" => style.bottom = parse_css_dim(&lower),
        "left" => style.left = parse_css_dim(&lower),
        "inset" => {
            if let Some(d) = parse_css_dim(&lower) {
                style.top = Some(d);
                style.right = Some(d);
                style.bottom = Some(d);
                style.left = Some(d);
            }
        }
        "z-index" => {
            if let Ok(z) = lower.parse::<i32>() {
                style.z_index = z;
            }
        }
        "flex-direction" => match lower.as_str() {
            "row" => {
                style.display_flex = true;
                style.flex_direction = FlexDirection::Row;
                style.flex_reverse = false;
            }
            "row-reverse" => {
                style.display_flex = true;
                style.flex_direction = FlexDirection::Row;
                style.flex_reverse = true;
            }
            "column" => {
                style.display_flex = true;
                style.flex_direction = FlexDirection::Column;
                style.flex_reverse = false;
            }
            "column-reverse" => {
                style.display_flex = true;
                style.flex_direction = FlexDirection::Column;
                style.flex_reverse = true;
            }
            _ => {}
        },
        "flex-wrap" => {
            style.flex_wrap = matches!(lower.as_str(), "wrap" | "wrap-reverse");
        }
        "flex-grow" => {
            if let Ok(v) = lower.parse::<f32>() {
                style.flex_grow = v;
            }
        }
        "flex-shrink" => {
            if let Ok(v) = lower.parse::<f32>() {
                style.flex_shrink = v;
            }
        }
        "flex" => {
            let parts: Vec<&str> = lower.split_whitespace().collect();
            if parts.len() == 1 {
                if parts[0] == "none" {
                    style.flex_grow = 0.0;
                    style.flex_shrink = 0.0;
                } else if parts[0] == "auto" {
                    style.flex_grow = 1.0;
                    style.flex_shrink = 1.0;
                } else if let Ok(v) = parts[0].parse::<f32>() {
                    style.flex_grow = v;
                    style.flex_shrink = 1.0;
                }
            } else if !parts.is_empty() {
                if let Ok(g) = parts[0].parse::<f32>() {
                    style.flex_grow = g;
                }
                if let Some(s) = parts.get(1).and_then(|x| x.parse::<f32>().ok()) {
                    style.flex_shrink = s;
                }
            }
        }
        "align-items" => match lower.as_str() {
            "flex-start" | "start" => style.align_items = AlignItems::FlexStart,
            "center" => style.align_items = AlignItems::Center,
            "flex-end" | "end" => style.align_items = AlignItems::FlexEnd,
            "stretch" => style.align_items = AlignItems::Stretch,
            _ => {}
        },
        "align-self" => {
            style.align_self = match lower.as_str() {
                "flex-start" | "start" => Some(AlignItems::FlexStart),
                "center" => Some(AlignItems::Center),
                "flex-end" | "end" => Some(AlignItems::FlexEnd),
                "stretch" => Some(AlignItems::Stretch),
                _ => style.align_self,
            };
        }
        "justify-content" => match lower.as_str() {
            "flex-start" | "start" => style.justify_content = JustifyContent::FlexStart,
            "center" => style.justify_content = JustifyContent::Center,
            "flex-end" | "end" => style.justify_content = JustifyContent::FlexEnd,
            "space-between" => style.justify_content = JustifyContent::SpaceBetween,
            "space-around" => style.justify_content = JustifyContent::SpaceAround,
            "space-evenly" => style.justify_content = JustifyContent::SpaceEvenly,
            _ => {}
        },
        "gap" => {
            if let Some(px) = parse_px_val(&lower) {
                style.gap = px;
            }
        }
        "column-gap" => {
            if let Some(px) = parse_px_val(&lower) {
                style.gap_x = px;
            }
        }
        "row-gap" => {
            if let Some(px) = parse_px_val(&lower) {
                style.gap_y = px;
            }
        }
        "grid-template-columns" => {
            if let Some(inner) = lower
                .strip_prefix("repeat(")
                .and_then(|x| x.strip_suffix(')'))
            {
                if let Some((cnt, _)) = inner.split_once(',') {
                    if let Ok(n) = cnt.trim().parse::<u16>() {
                        style.display_grid = true;
                        style.grid_cols = n.max(1);
                    }
                }
            } else {
                let n = lower.split_whitespace().count() as u16;
                if n > 0 {
                    style.display_grid = true;
                    style.grid_cols = n;
                }
            }
        }
        "width" => {
            if let Some(d) = parse_css_dim(&lower) {
                style.width = d;
            }
        }
        "min-width" => {
            if let Some(d) = parse_css_dim(&lower) {
                style.min_width = d;
            }
        }
        "max-width" => {
            style.max_width = parse_px_val(&lower);
        }
        "height" => {
            if let Some(d) = parse_css_dim(&lower) {
                style.height = d;
            }
        }
        "min-height" => {
            if let Some(d) = parse_css_dim(&lower) {
                style.min_height = d;
            }
        }
        "max-height" => {
            style.max_height = parse_px_val(&lower);
        }
        "aspect-ratio" => {
            if let Some((a, b)) = lower.split_once('/') {
                if let (Ok(na), Ok(nb)) = (a.trim().parse::<f32>(), b.trim().parse::<f32>()) {
                    if nb > 0.0 {
                        style.aspect_ratio = Some(na / nb);
                    }
                }
            } else if let Ok(v) = lower.parse::<f32>() {
                style.aspect_ratio = Some(v);
            }
        }
        "padding" => {
            if let Some((t, r, b, l, _)) = parse_box_edges(&lower) {
                style.padding = Edges {
                    top: t,
                    right: r,
                    bottom: b,
                    left: l,
                };
            }
        }
        "padding-top" => {
            if let Some(px) = parse_px_val(&lower) {
                style.padding.top = px;
            }
        }
        "padding-right" => {
            if let Some(px) = parse_px_val(&lower) {
                style.padding.right = px;
            }
        }
        "padding-bottom" => {
            if let Some(px) = parse_px_val(&lower) {
                style.padding.bottom = px;
            }
        }
        "padding-left" => {
            if let Some(px) = parse_px_val(&lower) {
                style.padding.left = px;
            }
        }
        "padding-inline" => {
            if let Some(px) = parse_px_val(&lower) {
                style.padding.left = px;
                style.padding.right = px;
            }
        }
        "padding-block" => {
            if let Some(px) = parse_px_val(&lower) {
                style.padding.top = px;
                style.padding.bottom = px;
            }
        }
        "margin" => {
            if let Some((t, r, b, l, autos)) = parse_box_edges(&lower) {
                style.margin = Edges {
                    top: t,
                    right: r,
                    bottom: b,
                    left: l,
                };
                style.margin_auto = autos;
            }
        }
        "margin-top" => {
            if lower == "auto" {
                style.margin_auto[0] = true;
            } else if let Some(px) = parse_px_val(&lower) {
                style.margin.top = px;
                style.margin_auto[0] = false;
            }
        }
        "margin-right" => {
            if lower == "auto" {
                style.margin_auto[1] = true;
            } else if let Some(px) = parse_px_val(&lower) {
                style.margin.right = px;
                style.margin_auto[1] = false;
            }
        }
        "margin-bottom" => {
            if lower == "auto" {
                style.margin_auto[2] = true;
            } else if let Some(px) = parse_px_val(&lower) {
                style.margin.bottom = px;
                style.margin_auto[2] = false;
            }
        }
        "margin-left" => {
            if lower == "auto" {
                style.margin_auto[3] = true;
            } else if let Some(px) = parse_px_val(&lower) {
                style.margin.left = px;
                style.margin_auto[3] = false;
            }
        }
        "color" => {
            if let Some(c) = parse_css_color(val) {
                style.text_color = c;
                style.has_text_color = true;
            }
        }
        "background-color" | "background" => {
            if lower == "none" || lower == "transparent" {
                style.background_color = None;
            } else if let Some(c) = parse_css_color(val) {
                style.background_color = Some(c);
            } else {
                // Handle shorthand like `background: #fff no-repeat ...`
                if let Some(first) = val.split_whitespace().next() {
                    if let Some(c) = parse_css_color(first) {
                        style.background_color = Some(c);
                    }
                }
            }
        }
        "font-size" => {
            if let Some(px) = parse_px_val(&lower) {
                style.font_size = px;
                style.has_font_size = true;
            }
        }
        "font-weight" => {
            let bold = match lower.as_str() {
                "bold" | "bolder" => Some(true),
                "normal" | "lighter" => Some(false),
                _ => lower.parse::<u16>().ok().map(|n| n >= 600),
            };
            if let Some(b) = bold {
                style.font_bold = b;
                style.has_font_weight = true;
            }
        }
        "font-family" => {
            let ff =
                if lower.contains("mono") || lower.contains("courier") || lower.contains("menlo") {
                    FontFamily::Mono
                } else if lower.contains("serif") && !lower.contains("sans-serif") {
                    FontFamily::Serif
                } else if lower.contains("sans-serif") {
                    FontFamily::Sans
                } else {
                    FontFamily::Custom(
                        val.split(',')
                            .next()
                            .unwrap_or(val)
                            .trim()
                            .trim_matches('"')
                            .trim_matches('\'')
                            .to_string(),
                    )
                };
            style.font_family = ff;
            style.has_font_family = true;
        }
        "font-style" => {
            style.italic = lower == "italic" || lower == "oblique";
        }
        "text-align" => {
            let ta = match lower.as_str() {
                "center" => Some(TextAlign::Center),
                "right" | "end" => Some(TextAlign::Right),
                "left" | "start" => Some(TextAlign::Left),
                _ => None,
            };
            if let Some(t) = ta {
                style.text_align = t;
                style.has_text_align = true;
            }
        }
        "text-transform" => {
            let tt = match lower.as_str() {
                "uppercase" => Some(TextTransform::Uppercase),
                "lowercase" => Some(TextTransform::Lowercase),
                "capitalize" => Some(TextTransform::Capitalize),
                "none" => Some(TextTransform::None),
                _ => None,
            };
            if let Some(t) = tt {
                style.text_transform = t;
                style.has_text_transform = true;
            }
        }
        "text-decoration" | "text-decoration-line" => {
            style.underline = lower.contains("underline");
            style.line_through = lower.contains("line-through");
        }
        "line-height" => {
            if lower.ends_with("px") || lower.ends_with("rem") {
                if let Some(px) = parse_px_val(&lower) {
                    style.line_height_px = Some(px);
                    style.line_height_mult = None;
                    style.has_line_height = true;
                }
            } else if let Ok(m) = lower.parse::<f32>() {
                style.line_height_mult = Some(m);
                style.line_height_px = None;
                style.has_line_height = true;
            }
        }
        "white-space" => {
            style.whitespace_nowrap = lower == "nowrap" || lower == "pre";
        }
        "overflow" | "overflow-x" | "overflow-y" => {
            style.overflow_hidden = lower == "hidden" || lower == "clip";
        }
        "opacity" => {
            if let Ok(op) = lower.parse::<f32>() {
                style.opacity = op.clamp(0.0, 1.0);
            }
        }
        "border-radius" => {
            if let Some(px) = lower.split_whitespace().next().and_then(parse_px_val) {
                style.border_radius = px;
            }
        }
        "border-width" => {
            if let Some((t, r, b, l, _)) = parse_box_edges(&lower) {
                style.border_edges = Edges {
                    top: t,
                    right: r,
                    bottom: b,
                    left: l,
                };
                style.border_width = style.border_edges.max_edge();
            }
        }
        "border-color" => {
            if let Some(c) = parse_css_color(val) {
                style.border_color = Some(c);
            }
        }
        "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
            if lower == "none" || lower == "0" {
                match prop_norm.as_str() {
                    "border" => {
                        style.border_width = 0.0;
                        style.border_edges = Edges::default();
                    }
                    "border-top" => {
                        style.border_edges.top = 0.0;
                        style.border_width = style.border_edges.max_edge();
                    }
                    "border-right" => {
                        style.border_edges.right = 0.0;
                        style.border_width = style.border_edges.max_edge();
                    }
                    "border-bottom" => {
                        style.border_edges.bottom = 0.0;
                        style.border_width = style.border_edges.max_edge();
                    }
                    "border-left" => {
                        style.border_edges.left = 0.0;
                        style.border_width = style.border_edges.max_edge();
                    }
                    _ => {}
                }
            } else {
                let mut w_opt = None;
                let mut c_opt = None;
                for tok in val.split_whitespace() {
                    if w_opt.is_none() {
                        if let Some(px) = parse_px_val(tok) {
                            w_opt = Some(px);
                            continue;
                        }
                    }
                    if c_opt.is_none() {
                        if let Some(c) = parse_css_color(tok) {
                            c_opt = Some(c);
                        }
                    }
                }
                if let Some(w) = w_opt {
                    match prop_norm.as_str() {
                        "border" => {
                            style.border_edges = Edges::all(w);
                            style.border_width = w;
                        }
                        "border-top" => {
                            style.border_edges.top = w;
                            style.border_width = style.border_edges.max_edge();
                        }
                        "border-right" => {
                            style.border_edges.right = w;
                            style.border_width = style.border_edges.max_edge();
                        }
                        "border-bottom" => {
                            style.border_edges.bottom = w;
                            style.border_width = style.border_edges.max_edge();
                        }
                        "border-left" => {
                            style.border_edges.left = w;
                            style.border_width = style.border_edges.max_edge();
                        }
                        _ => {}
                    }
                }
                if let Some(c) = c_opt {
                    style.border_color = Some(c);
                }
            }
        }
        "box-shadow" => {
            style.shadow_level = if lower == "none" { 0 } else { 2 };
        }
        "transition" => {
            let specs = parse_transition_specs(val);
            if let Some(max_ms) = specs.iter().map(|s| s.duration_ms.round() as u32).max() {
                style.transition_ms = max_ms;
            }
        }
        "transition-duration" => {
            if let Some(ms) = parse_duration_ms(val) {
                style.transition_ms = ms.max(0.0).round() as u32;
            }
        }
        "animation" => {
            let mut dur_ms = 0u32;
            let mut anim_name = None;
            for tok in val.split_whitespace() {
                if let Some(ms) = parse_duration_ms(tok) {
                    if dur_ms == 0 {
                        dur_ms = ms.max(0.0).round() as u32;
                    }
                } else if !matches!(
                    tok.to_ascii_lowercase().as_str(),
                    "ease"
                        | "linear"
                        | "ease-in"
                        | "ease-out"
                        | "ease-in-out"
                        | "infinite"
                        | "forwards"
                        | "backwards"
                        | "both"
                        | "alternate"
                        | "normal"
                        | "running"
                        | "paused"
                        | "none"
                ) && tok.parse::<f32>().is_err()
                {
                    anim_name = Some(tok.to_string());
                }
            }
            if let Some(name) = anim_name {
                style.animation_name = Some(name);
            }
            if dur_ms > 0 {
                style.animation_duration_ms = dur_ms;
            }
        }
        "animation-name" => {
            style.animation_name = if lower == "none" {
                None
            } else {
                Some(val.to_string())
            };
        }
        "animation-duration" => {
            if let Some(ms) = parse_duration_ms(val) {
                style.animation_duration_ms = ms.max(0.0).round() as u32;
            }
        }
        _ => {}
    }
}

pub fn interpolate_style(from: &Style, to: &Style, progress: f32) -> Style {
    let t = progress.clamp(0.0, 1.0);
    if t <= 0.0 {
        return from.clone();
    }
    if t >= 1.0 {
        return to.clone();
    }
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let lerp_u8 = |a: u8, b: u8| -> u8 {
        ((a as f32) + ((b as f32) - (a as f32)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    let lerp_color = |ca: Color, cb: Color| {
        Color::rgba(
            lerp_u8(ca.r, cb.r),
            lerp_u8(ca.g, cb.g),
            lerp_u8(ca.b, cb.b),
            lerp_u8(ca.a, cb.a),
        )
    };
    let mut out = to.clone();
    out.opacity = lerp(from.opacity, to.opacity);
    out.font_size = lerp(from.font_size, to.font_size);
    out.border_radius = lerp(from.border_radius, to.border_radius);
    out.border_width = lerp(from.border_width, to.border_width);
    out.gap = lerp(from.gap, to.gap);
    out.gap_x = lerp(from.gap_x, to.gap_x);
    out.gap_y = lerp(from.gap_y, to.gap_y);
    out.text_color = lerp_color(from.text_color, to.text_color);
    out.background_color = match (from.background_color, to.background_color) {
        (Some(a), Some(b)) => Some(lerp_color(a, b)),
        (None, Some(b)) => Some(b.with_opacity(t)),
        (Some(a), None) => Some(a.with_opacity(1.0 - t)),
        (None, None) => None,
    };
    out.border_color = match (from.border_color, to.border_color) {
        (Some(a), Some(b)) => Some(lerp_color(a, b)),
        _ => to.border_color,
    };
    out.padding = Edges {
        top: lerp(from.padding.top, to.padding.top),
        right: lerp(from.padding.right, to.padding.right),
        bottom: lerp(from.padding.bottom, to.padding.bottom),
        left: lerp(from.padding.left, to.padding.left),
    };
    out.margin = Edges {
        top: lerp(from.margin.top, to.margin.top),
        right: lerp(from.margin.right, to.margin.right),
        bottom: lerp(from.margin.bottom, to.margin.bottom),
        left: lerp(from.margin.left, to.margin.left),
    };
    if let (Dimension::Px(a), Dimension::Px(b)) = (from.width, to.width) {
        out.width = Dimension::Px(lerp(a, b));
    }
    if let (Dimension::Px(a), Dimension::Px(b)) = (from.height, to.height) {
        out.height = Dimension::Px(lerp(a, b));
    }
    out
}

fn camel_to_kebab_css(s: &str) -> String {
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
