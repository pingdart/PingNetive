//! PingCSS: Tailwind CSS utility parser for native PingEngine layout and styling.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};

pub mod stylesheet;
pub use stylesheet::{
    apply_css_declaration, compute_specificity, eval_css_media, interpolate_style, parse_css_color,
    parse_declarations, parse_duration_ms, parse_transition_specs, resolve_css_vars,
    strip_css_comments, CssDeclaration, CssKeyframeStep, CssKeyframes, CssRule, CssSpecificity,
    CssStyleSheet, CssTransitionSpec, PseudoState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn with_opacity(self, opacity: f32) -> Self {
        let clamped = if opacity < 0.0 {
            0.0
        } else if opacity > 1.0 {
            1.0
        } else {
            opacity
        };
        Self {
            r: self.r,
            g: self.g,
            b: self.b,
            a: ((self.a as f32) * clamped + 0.5) as u8,
        }
    }

    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const BLACK: Self = Self::rgb(15, 23, 42);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum FlexDirection {
    #[default]
    Column,
    Row,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum AlignItems {
    #[default]
    Stretch,
    FlexStart,
    Center,
    FlexEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum JustifyContent {
    #[default]
    FlexStart,
    Center,
    FlexEnd,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Hash)]
pub enum FontFamily {
    #[default]
    Default,
    Sans,
    Serif,
    Mono,
    Custom(String),
}

impl FontFamily {
    pub fn as_draw_family(&self) -> Option<String> {
        match self {
            FontFamily::Default => None,
            FontFamily::Sans => Some("sans".to_string()),
            FontFamily::Serif => Some("serif".to_string()),
            FontFamily::Mono => Some("mono".to_string()),
            FontFamily::Custom(name) => Some(name.clone()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum TextTransform {
    #[default]
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

impl TextTransform {
    pub fn apply(self, text: &str) -> String {
        match self {
            TextTransform::None => text.to_string(),
            TextTransform::Uppercase => text.to_uppercase(),
            TextTransform::Lowercase => text.to_lowercase(),
            TextTransform::Capitalize => {
                let mut out = String::with_capacity(text.len());
                let mut capitalize_next = true;
                for ch in text.chars() {
                    if ch.is_whitespace() || ch == '-' || ch == '_' {
                        capitalize_next = true;
                        out.push(ch);
                    } else if capitalize_next {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                        capitalize_next = false;
                    } else {
                        out.push(ch);
                    }
                }
                out
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub const fn all(v: f32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    pub fn horizontal(&self) -> f32 {
        self.left + self.right
    }

    pub fn vertical(&self) -> f32 {
        self.top + self.bottom
    }

    pub fn max_edge(&self) -> f32 {
        self.top.max(self.right).max(self.bottom).max(self.left)
    }

    pub fn hash_into<H: std::hash::Hasher>(&self, h: &mut H) {
        use std::hash::Hash;
        fn q(v: f32) -> u32 {
            if v == 0.0 {
                0
            } else {
                v.to_bits()
            }
        }
        q(self.top).hash(h);
        q(self.right).hash(h);
        q(self.bottom).hash(h);
        q(self.left).hash(h);
    }

    pub fn is_uniform_positive(&self) -> bool {
        self.top > 0.0
            && (self.top - self.right).abs() < f32::EPSILON
            && (self.top - self.bottom).abs() < f32::EPSILON
            && (self.top - self.left).abs() < f32::EPSILON
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Dimension {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

impl Dimension {
    pub fn hash_into<H: std::hash::Hasher>(&self, h: &mut H) {
        use std::hash::Hash;
        match *self {
            Dimension::Auto => 0u8.hash(h),
            Dimension::Px(v) => {
                1u8.hash(h);
                (if v == 0.0 { 0 } else { v.to_bits() }).hash(h);
            }
            Dimension::Percent(v) => {
                2u8.hash(h);
                (if v == 0.0 { 0 } else { v.to_bits() }).hash(h);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub display_none: bool,
    pub display_flex: bool,
    pub display_inline: bool,
    pub display_grid: bool,
    pub grid_cols: u16,
    pub col_span: u16,
    pub flex_direction: FlexDirection,
    pub flex_reverse: bool,
    pub align_items: AlignItems,
    pub align_self: Option<AlignItems>,
    pub justify_content: JustifyContent,
    pub text_align: TextAlign,
    pub text_transform: TextTransform,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub flex_wrap: bool,
    pub position_fixed: bool,
    pub position_absolute: bool,
    pub top: Option<Dimension>,
    pub right: Option<Dimension>,
    pub bottom: Option<Dimension>,
    pub left: Option<Dimension>,
    pub z_index: i32,
    pub gap: f32,
    pub gap_x: f32,
    pub gap_y: f32,
    pub padding: Edges,
    pub margin: Edges,
    /// `[top, right, bottom, left]` flags for `m-auto` / `mx-auto` / `ml-auto` / etc.
    pub margin_auto: [bool; 4],
    pub width: Dimension,
    pub min_width: Dimension,
    pub max_width: Option<f32>,
    pub height: Dimension,
    pub min_height: Dimension,
    pub max_height: Option<f32>,
    pub aspect_ratio: Option<f32>,
    pub background_color: Option<Color>,
    pub text_color: Color,
    pub font_size: f32,
    pub font_bold: bool,
    pub font_family: FontFamily,
    pub italic: bool,
    pub underline: bool,
    pub line_through: bool,
    pub line_height_mult: Option<f32>,
    pub line_height_px: Option<f32>,
    pub whitespace_nowrap: bool,
    pub truncate: bool,
    pub line_clamp: Option<u16>,
    pub has_text_color: bool,
    pub has_font_size: bool,
    pub has_font_weight: bool,
    pub has_font_family: bool,
    pub has_text_align: bool,
    pub has_text_transform: bool,
    pub has_line_height: bool,
    pub opacity: f32,
    pub border_radius: f32,
    pub border_width: f32,
    pub border_edges: Edges,
    pub border_color: Option<Color>,
    pub divide_x: f32,
    pub divide_y: f32,
    pub divide_color: Option<Color>,
    pub shadow_level: u8,
    pub ring_width: f32,
    pub ring_color: Option<Color>,
    pub overflow_hidden: bool,
    pub transition_ms: u32,
    pub animation_name: Option<String>,
    pub animation_duration_ms: u32,
    pub responsive_rules: Vec<(u16, String)>,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            display_none: false,
            display_flex: false,
            display_inline: false,
            display_grid: false,
            grid_cols: 1,
            col_span: 1,
            flex_direction: FlexDirection::Column,
            flex_reverse: false,
            align_items: AlignItems::Stretch,
            align_self: None,
            justify_content: JustifyContent::FlexStart,
            text_align: TextAlign::Left,
            text_transform: TextTransform::None,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_wrap: false,
            position_fixed: false,
            position_absolute: false,
            top: None,
            right: None,
            bottom: None,
            left: None,
            z_index: 0,
            gap: 0.0,
            gap_x: 0.0,
            gap_y: 0.0,
            padding: Edges::default(),
            margin: Edges::default(),
            margin_auto: [false; 4],
            width: Dimension::Auto,
            min_width: Dimension::Auto,
            max_width: None,
            height: Dimension::Auto,
            min_height: Dimension::Auto,
            max_height: None,
            aspect_ratio: None,
            background_color: None,
            text_color: Color::BLACK,
            font_size: 16.0,
            font_bold: false,
            font_family: FontFamily::Default,
            italic: false,
            underline: false,
            line_through: false,
            line_height_mult: None,
            line_height_px: None,
            whitespace_nowrap: false,
            truncate: false,
            line_clamp: None,
            has_text_color: false,
            has_font_size: false,
            has_font_weight: false,
            has_font_family: false,
            has_text_align: false,
            has_text_transform: false,
            has_line_height: false,
            opacity: 1.0,
            border_radius: 0.0,
            border_width: 0.0,
            border_edges: Edges::default(),
            border_color: None,
            divide_x: 0.0,
            divide_y: 0.0,
            divide_color: None,
            shadow_level: 0,
            ring_width: 0.0,
            ring_color: None,
            overflow_hidden: false,
            transition_ms: 0,
            animation_name: None,
            animation_duration_ms: 0,
            responsive_rules: Vec::new(),
        }
    }
}

impl Style {
    /// Deterministic fast structural hash of all layout/paint style fields for subtree caching.
    pub fn hash_into<H: std::hash::Hasher>(&self, h: &mut H) {
        use std::hash::Hash;
        fn q(v: f32) -> u32 {
            if v == 0.0 {
                0
            } else {
                v.to_bits()
            }
        }
        fn qopt(o: Option<f32>) -> u32 {
            match o {
                Some(v) => q(v) | 1,
                None => 0,
            }
        }
        fn dopt(o: Option<Dimension>, h: &mut impl std::hash::Hasher) {
            match o {
                Some(d) => {
                    1u8.hash(h);
                    d.hash_into(h);
                }
                None => 0u8.hash(h),
            }
        }
        self.display_none.hash(h);
        self.display_flex.hash(h);
        self.display_inline.hash(h);
        self.display_grid.hash(h);
        self.grid_cols.hash(h);
        self.col_span.hash(h);
        self.flex_direction.hash(h);
        self.flex_reverse.hash(h);
        self.align_items.hash(h);
        self.align_self.hash(h);
        self.justify_content.hash(h);
        self.text_align.hash(h);
        self.text_transform.hash(h);
        q(self.flex_grow).hash(h);
        q(self.flex_shrink).hash(h);
        self.flex_wrap.hash(h);
        self.position_fixed.hash(h);
        self.position_absolute.hash(h);
        dopt(self.top, h);
        dopt(self.right, h);
        dopt(self.bottom, h);
        dopt(self.left, h);
        self.z_index.hash(h);
        q(self.gap).hash(h);
        q(self.gap_x).hash(h);
        q(self.gap_y).hash(h);
        self.padding.hash_into(h);
        self.margin.hash_into(h);
        self.margin_auto.hash(h);
        self.width.hash_into(h);
        self.min_width.hash_into(h);
        qopt(self.max_width).hash(h);
        self.height.hash_into(h);
        self.min_height.hash_into(h);
        qopt(self.max_height).hash(h);
        qopt(self.aspect_ratio).hash(h);
        self.background_color.hash(h);
        self.text_color.hash(h);
        q(self.font_size).hash(h);
        self.font_bold.hash(h);
        self.font_family.hash(h);
        self.italic.hash(h);
        self.underline.hash(h);
        self.line_through.hash(h);
        qopt(self.line_height_mult).hash(h);
        qopt(self.line_height_px).hash(h);
        self.whitespace_nowrap.hash(h);
        self.truncate.hash(h);
        self.line_clamp.hash(h);
        self.has_text_color.hash(h);
        self.has_font_size.hash(h);
        self.has_font_weight.hash(h);
        self.has_font_family.hash(h);
        self.has_text_align.hash(h);
        self.has_text_transform.hash(h);
        self.has_line_height.hash(h);
        q(self.opacity).hash(h);
        q(self.border_radius).hash(h);
        q(self.border_width).hash(h);
        self.border_edges.hash_into(h);
        self.border_color.hash(h);
        q(self.divide_x).hash(h);
        q(self.divide_y).hash(h);
        self.divide_color.hash(h);
        self.shadow_level.hash(h);
        q(self.ring_width).hash(h);
        self.ring_color.hash(h);
        self.overflow_hidden.hash(h);
        self.transition_ms.hash(h);
        self.animation_name.hash(h);
        self.animation_duration_ms.hash(h);
        self.responsive_rules.hash(h);
    }
}

impl Style {
    pub fn for_tag(tag: &str) -> Self {
        let mut s = Self::default();
        match tag {
            "h1" => {
                s.font_size = 24.0;
                s.font_bold = true;
                s.has_font_size = true;
                s.has_font_weight = true;
            }
            "h2" => {
                s.font_size = 20.0;
                s.font_bold = true;
                s.has_font_size = true;
                s.has_font_weight = true;
            }
            "h3" => {
                s.font_size = 18.0;
                s.font_bold = true;
                s.has_font_size = true;
                s.has_font_weight = true;
            }
            "strong" | "b" => {
                s.font_bold = true;
                s.has_font_weight = true;
            }
            "em" | "i" => {
                s.italic = true;
            }
            "button" => {
                s.display_flex = true;
                s.flex_direction = FlexDirection::Row;
                s.align_items = AlignItems::Center;
                s.justify_content = JustifyContent::Center;
                s.text_align = TextAlign::Center;
                s.has_text_align = true;
                s.border_radius = 6.0;
                s.padding = Edges {
                    top: 8.0,
                    right: 14.0,
                    bottom: 8.0,
                    left: 14.0,
                };
            }
            "a" | "Link" => {
                s.display_flex = true;
                s.display_inline = true;
                s.flex_direction = FlexDirection::Row;
                s.align_items = AlignItems::Center;
            }
            "span" => {
                s.display_inline = true;
            }
            "main" | "section" | "div" | "nav" | "header" | "footer" | "form" | "ul" | "ol"
            | "li" | "label" => {
                s.display_flex = true;
                s.flex_direction = FlexDirection::Column;
            }
            "input" | "textarea" => {
                s.display_flex = true;
                s.flex_direction = FlexDirection::Row;
                s.align_items = AlignItems::Center;
            }
            _ => {}
        }
        s
    }

    pub fn resolve_for_viewport(&self, viewport_w: f32) -> Style {
        if self.responsive_rules.is_empty() {
            return self.clone();
        }
        let mut out = self.clone();
        for (min_w, token) in &self.responsive_rules {
            if viewport_w + 0.5 >= f32::from(*min_w) {
                apply_token(&mut out, token);
            }
        }
        out
    }

    pub fn inherit_from(&self, parent: &Style) -> Style {
        let mut out = self.clone();
        if !out.has_text_color && parent.has_text_color {
            out.text_color = parent.text_color;
            out.has_text_color = true;
        }
        if !out.has_font_size && parent.has_font_size {
            out.font_size = parent.font_size;
            out.has_font_size = true;
        }
        if !out.has_font_weight && parent.has_font_weight {
            out.font_bold = parent.font_bold;
            out.has_font_weight = true;
        }
        if !out.has_font_family && parent.has_font_family {
            out.font_family = parent.font_family.clone();
            out.has_font_family = true;
        }
        if !out.has_text_align && parent.has_text_align {
            out.text_align = parent.text_align;
            out.has_text_align = true;
        }
        if !out.has_text_transform && parent.has_text_transform {
            out.text_transform = parent.text_transform;
            out.has_text_transform = true;
        }
        if !out.has_line_height && parent.has_line_height {
            out.line_height_mult = parent.line_height_mult;
            out.line_height_px = parent.line_height_px;
            out.has_line_height = true;
        }
        out
    }

    pub fn apply_classes(&mut self, class_list: &str) {
        for raw_token in class_list.split_whitespace() {
            let token = raw_token.strip_prefix('!').unwrap_or(raw_token);
            if let Some((prefix, rest)) = token.rsplit_once(':') {
                // Evaluate responsive breakpoint chains (`sm:`, `md:`, `lg:`, `xl:`, `2xl:`)
                // against live viewport width; skip hover/focus/dark/etc. on static native pass.
                let mut min_bp: Option<u16> = None;
                let mut skip = false;
                for variant in prefix.split(':') {
                    match breakpoint_min_width(variant) {
                        Some(w) => {
                            min_bp = Some(min_bp.map_or(w, |cur| cur.max(w)));
                        }
                        None => {
                            skip = true;
                            break;
                        }
                    }
                }
                if !skip {
                    if let Some(w) = min_bp {
                        self.responsive_rules.push((w, rest.to_string()));
                    }
                }
                continue;
            }
            apply_token(self, token);
        }
    }
}

fn breakpoint_min_width(variant: &str) -> Option<u16> {
    match variant {
        "sm" => Some(640),
        "md" => Some(768),
        "lg" => Some(1024),
        "xl" => Some(1280),
        "2xl" => Some(1536),
        _ => None,
    }
}

const STYLE_CACHE_CAP: usize = 512;

struct StyleCacheEntry {
    tag: String,
    classes: String,
    style: Style,
}

struct BoundedStyleCache {
    buckets: HashMap<u64, Vec<StyleCacheEntry>>,
    order: VecDeque<u64>,
    len: usize,
}

impl BoundedStyleCache {
    fn new() -> Self {
        Self {
            buckets: HashMap::with_capacity(64),
            order: VecDeque::with_capacity(64),
            len: 0,
        }
    }

    fn get(&self, hash: u64, tag: &str, classes: &str) -> Option<Style> {
        let bucket = self.buckets.get(&hash)?;
        bucket
            .iter()
            .find(|e| e.tag == tag && e.classes == classes)
            .map(|e| e.style.clone())
    }

    fn insert(&mut self, hash: u64, tag: &str, classes: &str, style: Style) {
        if self.len >= STYLE_CACHE_CAP {
            if let Some(old_h) = self.order.pop_front() {
                if let Some(bucket) = self.buckets.get_mut(&old_h) {
                    if !bucket.is_empty() {
                        bucket.remove(0);
                        self.len = self.len.saturating_sub(1);
                    }
                    if bucket.is_empty() {
                        self.buckets.remove(&old_h);
                    }
                }
            }
        }
        self.buckets.entry(hash).or_default().push(StyleCacheEntry {
            tag: tag.to_string(),
            classes: classes.to_string(),
            style,
        });
        self.order.push_back(hash);
        self.len += 1;
    }
}

thread_local! {
    static STYLE_PARSE_CACHE: RefCell<BoundedStyleCache> = RefCell::new(BoundedStyleCache::new());
}

fn hash_tag_classes(tag: &str, classes: &str) -> u64 {
    let mut h = DefaultHasher::new();
    tag.hash(&mut h);
    classes.hash(&mut h);
    h.finish()
}

pub fn parse_class_list(class_list: &str) -> Style {
    parse_tag_with_classes("", class_list)
}

pub fn parse_tag_with_classes(tag: &str, class_list: &str) -> Style {
    let h = hash_tag_classes(tag, class_list);
    if let Some(hit) = STYLE_PARSE_CACHE.with(|c| c.borrow().get(h, tag, class_list)) {
        return hit;
    }
    let mut style = if tag.is_empty() {
        Style::default()
    } else {
        Style::for_tag(tag)
    };
    style.apply_classes(class_list);
    STYLE_PARSE_CACHE.with(|c| c.borrow_mut().insert(h, tag, class_list, style.clone()));
    style
}

fn set_uniform_border(s: &mut Style, width: f32) {
    s.border_width = width;
    s.border_edges = Edges::all(width);
    if width > 0.0 && s.border_color.is_none() {
        s.border_color = Some(Color::rgb(203, 213, 225));
    }
}

fn set_side_border(s: &mut Style, top: bool, right: bool, bottom: bool, left: bool, width: f32) {
    if top {
        s.border_edges.top = width;
    }
    if right {
        s.border_edges.right = width;
    }
    if bottom {
        s.border_edges.bottom = width;
    }
    if left {
        s.border_edges.left = width;
    }
    s.border_width = s.border_edges.max_edge();
    if width > 0.0 && s.border_color.is_none() {
        s.border_color = Some(Color::rgb(203, 213, 225));
    }
}

fn apply_token(s: &mut Style, token: &str) {
    match token {
        "hidden" => s.display_none = true,
        "block" => {
            s.display_none = false;
            s.display_flex = true;
            s.display_grid = false;
            s.display_inline = false;
            s.flex_direction = FlexDirection::Column;
        }
        "inline-block" | "inline" => {
            s.display_none = false;
            s.display_flex = true;
            s.display_grid = false;
            s.display_inline = true;
            s.flex_direction = FlexDirection::Row;
        }
        "flex" => {
            s.display_none = false;
            s.display_flex = true;
            s.display_grid = false;
            s.display_inline = false;
            s.flex_direction = FlexDirection::Row;
            s.flex_reverse = false;
        }
        "inline-flex" => {
            s.display_none = false;
            s.display_flex = true;
            s.display_grid = false;
            s.display_inline = true;
            s.flex_direction = FlexDirection::Row;
            s.flex_reverse = false;
        }
        "flex-row" => {
            s.display_none = false;
            s.display_flex = true;
            s.display_grid = false;
            s.flex_direction = FlexDirection::Row;
            s.flex_reverse = false;
        }
        "flex-row-reverse" => {
            s.display_none = false;
            s.display_flex = true;
            s.display_grid = false;
            s.flex_direction = FlexDirection::Row;
            s.flex_reverse = true;
        }
        "flex-col" => {
            s.display_none = false;
            s.display_flex = true;
            s.display_grid = false;
            s.flex_direction = FlexDirection::Column;
            s.flex_reverse = false;
        }
        "flex-col-reverse" => {
            s.display_none = false;
            s.display_flex = true;
            s.display_grid = false;
            s.flex_direction = FlexDirection::Column;
            s.flex_reverse = true;
        }
        "grid" | "inline-grid" => {
            s.display_none = false;
            s.display_flex = false;
            s.display_grid = true;
            s.display_inline = token == "inline-grid";
            if s.grid_cols == 0 {
                s.grid_cols = 1;
            }
        }
        "flex-wrap" => s.flex_wrap = true,
        "flex-nowrap" => s.flex_wrap = false,
        "flex-1" => {
            s.flex_grow = 1.0;
            s.flex_shrink = 1.0;
        }
        "flex-auto" => {
            s.flex_grow = 1.0;
            s.flex_shrink = 1.0;
        }
        "flex-initial" => {
            s.flex_grow = 0.0;
            s.flex_shrink = 1.0;
        }
        "flex-none" => {
            s.flex_grow = 0.0;
            s.flex_shrink = 0.0;
        }
        "grow" => s.flex_grow = 1.0,
        "grow-0" => s.flex_grow = 0.0,
        "shrink" => s.flex_shrink = 1.0,
        "shrink-0" | "flex-shrink-0" => s.flex_shrink = 0.0,
        "relative" => {
            s.position_fixed = false;
            s.position_absolute = false;
        }
        "fixed" => {
            s.position_fixed = true;
            s.position_absolute = false;
        }
        "absolute" => {
            s.position_absolute = true;
            s.position_fixed = false;
        }
        "sticky" => {
            s.position_fixed = false;
            s.position_absolute = false;
        }
        "items-start" => s.align_items = AlignItems::FlexStart,
        "items-center" => s.align_items = AlignItems::Center,
        "items-end" => s.align_items = AlignItems::FlexEnd,
        "items-stretch" => s.align_items = AlignItems::Stretch,
        "items-baseline" => s.align_items = AlignItems::FlexStart,
        "self-auto" => s.align_self = None,
        "self-start" => s.align_self = Some(AlignItems::FlexStart),
        "self-center" => s.align_self = Some(AlignItems::Center),
        "self-end" => s.align_self = Some(AlignItems::FlexEnd),
        "self-stretch" => s.align_self = Some(AlignItems::Stretch),
        "justify-start" => s.justify_content = JustifyContent::FlexStart,
        "justify-center" => s.justify_content = JustifyContent::Center,
        "justify-end" => s.justify_content = JustifyContent::FlexEnd,
        "justify-between" => s.justify_content = JustifyContent::SpaceBetween,
        "justify-around" => s.justify_content = JustifyContent::SpaceAround,
        "justify-evenly" => s.justify_content = JustifyContent::SpaceEvenly,
        "text-left" | "text-start" => {
            s.text_align = TextAlign::Left;
            s.has_text_align = true;
        }
        "text-center" => {
            s.text_align = TextAlign::Center;
            s.has_text_align = true;
        }
        "text-right" | "text-end" => {
            s.text_align = TextAlign::Right;
            s.has_text_align = true;
        }
        "uppercase" => {
            s.text_transform = TextTransform::Uppercase;
            s.has_text_transform = true;
        }
        "lowercase" => {
            s.text_transform = TextTransform::Lowercase;
            s.has_text_transform = true;
        }
        "capitalize" => {
            s.text_transform = TextTransform::Capitalize;
            s.has_text_transform = true;
        }
        "normal-case" => {
            s.text_transform = TextTransform::None;
            s.has_text_transform = true;
        }
        "italic" => s.italic = true,
        "not-italic" => s.italic = false,
        "underline" => s.underline = true,
        "line-through" => s.line_through = true,
        "no-underline" => {
            s.underline = false;
            s.line_through = false;
        }
        "whitespace-nowrap" => s.whitespace_nowrap = true,
        "whitespace-normal" => s.whitespace_nowrap = false,
        "truncate" => {
            s.truncate = true;
            s.whitespace_nowrap = true;
            s.overflow_hidden = true;
        }
        "overflow-hidden" | "overflow-clip" | "overflow-x-hidden" | "overflow-y-hidden" => {
            s.overflow_hidden = true;
        }
        "overflow-visible" | "overflow-auto" | "overflow-scroll" | "overflow-x-auto"
        | "overflow-y-auto" => {
            s.overflow_hidden = false;
        }
        "m-auto" => s.margin_auto = [true; 4],
        "mx-auto" => {
            s.margin_auto[1] = true;
            s.margin_auto[3] = true;
        }
        "my-auto" => {
            s.margin_auto[0] = true;
            s.margin_auto[2] = true;
        }
        "mt-auto" => s.margin_auto[0] = true,
        "mr-auto" => s.margin_auto[1] = true,
        "mb-auto" => s.margin_auto[2] = true,
        "ml-auto" => s.margin_auto[3] = true,
        "font-bold" | "font-semibold" | "font-extrabold" | "font-black" => {
            s.font_bold = true;
            s.has_font_weight = true;
        }
        "font-normal" | "font-medium" | "font-light" | "font-extralight" | "font-thin" => {
            s.font_bold = false;
            s.has_font_weight = true;
        }
        "font-mono" => {
            s.font_family = FontFamily::Mono;
            s.has_font_family = true;
        }
        "font-sans" => {
            s.font_family = FontFamily::Sans;
            s.has_font_family = true;
        }
        "font-serif" => {
            s.font_family = FontFamily::Serif;
            s.has_font_family = true;
        }
        "font-display" | "font-custom" | "font-default" => {
            s.font_family = FontFamily::Default;
            s.has_font_family = true;
        }
        "aspect-square" => s.aspect_ratio = Some(1.0),
        "aspect-video" => s.aspect_ratio = Some(16.0 / 9.0),
        "aspect-auto" => s.aspect_ratio = None,
        "rounded-none" => s.border_radius = 0.0,
        "rounded-xs" | "rounded-sm" => s.border_radius = 2.0,
        "rounded" => s.border_radius = 4.0,
        "rounded-md" => s.border_radius = 6.0,
        "rounded-lg" => s.border_radius = 8.0,
        "rounded-xl" => s.border_radius = 12.0,
        "rounded-2xl" => s.border_radius = 16.0,
        "rounded-3xl" => s.border_radius = 24.0,
        "rounded-full" => s.border_radius = 9999.0,
        "border-0" => set_uniform_border(s, 0.0),
        "border" => set_uniform_border(s, 1.0),
        "border-2" => set_uniform_border(s, 2.0),
        "border-4" => set_uniform_border(s, 4.0),
        "border-8" => set_uniform_border(s, 8.0),
        "border-t" => set_side_border(s, true, false, false, false, 1.0),
        "border-r" => set_side_border(s, false, true, false, false, 1.0),
        "border-b" => set_side_border(s, false, false, true, false, 1.0),
        "border-l" => set_side_border(s, false, false, false, true, 1.0),
        "border-x" => set_side_border(s, false, true, false, true, 1.0),
        "border-y" => set_side_border(s, true, false, true, false, 1.0),
        "border-t-0" => set_side_border(s, true, false, false, false, 0.0),
        "border-r-0" => set_side_border(s, false, true, false, false, 0.0),
        "border-b-0" => set_side_border(s, false, false, true, false, 0.0),
        "border-l-0" => set_side_border(s, false, false, false, true, 0.0),
        "border-t-2" => set_side_border(s, true, false, false, false, 2.0),
        "border-r-2" => set_side_border(s, false, true, false, false, 2.0),
        "border-b-2" => set_side_border(s, false, false, true, false, 2.0),
        "border-l-2" => set_side_border(s, false, false, false, true, 2.0),
        "divide-y" => {
            s.divide_y = 1.0;
            if s.divide_color.is_none() {
                s.divide_color = Some(Color::rgb(226, 232, 240));
            }
        }
        "divide-y-2" => {
            s.divide_y = 2.0;
            if s.divide_color.is_none() {
                s.divide_color = Some(Color::rgb(226, 232, 240));
            }
        }
        "divide-y-0" => s.divide_y = 0.0,
        "divide-x" => {
            s.divide_x = 1.0;
            if s.divide_color.is_none() {
                s.divide_color = Some(Color::rgb(226, 232, 240));
            }
        }
        "divide-x-2" => {
            s.divide_x = 2.0;
            if s.divide_color.is_none() {
                s.divide_color = Some(Color::rgb(226, 232, 240));
            }
        }
        "divide-x-0" => s.divide_x = 0.0,
        "shadow-none" => s.shadow_level = 0,
        "shadow-2xs" | "shadow-xs" | "shadow-sm" => s.shadow_level = 1,
        "shadow" | "shadow-md" => s.shadow_level = 2,
        "shadow-lg" => s.shadow_level = 3,
        "shadow-xl" | "shadow-2xl" => s.shadow_level = 4,
        "ring-0" => s.ring_width = 0.0,
        "ring" | "ring-1" => {
            s.ring_width = 1.0;
            if s.ring_color.is_none() {
                s.ring_color = Some(Color::rgba(59, 130, 246, 128));
            }
        }
        "ring-2" => {
            s.ring_width = 2.0;
            if s.ring_color.is_none() {
                s.ring_color = Some(Color::rgba(59, 130, 246, 128));
            }
        }
        "ring-4" => {
            s.ring_width = 4.0;
            if s.ring_color.is_none() {
                s.ring_color = Some(Color::rgba(59, 130, 246, 128));
            }
        }
        "leading-none" => {
            s.line_height_mult = Some(1.0);
            s.line_height_px = None;
            s.has_line_height = true;
        }
        "leading-tight" => {
            s.line_height_mult = Some(1.25);
            s.line_height_px = None;
            s.has_line_height = true;
        }
        "leading-snug" => {
            s.line_height_mult = Some(1.375);
            s.line_height_px = None;
            s.has_line_height = true;
        }
        "leading-normal" => {
            s.line_height_mult = Some(1.5);
            s.line_height_px = None;
            s.has_line_height = true;
        }
        "leading-relaxed" => {
            s.line_height_mult = Some(1.625);
            s.line_height_px = None;
            s.has_line_height = true;
        }
        "leading-loose" => {
            s.line_height_mult = Some(2.0);
            s.line_height_px = None;
            s.has_line_height = true;
        }
        "w-full" | "w-screen" | "w-dvw" | "w-svw" | "w-lvw" => s.width = Dimension::Percent(100.0),
        "w-auto" | "w-fit" | "w-min" | "w-max" => s.width = Dimension::Auto,
        "h-full" | "h-screen" | "h-dvh" | "h-svh" | "h-lvh" => s.height = Dimension::Percent(100.0),
        "h-auto" | "h-fit" | "h-min" | "h-max" => s.height = Dimension::Auto,
        "min-h-screen" | "min-h-full" | "min-h-dvh" | "min-h-svh" | "min-h-lvh" => {
            s.min_height = Dimension::Percent(100.0);
        }
        "min-w-full" => s.min_width = Dimension::Percent(100.0),
        "min-w-0" => s.min_width = Dimension::Px(0.0),
        "min-h-0" => s.min_height = Dimension::Px(0.0),
        "col-span-full" => s.col_span = u16::MAX,
        "grid-cols-none" => s.grid_cols = 1,
        _ => apply_prefixed_token(s, token),
    }
}

fn apply_prefixed_token(s: &mut Style, token: &str) {
    if let Some(neg) = token.strip_prefix('-') {
        apply_negative_token(s, neg);
        return;
    }

    if let Some(val) = token.strip_prefix("p-").and_then(parse_spacing) {
        s.padding = Edges::all(val);
    } else if let Some(val) = token.strip_prefix("px-").and_then(parse_spacing) {
        s.padding.left = val;
        s.padding.right = val;
    } else if let Some(val) = token.strip_prefix("py-").and_then(parse_spacing) {
        s.padding.top = val;
        s.padding.bottom = val;
    } else if let Some(val) = token.strip_prefix("pt-").and_then(parse_spacing) {
        s.padding.top = val;
    } else if let Some(val) = token.strip_prefix("pb-").and_then(parse_spacing) {
        s.padding.bottom = val;
    } else if let Some(val) = token
        .strip_prefix("pl-")
        .or_else(|| token.strip_prefix("ps-"))
        .and_then(parse_spacing)
    {
        s.padding.left = val;
    } else if let Some(val) = token
        .strip_prefix("pr-")
        .or_else(|| token.strip_prefix("pe-"))
        .and_then(parse_spacing)
    {
        s.padding.right = val;
    } else if let Some(val) = token.strip_prefix("m-").and_then(parse_spacing) {
        s.margin = Edges::all(val);
    } else if let Some(val) = token.strip_prefix("mx-").and_then(parse_spacing) {
        s.margin.left = val;
        s.margin.right = val;
    } else if let Some(val) = token.strip_prefix("my-").and_then(parse_spacing) {
        s.margin.top = val;
        s.margin.bottom = val;
    } else if let Some(val) = token.strip_prefix("mt-").and_then(parse_spacing) {
        s.margin.top = val;
    } else if let Some(val) = token.strip_prefix("mb-").and_then(parse_spacing) {
        s.margin.bottom = val;
    } else if let Some(val) = token
        .strip_prefix("ml-")
        .or_else(|| token.strip_prefix("ms-"))
        .and_then(parse_spacing)
    {
        s.margin.left = val;
    } else if let Some(val) = token
        .strip_prefix("mr-")
        .or_else(|| token.strip_prefix("me-"))
        .and_then(parse_spacing)
    {
        s.margin.right = val;
    } else if let Some(val) = token.strip_prefix("gap-x-").and_then(parse_spacing) {
        s.gap_x = val;
    } else if let Some(val) = token.strip_prefix("gap-y-").and_then(parse_spacing) {
        s.gap_y = val;
    } else if let Some(val) = token.strip_prefix("gap-").and_then(parse_spacing) {
        s.gap = val;
        s.gap_x = val;
        s.gap_y = val;
    } else if let Some(val) = token.strip_prefix("space-x-").and_then(parse_spacing) {
        s.gap = val;
        s.gap_x = val;
    } else if let Some(val) = token.strip_prefix("space-y-").and_then(parse_spacing) {
        s.gap = val;
        s.gap_y = val;
    } else if let Some(cols) = token
        .strip_prefix("grid-cols-")
        .and_then(parse_u16_or_bracket)
    {
        s.grid_cols = cols.max(1);
    } else if let Some(span) = token
        .strip_prefix("col-span-")
        .and_then(parse_u16_or_bracket)
    {
        s.col_span = span.max(1);
    } else if let Some(dim) = token.strip_prefix("inset-x-").and_then(parse_dimension) {
        s.left = Some(dim);
        s.right = Some(dim);
    } else if let Some(dim) = token.strip_prefix("inset-y-").and_then(parse_dimension) {
        s.top = Some(dim);
        s.bottom = Some(dim);
    } else if let Some(dim) = token.strip_prefix("inset-").and_then(parse_dimension) {
        s.top = Some(dim);
        s.right = Some(dim);
        s.bottom = Some(dim);
        s.left = Some(dim);
    } else if let Some(dim) = token.strip_prefix("top-").and_then(parse_dimension) {
        s.top = Some(dim);
    } else if let Some(dim) = token.strip_prefix("right-").and_then(parse_dimension) {
        s.right = Some(dim);
    } else if let Some(dim) = token.strip_prefix("bottom-").and_then(parse_dimension) {
        s.bottom = Some(dim);
    } else if let Some(dim) = token.strip_prefix("left-").and_then(parse_dimension) {
        s.left = Some(dim);
    } else if let Some(z) = token.strip_prefix("z-").and_then(parse_i32_or_bracket) {
        s.z_index = z;
    } else if let Some(val) = token.strip_prefix("w-").and_then(parse_dimension) {
        s.width = val;
    } else if let Some(val) = token.strip_prefix("h-").and_then(parse_dimension) {
        s.height = val;
    } else if let Some(val) = token.strip_prefix("size-").and_then(parse_dimension) {
        s.width = val;
        s.height = val;
    } else if let Some(val) = token.strip_prefix("min-w-").and_then(parse_dimension) {
        s.min_width = val;
    } else if let Some(val) = token.strip_prefix("min-h-").and_then(parse_dimension) {
        s.min_height = val;
    } else if let Some(raw_max) = token.strip_prefix("max-w-") {
        if raw_max == "none" || raw_max == "full" {
            s.max_width = None;
        } else if let Some(val) = parse_max_width(raw_max) {
            s.max_width = Some(val);
            if s.width == Dimension::Auto {
                s.width = Dimension::Percent(100.0);
            }
        }
    } else if let Some(raw_max_h) = token.strip_prefix("max-h-") {
        if raw_max_h == "none" || raw_max_h == "full" {
            s.max_height = None;
        } else if let Some(val) = parse_spacing(raw_max_h) {
            s.max_height = Some(val);
        }
    } else if let Some(op) = token.strip_prefix("opacity-").and_then(parse_opacity) {
        s.opacity = op;
    } else if let Some(val) = token
        .strip_prefix("rounded-tl-")
        .or_else(|| token.strip_prefix("rounded-tr-"))
        .or_else(|| token.strip_prefix("rounded-bl-"))
        .or_else(|| token.strip_prefix("rounded-br-"))
        .or_else(|| token.strip_prefix("rounded-t-"))
        .or_else(|| token.strip_prefix("rounded-b-"))
        .or_else(|| token.strip_prefix("rounded-l-"))
        .or_else(|| token.strip_prefix("rounded-r-"))
        .or_else(|| token.strip_prefix("rounded-"))
        .and_then(parse_radius_value)
    {
        s.border_radius = val;
    } else if let Some(val) = token.strip_prefix("border-").and_then(parse_arbitrary_len) {
        set_uniform_border(s, val);
    } else if let Some(color) = token.strip_prefix("divide-").and_then(parse_color) {
        s.divide_color = Some(color);
    } else if let Some(color) = token.strip_prefix("ring-").and_then(parse_color) {
        s.ring_color = Some(color);
    } else if let Some(color) = token.strip_prefix("bg-").and_then(parse_color) {
        s.background_color = Some(color);
    } else if let Some(rest) = token.strip_prefix("text-") {
        apply_text_token(s, rest);
    } else if let Some(raw_font) = token.strip_prefix("font-[") {
        if let Some(inner) = raw_font.strip_suffix(']') {
            let clean = inner
                .trim_matches(|c| c == '\'' || c == '"')
                .replace('_', " ")
                .trim()
                .to_string();
            if !clean.is_empty() {
                s.font_family = FontFamily::Custom(clean);
                s.has_font_family = true;
            }
        }
    } else if let Some(font_slug) = token.strip_prefix("font-") {
        if !matches!(
            font_slug,
            "thin"
                | "extralight"
                | "light"
                | "normal"
                | "medium"
                | "semibold"
                | "bold"
                | "extrabold"
                | "black"
                | "sans"
                | "serif"
                | "mono"
                | "display"
                | "custom"
                | "default"
                | "stretch"
                | "tabular-nums"
                | "oldstyle-nums"
                | "lining-nums"
                | "proportional-nums"
                | "slashed-zero"
        ) && !font_slug.is_empty()
        {
            s.font_family = FontFamily::Custom(font_slug.to_string());
            s.has_font_family = true;
        }
    } else if let Some(val) = token.strip_prefix("leading-").and_then(parse_line_height) {
        match val {
            LineHeightValue::Multiplier(m) => {
                s.line_height_mult = Some(m);
                s.line_height_px = None;
            }
            LineHeightValue::Px(px) => {
                s.line_height_px = Some(px);
                s.line_height_mult = None;
            }
        }
        s.has_line_height = true;
    } else if let Some(n) = token
        .strip_prefix("line-clamp-")
        .and_then(parse_u16_or_bracket)
    {
        s.line_clamp = Some(n.max(1));
    } else if let Some(ratio) = token.strip_prefix("aspect-").and_then(parse_aspect_ratio) {
        s.aspect_ratio = Some(ratio);
    } else if let Some(color) = token.strip_prefix("border-").and_then(parse_color) {
        s.border_color = Some(color);
    }
}

fn apply_negative_token(s: &mut Style, neg: &str) {
    if let Some(val) = neg.strip_prefix("m-").and_then(parse_spacing) {
        s.margin = Edges::all(-val);
    } else if let Some(val) = neg.strip_prefix("mx-").and_then(parse_spacing) {
        s.margin.left = -val;
        s.margin.right = -val;
    } else if let Some(val) = neg.strip_prefix("my-").and_then(parse_spacing) {
        s.margin.top = -val;
        s.margin.bottom = -val;
    } else if let Some(val) = neg.strip_prefix("mt-").and_then(parse_spacing) {
        s.margin.top = -val;
    } else if let Some(val) = neg.strip_prefix("mb-").and_then(parse_spacing) {
        s.margin.bottom = -val;
    } else if let Some(val) = neg
        .strip_prefix("ml-")
        .or_else(|| neg.strip_prefix("ms-"))
        .and_then(parse_spacing)
    {
        s.margin.left = -val;
    } else if let Some(val) = neg
        .strip_prefix("mr-")
        .or_else(|| neg.strip_prefix("me-"))
        .and_then(parse_spacing)
    {
        s.margin.right = -val;
    } else if let Some(Dimension::Px(px)) = neg.strip_prefix("top-").and_then(parse_dimension) {
        s.top = Some(Dimension::Px(-px));
    } else if let Some(Dimension::Px(px)) = neg.strip_prefix("right-").and_then(parse_dimension) {
        s.right = Some(Dimension::Px(-px));
    } else if let Some(Dimension::Px(px)) = neg.strip_prefix("bottom-").and_then(parse_dimension) {
        s.bottom = Some(Dimension::Px(-px));
    } else if let Some(Dimension::Px(px)) = neg.strip_prefix("left-").and_then(parse_dimension) {
        s.left = Some(Dimension::Px(-px));
    } else if let Some(z) = neg.strip_prefix("z-").and_then(parse_i32_or_bracket) {
        s.z_index = -z;
    }
}

fn apply_text_token(s: &mut Style, rest: &str) {
    let (size_part, lh_part) = if let Some((sz, lh)) = rest.split_once('/') {
        if parse_text_size(sz).is_some() {
            (sz, Some(lh))
        } else {
            (rest, None)
        }
    } else {
        (rest, None)
    };

    if let Some(px) = parse_text_size(size_part) {
        s.font_size = px;
        s.has_font_size = true;
        if let Some(lh) = lh_part.and_then(parse_line_height) {
            match lh {
                LineHeightValue::Multiplier(m) => {
                    s.line_height_mult = Some(m);
                    s.line_height_px = None;
                }
                LineHeightValue::Px(lh_px) => {
                    s.line_height_px = Some(lh_px);
                    s.line_height_mult = None;
                }
            }
            s.has_line_height = true;
        }
        return;
    }

    if let Some(color) = parse_color(rest) {
        s.text_color = color;
        s.has_text_color = true;
    }
}

fn parse_text_size(raw: &str) -> Option<f32> {
    match raw {
        "xs" => Some(12.0),
        "sm" => Some(14.0),
        "base" => Some(16.0),
        "lg" => Some(18.0),
        "xl" => Some(20.0),
        "2xl" => Some(24.0),
        "3xl" => Some(30.0),
        "4xl" => Some(36.0),
        "5xl" => Some(48.0),
        "6xl" => Some(60.0),
        "7xl" => Some(72.0),
        "8xl" => Some(96.0),
        "9xl" => Some(128.0),
        other => parse_arbitrary_len(other),
    }
}

enum LineHeightValue {
    Multiplier(f32),
    Px(f32),
}

fn parse_line_height(raw: &str) -> Option<LineHeightValue> {
    match raw {
        "none" => Some(LineHeightValue::Multiplier(1.0)),
        "tight" => Some(LineHeightValue::Multiplier(1.25)),
        "snug" => Some(LineHeightValue::Multiplier(1.375)),
        "normal" => Some(LineHeightValue::Multiplier(1.5)),
        "relaxed" => Some(LineHeightValue::Multiplier(1.625)),
        "loose" => Some(LineHeightValue::Multiplier(2.0)),
        other => {
            if let Some(px) = parse_arbitrary_len(other) {
                Some(LineHeightValue::Px(px))
            } else if let Ok(n) = other.parse::<f32>() {
                Some(LineHeightValue::Px(n * 4.0))
            } else {
                None
            }
        }
    }
}

fn parse_max_width(raw: &str) -> Option<f32> {
    match raw {
        "0" => Some(0.0),
        "3xs" => Some(256.0),
        "2xs" => Some(288.0),
        "xs" => Some(320.0),
        "sm" => Some(384.0),
        "md" => Some(448.0),
        "lg" => Some(512.0),
        "xl" => Some(576.0),
        "2xl" => Some(672.0),
        "3xl" => Some(768.0),
        "4xl" => Some(896.0),
        "5xl" => Some(1024.0),
        "6xl" => Some(1152.0),
        "7xl" => Some(1280.0),
        "8xl" => Some(1440.0),
        "prose" => Some(650.0),
        "screen-sm" => Some(640.0),
        "screen-md" => Some(768.0),
        "screen-lg" => Some(1024.0),
        "screen-xl" => Some(1280.0),
        "screen-2xl" => Some(1536.0),
        other => parse_arbitrary_len(other).or_else(|| parse_spacing(other)),
    }
}

fn parse_opacity(raw: &str) -> Option<f32> {
    if let Some(inner) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if let Some(pct) = inner.strip_suffix('%') {
            return pct.parse::<f32>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0));
        }
        return inner.parse::<f32>().ok().map(|v| v.clamp(0.0, 1.0));
    }
    raw.parse::<f32>()
        .ok()
        .map(|pct| (pct / 100.0).clamp(0.0, 1.0))
}

fn parse_u16_or_bracket(raw: &str) -> Option<u16> {
    if let Some(inner) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return inner.parse::<u16>().ok();
    }
    raw.parse::<u16>().ok()
}

fn parse_i32_or_bracket(raw: &str) -> Option<i32> {
    if let Some(inner) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return inner.parse::<i32>().ok();
    }
    raw.parse::<i32>().ok()
}

fn parse_aspect_ratio(raw: &str) -> Option<f32> {
    let inner = raw
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw);
    if let Some((a, b)) = inner.split_once('/') {
        let num = a.trim().parse::<f32>().ok()?;
        let den = b.trim().parse::<f32>().ok()?;
        if den > 0.0 {
            return Some(num / den);
        }
    }
    inner.parse::<f32>().ok().filter(|v| *v > 0.0)
}

fn parse_radius_value(raw: &str) -> Option<f32> {
    match raw {
        "none" => Some(0.0),
        "xs" | "sm" => Some(2.0),
        "md" => Some(6.0),
        "lg" => Some(8.0),
        "xl" => Some(12.0),
        "2xl" => Some(16.0),
        "3xl" => Some(24.0),
        "full" => Some(9999.0),
        other => parse_arbitrary_len(other),
    }
}

fn parse_dimension(raw: &str) -> Option<Dimension> {
    if raw == "full" || raw == "screen" {
        return Some(Dimension::Percent(100.0));
    }
    if let Some((num_s, den_s)) = raw.split_once('/') {
        if let (Ok(num), Ok(den)) = (num_s.parse::<f32>(), den_s.parse::<f32>()) {
            if den > 0.0 {
                return Some(Dimension::Percent((num / den) * 100.0));
            }
        }
    }
    if let Some(inner) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if let Some(pct) = inner.strip_suffix('%') {
            return pct.parse::<f32>().ok().map(Dimension::Percent);
        }
        if let Some(vw) = inner
            .strip_suffix("vw")
            .or_else(|| inner.strip_suffix("vh"))
        {
            return vw.parse::<f32>().ok().map(Dimension::Percent);
        }
    }
    parse_spacing(raw).map(Dimension::Px)
}

fn parse_arbitrary_len(raw: &str) -> Option<f32> {
    let inner = raw.strip_prefix('[')?.strip_suffix(']')?;
    if let Some(px) = inner.strip_suffix("px") {
        return px.parse::<f32>().ok();
    }
    if let Some(rem) = inner.strip_suffix("rem") {
        return rem.parse::<f32>().ok().map(|r| r * 16.0);
    }
    if let Some(em) = inner.strip_suffix("em") {
        return em.parse::<f32>().ok().map(|e| e * 16.0);
    }
    inner.parse::<f32>().ok()
}

fn parse_spacing(raw: &str) -> Option<f32> {
    if raw == "px" {
        return Some(1.0);
    }
    if let Some(px) = parse_arbitrary_len(raw) {
        return Some(px);
    }
    raw.parse::<f32>().ok().map(|n| n * 4.0)
}

pub fn parse_color(name: &str) -> Option<Color> {
    let (base_name, alpha_opt) = if let Some((c, a)) = name.split_once('/') {
        let opacity = parse_opacity(a)?;
        (c, Some((opacity * 255.0).round() as u8))
    } else {
        (name, None)
    };

    let mut color = parse_base_color(base_name)?;
    if let Some(a) = alpha_opt {
        color.a = a;
    }
    Some(color)
}

fn parse_base_color(name: &str) -> Option<Color> {
    if let Some(hex) = name.strip_prefix("[#").and_then(|s| s.strip_suffix(']')) {
        if hex.len() == 8 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            return Some(Color::rgba(r, g, b, a));
        }
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some(Color::rgb(r, g, b));
        }
        if hex.len() == 4 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            let a = u8::from_str_radix(&hex[3..4], 16).ok()? * 17;
            return Some(Color::rgba(r, g, b, a));
        }
        if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some(Color::rgb(r, g, b));
        }
    }

    if let Some(rgb_inner) = name
        .strip_prefix("[rgb(")
        .and_then(|s| s.strip_suffix(")]"))
    {
        let parts: Vec<u8> = rgb_inner
            .split(',')
            .filter_map(|p| p.trim().parse::<u8>().ok())
            .collect();
        if parts.len() == 3 {
            return Some(Color::rgb(parts[0], parts[1], parts[2]));
        }
    }

    if let Some(rgba_inner) = name
        .strip_prefix("[rgba(")
        .and_then(|s| s.strip_suffix(")]"))
    {
        let parts: Vec<&str> = rgba_inner.split(',').map(str::trim).collect();
        if parts.len() == 4 {
            let r = parts[0].parse::<u8>().ok()?;
            let g = parts[1].parse::<u8>().ok()?;
            let b = parts[2].parse::<u8>().ok()?;
            let a_f = parts[3].parse::<f32>().ok()?.clamp(0.0, 1.0);
            return Some(Color::rgba(r, g, b, (a_f * 255.0).round() as u8));
        }
    }

    match name {
        "white" => return Some(Color::WHITE),
        "black" => return Some(Color::rgb(0, 0, 0)),
        "transparent" => return Some(Color::TRANSPARENT),
        _ => {}
    }

    let (family, shade) = name.rsplit_once('-')?;
    let shade: u16 = shade.parse().ok()?;
    palette_color(family, shade)
}

const SHADE_INDEXES: [u16; 11] = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950];

fn shade_idx(shade: u16) -> Option<usize> {
    SHADE_INDEXES.iter().position(|&s| s == shade)
}

fn palette_color(family: &str, shade: u16) -> Option<Color> {
    let idx = shade_idx(shade)?;
    let scale: &[(u8, u8, u8); 11] = match family {
        "slate" => &[
            (248, 250, 252),
            (241, 245, 249),
            (226, 232, 240),
            (203, 213, 225),
            (148, 163, 184),
            (100, 116, 139),
            (71, 85, 105),
            (51, 65, 85),
            (30, 41, 59),
            (15, 23, 42),
            (2, 6, 23),
        ],
        "gray" => &[
            (249, 250, 251),
            (243, 244, 246),
            (229, 231, 235),
            (209, 213, 219),
            (156, 163, 175),
            (107, 114, 128),
            (75, 85, 99),
            (55, 65, 81),
            (31, 41, 55),
            (17, 24, 39),
            (3, 7, 18),
        ],
        "zinc" => &[
            (250, 250, 250),
            (244, 244, 245),
            (228, 228, 231),
            (212, 212, 216),
            (161, 161, 170),
            (113, 113, 122),
            (82, 82, 91),
            (63, 63, 70),
            (39, 39, 42),
            (24, 24, 27),
            (9, 9, 11),
        ],
        "neutral" => &[
            (250, 250, 250),
            (245, 245, 245),
            (229, 229, 229),
            (212, 212, 212),
            (163, 163, 163),
            (115, 115, 115),
            (82, 82, 82),
            (64, 64, 64),
            (38, 38, 38),
            (23, 23, 23),
            (10, 10, 10),
        ],
        "stone" => &[
            (250, 250, 249),
            (245, 245, 244),
            (231, 229, 228),
            (214, 211, 209),
            (168, 162, 158),
            (120, 113, 108),
            (87, 83, 78),
            (68, 64, 60),
            (41, 37, 36),
            (28, 25, 23),
            (12, 10, 9),
        ],
        "red" => &[
            (254, 242, 242),
            (254, 226, 226),
            (254, 202, 202),
            (252, 165, 165),
            (248, 113, 113),
            (239, 68, 68),
            (220, 38, 38),
            (185, 28, 28),
            (153, 27, 27),
            (127, 29, 29),
            (69, 10, 10),
        ],
        "orange" => &[
            (255, 247, 237),
            (255, 237, 213),
            (254, 215, 170),
            (253, 186, 116),
            (251, 146, 60),
            (249, 115, 22),
            (234, 88, 12),
            (194, 65, 12),
            (154, 52, 18),
            (124, 45, 18),
            (67, 20, 7),
        ],
        "amber" => &[
            (255, 251, 235),
            (254, 243, 199),
            (253, 230, 138),
            (252, 211, 77),
            (251, 191, 36),
            (245, 158, 11),
            (217, 119, 6),
            (180, 83, 9),
            (146, 64, 14),
            (120, 53, 15),
            (69, 26, 3),
        ],
        "yellow" => &[
            (254, 252, 232),
            (254, 249, 195),
            (254, 240, 138),
            (253, 224, 71),
            (250, 204, 21),
            (234, 179, 8),
            (202, 138, 4),
            (161, 98, 7),
            (133, 77, 14),
            (113, 63, 18),
            (66, 32, 6),
        ],
        "lime" => &[
            (247, 254, 231),
            (236, 252, 203),
            (217, 249, 157),
            (190, 242, 100),
            (163, 230, 53),
            (132, 204, 22),
            (101, 163, 13),
            (77, 124, 15),
            (63, 98, 18),
            (54, 83, 20),
            (26, 46, 5),
        ],
        "green" => &[
            (240, 253, 244),
            (220, 252, 231),
            (187, 247, 208),
            (134, 239, 172),
            (74, 222, 128),
            (34, 197, 94),
            (22, 163, 74),
            (21, 128, 61),
            (22, 101, 52),
            (20, 83, 45),
            (5, 46, 22),
        ],
        "emerald" => &[
            (236, 253, 245),
            (209, 250, 229),
            (167, 243, 208),
            (110, 231, 183),
            (52, 211, 153),
            (16, 185, 129),
            (5, 150, 105),
            (4, 120, 87),
            (6, 95, 70),
            (6, 78, 59),
            (2, 44, 34),
        ],
        "teal" => &[
            (240, 253, 250),
            (204, 251, 241),
            (153, 246, 228),
            (94, 234, 212),
            (45, 212, 191),
            (20, 184, 166),
            (13, 148, 136),
            (15, 118, 110),
            (17, 94, 89),
            (19, 78, 74),
            (4, 47, 46),
        ],
        "cyan" => &[
            (236, 254, 255),
            (207, 250, 254),
            (165, 243, 252),
            (103, 232, 249),
            (34, 211, 238),
            (6, 182, 212),
            (8, 145, 178),
            (14, 116, 144),
            (21, 94, 117),
            (22, 78, 99),
            (8, 51, 68),
        ],
        "sky" => &[
            (240, 249, 255),
            (224, 242, 254),
            (186, 230, 253),
            (125, 211, 252),
            (56, 189, 248),
            (14, 165, 233),
            (2, 132, 199),
            (3, 105, 161),
            (7, 89, 133),
            (12, 74, 110),
            (8, 47, 73),
        ],
        "blue" => &[
            (239, 246, 255),
            (219, 234, 254),
            (191, 219, 254),
            (147, 197, 253),
            (96, 165, 250),
            (59, 130, 246),
            (37, 99, 235),
            (29, 78, 216),
            (30, 64, 175),
            (30, 58, 138),
            (23, 37, 84),
        ],
        "indigo" => &[
            (238, 242, 255),
            (224, 231, 255),
            (199, 210, 254),
            (165, 180, 252),
            (129, 140, 248),
            (99, 102, 241),
            (79, 70, 229),
            (67, 56, 202),
            (55, 48, 163),
            (49, 46, 129),
            (30, 27, 75),
        ],
        "violet" => &[
            (245, 243, 255),
            (237, 233, 254),
            (221, 214, 254),
            (196, 181, 253),
            (167, 139, 250),
            (139, 92, 246),
            (124, 58, 237),
            (109, 40, 217),
            (91, 33, 182),
            (76, 29, 149),
            (46, 16, 101),
        ],
        "purple" => &[
            (250, 245, 255),
            (243, 232, 255),
            (233, 213, 255),
            (216, 180, 254),
            (192, 132, 252),
            (168, 85, 247),
            (147, 51, 234),
            (126, 34, 206),
            (107, 33, 168),
            (88, 28, 135),
            (59, 7, 100),
        ],
        "fuchsia" => &[
            (253, 244, 255),
            (250, 232, 255),
            (245, 208, 254),
            (240, 171, 252),
            (232, 121, 249),
            (217, 70, 239),
            (192, 38, 211),
            (162, 28, 175),
            (134, 25, 143),
            (112, 26, 117),
            (74, 4, 78),
        ],
        "pink" => &[
            (253, 242, 248),
            (252, 231, 243),
            (251, 207, 232),
            (249, 168, 212),
            (244, 114, 182),
            (236, 72, 153),
            (219, 39, 119),
            (190, 24, 93),
            (157, 23, 77),
            (131, 24, 67),
            (80, 7, 36),
        ],
        "rose" => &[
            (255, 241, 242),
            (255, 228, 230),
            (254, 205, 211),
            (253, 164, 175),
            (251, 113, 133),
            (244, 63, 94),
            (225, 29, 72),
            (190, 18, 60),
            (159, 18, 57),
            (136, 19, 55),
            (76, 5, 25),
        ],
        _ => return None,
    };
    let (r, g, b) = scale[idx];
    Some(Color::rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_counter_example_classes() {
        let div_style = parse_tag_with_classes("div", "flex items-center p-4 gap-4");
        assert!(div_style.display_flex);
        assert_eq!(div_style.flex_direction, FlexDirection::Row);
        assert_eq!(div_style.align_items, AlignItems::Center);
        assert_eq!(div_style.padding, Edges::all(16.0));
        assert_eq!(div_style.gap, 16.0);

        let btn_style = parse_tag_with_classes("button", "bg-blue-500 text-white p-4 rounded-lg");
        assert_eq!(btn_style.background_color, Some(Color::rgb(59, 130, 246)));
        assert_eq!(btn_style.text_color, Color::WHITE);
        assert_eq!(btn_style.padding, Edges::all(16.0));
        assert_eq!(btn_style.border_radius, 8.0);

        let pill = parse_tag_with_classes("button", "rounded-[50px] bg-[#1e293b] text-purple-500");
        assert_eq!(pill.border_radius, 50.0);
        assert_eq!(pill.background_color, Some(Color::rgb(30, 41, 59)));
        assert_eq!(pill.text_color, Color::rgb(168, 85, 247));

        let sized = parse_tag_with_classes("div", "size-[48px] bg-blue-500/50 rounded-t-xl");
        assert_eq!(sized.width, Dimension::Px(48.0));
        assert_eq!(sized.height, Dimension::Px(48.0));
        assert_eq!(sized.background_color.unwrap().a, 128);
        assert_eq!(sized.border_radius, 12.0);
    }

    #[test]
    fn resolves_responsive_grid_and_edges() {
        let s = parse_tag_with_classes(
            "div",
            "grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4 border-b border-slate-200 divide-y divide-slate-100 mx-auto max-w-8xl opacity-75 capitalize",
        );
        assert!(s.display_grid);
        assert_eq!(s.resolve_for_viewport(411.0).grid_cols, 1);
        assert_eq!(s.resolve_for_viewport(700.0).grid_cols, 2);
        assert_eq!(s.resolve_for_viewport(1200.0).grid_cols, 4);
        assert_eq!(s.border_edges.bottom, 1.0);
        assert_eq!(s.border_edges.top, 0.0);
        assert_eq!(s.divide_y, 1.0);
        assert!(s.margin_auto[1] && s.margin_auto[3]);
        assert_eq!(s.max_width, Some(1440.0));
        assert!((s.opacity - 0.75).abs() < 0.01);
        assert_eq!(s.text_transform, TextTransform::Capitalize);
    }

    #[test]
    fn parses_extended_tailwind_palette_fractions_and_positioning() {
        let s = parse_tag_with_classes(
            "div",
            "absolute top-4 right-2 w-2/3 bg-fuchsia-600/80 text-stone-950 lime-500 -mt-2 space-y-3 z-20",
        );
        assert!(s.position_absolute);
        assert_eq!(s.top, Some(Dimension::Px(16.0)));
        assert_eq!(s.right, Some(Dimension::Px(8.0)));
        assert!(
            (match s.width {
                Dimension::Percent(p) => p,
                _ => 0.0,
            } - 66.66666)
                .abs()
                < 0.01
        );
        assert_eq!(s.background_color, Some(Color::rgba(192, 38, 211, 204)));
        assert_eq!(s.text_color, Color::rgb(12, 10, 9));
        assert_eq!(s.margin.top, -8.0);
        assert_eq!(s.gap, 12.0);
        assert_eq!(s.z_index, 20);
    }

    #[test]
    fn css_stylesheet_variables_specificity_media_and_keyframes() {
        let mut sheet = CssStyleSheet::new(1);
        sheet
            .insert_rule(":root { --accent: #2563eb; --pad: 12px; }", None)
            .unwrap();
        let idx = sheet
            .insert_rule(
                "@media (min-width: 768px) { .card { padding: var(--pad); transition: opacity 250ms ease; } }",
                None,
            )
            .unwrap();
        assert_eq!(idx, 1);
        assert!(eval_css_media(
            "(min-width: 768px)",
            1024.0,
            768.0,
            false,
            false
        ));
        assert!(!eval_css_media(
            "(min-width: 768px)",
            480.0,
            800.0,
            false,
            false
        ));
        assert!(eval_css_media(
            "(prefers-color-scheme: dark)",
            800.0,
            600.0,
            true,
            false
        ));

        sheet
            .insert_rule(
                "@keyframes fadeIn { from { opacity: 0; } to { opacity: 1; background-color: var(--accent); } }",
                None,
            )
            .unwrap();
        let kf = sheet.keyframes.get("fadeIn").unwrap();
        let mut vars = std::collections::BTreeMap::new();
        vars.insert("--accent".into(), "#2563eb".into());
        vars.insert("--pad".into(), "12px".into());
        let base = Style::default();
        let mid = kf.evaluate(0.5, &base, &vars);
        assert!((mid.opacity - 0.5).abs() < 0.01);

        let mut s = Style::default();
        apply_css_declaration(&mut s, "color", "var(--missing, var(--accent))", &vars);
        assert_eq!(s.text_color, Color::rgb(37, 99, 235));

        assert!(compute_specificity("#nav .btn:hover") > compute_specificity(".btn:hover"));
        assert!(compute_specificity(".btn") > compute_specificity("button"));

        sheet.delete_rule(0).unwrap();
        assert_eq!(sheet.rules.len(), 1);
    }
}
