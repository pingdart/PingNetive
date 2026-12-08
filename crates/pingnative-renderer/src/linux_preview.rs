//! Native Linux X11 / Wayland / Cairo / Pango / AT-SPI desktop host for `pingnative dev linux`
//! and standalone Linux `.deb`/AppImage/`.rpm` bundles (zero WebView, zero JS engine).

#![allow(non_camel_case_types, non_snake_case, dead_code)]

use crate::layout::LayoutNode;
use crate::{DrawCommand, PingEngine};
use pingnative_runtime::NativeApp;

#[cfg(target_os = "linux")]
use crate::svg::{parse_svg_primitives, SvgPrimitive};
#[cfg(target_os = "linux")]
use pingnative_css::Color;
#[cfg(target_os = "linux")]
use std::ffi::{c_void, CStr, CString};
#[cfg(target_os = "linux")]
use std::os::raw::c_char;

#[derive(Debug, Clone, PartialEq)]
pub struct AtSpiAccessibilityNode {
    pub id: u32,
    pub role: &'static str,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Extracts AT-SPI accessible node metadata from a laid-out UI tree for Linux screen readers.
pub fn collect_atspi_tree(layout: &LayoutNode) -> Vec<AtSpiAccessibilityNode> {
    fn walk(node: &LayoutNode, out: &mut Vec<AtSpiAccessibilityNode>) {
        let role = match node.a11y_role.as_deref() {
            Some("list") => "list",
            Some("grid") => "table",
            Some("listitem") => "list-item",
            Some("sectionheader") | Some("heading") => "heading",
            _ if node.input_slot.is_some() => "text",
            _ if node.on_click.is_some() || node.on_click_nav.is_some() || node.tag == "button" => {
                "push-button"
            }
            _ if node.tag == "h1" || node.tag == "h2" => "heading",
            _ if node.image_src.is_some() => "image",
            _ if node.text.is_some() => "label",
            _ => "panel",
        };
        let label = node
            .text
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(node.placeholder.as_deref().filter(|s| !s.trim().is_empty()))
            .or(node.image_src.as_deref().filter(|s| !s.trim().is_empty()))
            .map(str::to_string)
            .unwrap_or_else(|| {
                if let (Some(pos), Some(sz)) = (node.a11y_pos_in_set, node.a11y_set_size) {
                    format!("{} ({} of {})", node.tag, pos, sz)
                } else if let Some(sz) = node.a11y_set_size {
                    format!("{} ({} items)", node.tag, sz)
                } else {
                    String::new()
                }
            })
            .trim()
            .to_string();
        if !label.is_empty() || role != "panel" {
            out.push(AtSpiAccessibilityNode {
                id: node.id,
                role,
                name: label,
                x: node.rect.x,
                y: node.rect.y,
                width: node.rect.width,
                height: node.rect.height,
            });
        }
        for c in &node.children {
            walk(c, out);
        }
    }
    let mut nodes = Vec::new();
    walk(layout, &mut nodes);
    nodes
}

pub trait LinuxPreviewBridge {
    fn resize(&mut self, w: f32, h: f32, scale: f32);
    fn click(&mut self, x: f32, y: f32) -> bool;
    fn scroll_by(&mut self, delta_y: f32) -> bool;
    fn text_input(&mut self, text: &str) -> bool;
    fn key_down(&mut self, key: &str) -> bool;
    fn has_focused_input(&self) -> bool;
    fn poll_reload(&mut self) -> bool;
    fn commands(&self) -> &[DrawCommand];
}

impl<A: NativeApp> LinuxPreviewBridge for PingEngine<A> {
    fn resize(&mut self, w: f32, h: f32, scale: f32) {
        self.host.state.os.pixel_ratio = scale.max(1.0);
        PingEngine::set_device_pixel_ratio(self, f64::from(scale.max(1.0)));
        PingEngine::resize(self, w.max(1.0), h.max(1.0));
    }

    fn click(&mut self, x: f32, y: f32) -> bool {
        PingEngine::touch_down(self, x, y)
    }

    fn scroll_by(&mut self, delta_y: f32) -> bool {
        PingEngine::scroll_by(self, delta_y)
    }

    fn text_input(&mut self, text: &str) -> bool {
        PingEngine::text_input(self, text)
    }

    fn key_down(&mut self, key: &str) -> bool {
        PingEngine::key_down(self, key)
    }

    fn has_focused_input(&self) -> bool {
        PingEngine::has_focused_input(self)
    }

    fn poll_reload(&mut self) -> bool {
        PingEngine::poll_reload(self)
    }

    fn commands(&self) -> &[DrawCommand] {
        PingEngine::commands(self)
    }
}

#[cfg(target_os = "linux")]
#[repr(C)]
struct PnLinuxHostCallbacks {
    ctx: *mut c_void,
    on_resize: unsafe extern "C" fn(*mut c_void, f32, f32, f32),
    on_click: unsafe extern "C" fn(*mut c_void, f32, f32) -> u8,
    on_scroll: unsafe extern "C" fn(*mut c_void, f32) -> u8,
    on_text_input: unsafe extern "C" fn(*mut c_void, *const c_char) -> u8,
    on_key_down: unsafe extern "C" fn(*mut c_void, *const c_char) -> u8,
    has_focused_input: unsafe extern "C" fn(*mut c_void) -> u8,
    on_poll_reload: unsafe extern "C" fn(*mut c_void) -> u8,
    on_draw: unsafe extern "C" fn(*mut c_void, *mut c_void, f32, f32),
    on_destroy: unsafe extern "C" fn(*mut c_void),
}

#[cfg(target_os = "linux")]
extern "C" {
    fn pn_linux_set_default_icon_argb(argb: *const u32, w: i32, h: i32);
    fn pn_linux_run_window(
        title: *const c_char,
        width: i32,
        height: i32,
        smoke_exit_ms: u64,
        callbacks: PnLinuxHostCallbacks,
    ) -> i32;
    fn pn_linux_cairo_fill_rect(
        cr: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    );
    fn pn_linux_cairo_stroke_rect(
        cr: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        stroke_w: f32,
        radius: f32,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    );
    fn pn_linux_cairo_draw_text(
        cr: *mut c_void,
        x: f32,
        y: f32,
        box_x: f32,
        box_y: f32,
        box_w: f32,
        box_h: f32,
        center_x: u8,
        center_y: u8,
        text: *const c_char,
        font_family: *const c_char,
        font_size: f32,
        bold: u8,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    );
    fn pn_linux_cairo_push_clip(cr: *mut c_void, x: f32, y: f32, w: f32, h: f32);
    fn pn_linux_cairo_pop_clip(cr: *mut c_void);
    fn pn_linux_cairo_draw_image_file(
        cr: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        file_path: *const c_char,
    );
    fn pn_linux_cairo_fill_circle(
        cr: *mut c_void,
        cx: f32,
        cy: f32,
        rad: f32,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    );
    fn pn_linux_cairo_stroke_circle(
        cr: *mut c_void,
        cx: f32,
        cy: f32,
        rad: f32,
        stroke_w: f32,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    );
    fn pn_linux_cairo_draw_line(
        cr: *mut c_void,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke_w: f32,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    );
    fn pn_linux_cairo_draw_polyline(
        cr: *mut c_void,
        xs: *const f32,
        ys: *const f32,
        count: usize,
        closed: u8,
        has_fill: u8,
        fr: u8,
        fg: u8,
        fb: u8,
        fa: u8,
        has_stroke: u8,
        stroke_w: f32,
        sr: u8,
        sg: u8,
        sb: u8,
        sa: u8,
    );
}

#[cfg(target_os = "linux")]
fn draw_svg_cairo(cr: *mut c_void, x: f32, y: f32, w: f32, h: f32, markup: &str) {
    let prims = parse_svg_primitives(
        markup,
        crate::LayoutRect {
            x,
            y,
            width: w,
            height: h,
        },
    );
    for prim in &prims {
        match prim {
            SvgPrimitive::Rect {
                x: rx,
                y: ry,
                w: rw,
                h: rh,
                rx: rad,
                fill,
                stroke,
                stroke_width,
            } => {
                if let Some(c) = fill {
                    unsafe {
                        pn_linux_cairo_fill_rect(cr, *rx, *ry, *rw, *rh, *rad, c.r, c.g, c.b, c.a);
                    }
                }
                if let Some(c) = stroke {
                    unsafe {
                        pn_linux_cairo_stroke_rect(
                            cr,
                            *rx,
                            *ry,
                            *rw,
                            *rh,
                            (*stroke_width).max(1.0),
                            *rad,
                            c.r,
                            c.g,
                            c.b,
                            c.a,
                        );
                    }
                }
            }
            SvgPrimitive::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
                stroke_width,
            } => {
                if let Some(c) = fill {
                    unsafe {
                        pn_linux_cairo_fill_circle(cr, *cx, *cy, *r, c.r, c.g, c.b, c.a);
                    }
                }
                if let Some(c) = stroke {
                    unsafe {
                        pn_linux_cairo_stroke_circle(
                            cr,
                            *cx,
                            *cy,
                            *r,
                            (*stroke_width).max(1.0),
                            c.r,
                            c.g,
                            c.b,
                            c.a,
                        );
                    }
                }
            }
            SvgPrimitive::Line {
                x1,
                y1,
                x2,
                y2,
                stroke,
                stroke_width,
            } => unsafe {
                pn_linux_cairo_draw_line(
                    cr,
                    *x1,
                    *y1,
                    *x2,
                    *y2,
                    (*stroke_width).max(1.0),
                    stroke.r,
                    stroke.g,
                    stroke.b,
                    stroke.a,
                );
            },
            SvgPrimitive::Polyline {
                points,
                closed,
                fill,
                stroke,
                stroke_width,
            } => {
                if points.len() < 2 {
                    continue;
                }
                let xs: Vec<f32> = points.iter().map(|(px, _)| *px).collect();
                let ys: Vec<f32> = points.iter().map(|(_, py)| *py).collect();
                let fc = fill.unwrap_or(Color::TRANSPARENT);
                let sc = stroke.unwrap_or(Color::TRANSPARENT);
                unsafe {
                    pn_linux_cairo_draw_polyline(
                        cr,
                        xs.as_ptr(),
                        ys.as_ptr(),
                        xs.len(),
                        u8::from(*closed),
                        u8::from(fill.is_some()),
                        fc.r,
                        fc.g,
                        fc.b,
                        fc.a,
                        u8::from(stroke.is_some()),
                        (*stroke_width).max(1.0),
                        sc.r,
                        sc.g,
                        sc.b,
                        sc.a,
                    );
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
struct LinuxWindowState {
    bridge: Box<dyn LinuxPreviewBridge>,
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn cb_resize(ctx: *mut c_void, w: f32, h: f32, scale: f32) {
    if let Some(st) = unsafe { (ctx as *mut LinuxWindowState).as_mut() } {
        st.bridge.resize(w, h, scale);
    }
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn cb_click(ctx: *mut c_void, x: f32, y: f32) -> u8 {
    if let Some(st) = unsafe { (ctx as *mut LinuxWindowState).as_mut() } {
        return u8::from(st.bridge.click(x, y));
    }
    0
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn cb_scroll(ctx: *mut c_void, delta_y: f32) -> u8 {
    if let Some(st) = unsafe { (ctx as *mut LinuxWindowState).as_mut() } {
        return u8::from(st.bridge.scroll_by(delta_y));
    }
    0
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn cb_text_input(ctx: *mut c_void, utf8: *const c_char) -> u8 {
    if utf8.is_null() {
        return 0;
    }
    if let Some(st) = unsafe { (ctx as *mut LinuxWindowState).as_mut() } {
        let s = unsafe { CStr::from_ptr(utf8) }.to_string_lossy();
        return u8::from(st.bridge.text_input(&s));
    }
    0
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn cb_key_down(ctx: *mut c_void, key_name: *const c_char) -> u8 {
    if key_name.is_null() {
        return 0;
    }
    if let Some(st) = unsafe { (ctx as *mut LinuxWindowState).as_mut() } {
        let k = unsafe { CStr::from_ptr(key_name) }.to_string_lossy();
        return u8::from(st.bridge.key_down(&k));
    }
    0
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn cb_has_focused_input(ctx: *mut c_void) -> u8 {
    if let Some(st) = unsafe { (ctx as *mut LinuxWindowState).as_ref() } {
        return u8::from(st.bridge.has_focused_input());
    }
    0
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn cb_poll_reload(ctx: *mut c_void) -> u8 {
    if let Some(st) = unsafe { (ctx as *mut LinuxWindowState).as_mut() } {
        return u8::from(st.bridge.poll_reload());
    }
    0
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn cb_draw(ctx: *mut c_void, cr: *mut c_void, _width: f32, _height: f32) {
    let Some(st) = (unsafe { (ctx as *mut LinuxWindowState).as_ref() }) else {
        return;
    };
    let mut clip_depth = 0usize;
    for cmd in st.bridge.commands() {
        match cmd {
            DrawCommand::FillRect {
                rect,
                color,
                border_radius,
            } => unsafe {
                pn_linux_cairo_fill_rect(
                    cr,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    *border_radius,
                    color.r,
                    color.g,
                    color.b,
                    color.a,
                );
            },
            DrawCommand::StrokeRect {
                rect,
                color,
                border_width,
                border_radius,
            } => unsafe {
                pn_linux_cairo_stroke_rect(
                    cr,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    *border_width,
                    *border_radius,
                    color.r,
                    color.g,
                    color.b,
                    color.a,
                );
            },
            DrawCommand::DrawText {
                x,
                y,
                box_rect,
                center_x,
                center_y,
                text,
                color,
                font_size,
                bold,
                font_family,
            } => {
                let text_c = CString::new(text.replace('\0', "")).unwrap_or_default();
                let fam_c = font_family
                    .as_deref()
                    .and_then(|f| CString::new(f.replace('\0', "")).ok());
                let fam_ptr = fam_c
                    .as_ref()
                    .map(|c| c.as_ptr())
                    .unwrap_or(std::ptr::null());
                unsafe {
                    pn_linux_cairo_draw_text(
                        cr,
                        *x,
                        *y,
                        box_rect.x,
                        box_rect.y,
                        box_rect.width,
                        box_rect.height,
                        u8::from(*center_x),
                        u8::from(*center_y),
                        text_c.as_ptr(),
                        fam_ptr,
                        *font_size,
                        u8::from(*bold),
                        color.r,
                        color.g,
                        color.b,
                        color.a,
                    );
                }
            }
            DrawCommand::PushClip { rect } => {
                unsafe {
                    pn_linux_cairo_push_clip(cr, rect.x, rect.y, rect.width, rect.height);
                }
                clip_depth += 1;
            }
            DrawCommand::PopClip => {
                if clip_depth > 0 {
                    unsafe { pn_linux_cairo_pop_clip(cr) };
                    clip_depth -= 1;
                }
            }
            DrawCommand::DrawImage {
                rect,
                src,
                border_radius,
            } => {
                let resolved = resolve_linux_image_path(src);
                if let Some(path_c) = resolved.and_then(|p| CString::new(p).ok()) {
                    unsafe {
                        pn_linux_cairo_draw_image_file(
                            cr,
                            rect.x,
                            rect.y,
                            rect.width,
                            rect.height,
                            *border_radius,
                            path_c.as_ptr(),
                        );
                    }
                } else {
                    unsafe {
                        pn_linux_cairo_stroke_rect(
                            cr,
                            rect.x,
                            rect.y,
                            rect.width,
                            rect.height,
                            1.0,
                            *border_radius,
                            203,
                            213,
                            225,
                            255,
                        );
                    }
                }
            }
            DrawCommand::DrawSvg { rect, markup } => {
                draw_svg_cairo(cr, rect.x, rect.y, rect.width, rect.height, markup);
            }
        }
    }
    while clip_depth > 0 {
        unsafe { pn_linux_cairo_pop_clip(cr) };
        clip_depth -= 1;
    }
}

#[cfg(target_os = "linux")]
fn resolve_linux_image_path(src: &str) -> Option<String> {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let hex = pingnative_runtime::sha256_hex(trimmed.as_bytes());
        let cache = std::env::temp_dir().join(format!("pingnative_img_{}.img", &hex[..24]));
        if cache.is_file() {
            return Some(cache.to_string_lossy().into_owned());
        }
        if let Ok(bytes) = pingnative_runtime::http_fetch_bytes(trimmed) {
            if std::fs::write(&cache, bytes).is_ok() {
                return Some(cache.to_string_lossy().into_owned());
            }
        }
        return None;
    }
    let clean = pingnative_runtime::normalize_public_asset_rel(trimmed);
    if !clean.is_empty() {
        if let Some(root) = std::env::var_os("PINGNATIVE_ASSET_ROOT") {
            let root_p = std::path::PathBuf::from(root);
            for cand in [root_p.join("public").join(&clean), root_p.join(&clean)] {
                if cand.is_file() {
                    return Some(cand.to_string_lossy().into_owned());
                }
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                for cand in [
                    dir.join("public").join(&clean),
                    dir.join(&clean),
                    dir.join("../share/pingnative/public").join(&clean),
                ] {
                    if cand.is_file() {
                        return Some(cand.to_string_lossy().into_owned());
                    }
                }
            }
        }
        for cand in [
            std::path::PathBuf::from("public").join(&clean),
            std::path::PathBuf::from(&clean),
        ] {
            if cand.is_file() {
                return Some(cand.to_string_lossy().into_owned());
            }
        }
    }
    if std::path::Path::new(trimmed).is_file() {
        return Some(trimmed.to_string());
    }
    None
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn cb_destroy(ctx: *mut c_void) {
    if !ctx.is_null() {
        drop(unsafe { Box::from_raw(ctx as *mut LinuxWindowState) });
    }
}

#[cfg(target_os = "linux")]
pub fn run_window<A: NativeApp + 'static>(title: &str, app: A, width: i32, height: i32) {
    let mut engine = PingEngine::new(app, width as f32, height as f32);
    if let Some(storage_dir) = std::env::var_os("PINGNATIVE_STORAGE_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            let pkg = option_env!("PINGNATIVE_PACKAGE_NAME").unwrap_or("default");
            pingnative_runtime::default_app_storage_dir(pkg)
        })
    {
        engine.set_storage_dir(storage_dir);
    }
    let os_ver = pingnative_runtime::native::linux::os_version();
    let model = pingnative_runtime::native::linux::device_model();
    engine.set_device_info(
        os_ver,
        model,
        "Linux".to_string(),
        env!("CARGO_PKG_VERSION").to_string(),
        false,
        false,
    );
    let (connected, net_kind) = pingnative_runtime::native::linux::network_status();
    let (bat_pct, bat_chg) =
        pingnative_runtime::native::linux::battery_status().unwrap_or((1.0, true));
    let clip = pingnative_runtime::native::linux::clipboard_read().unwrap_or_default();
    engine.set_native_telemetry(bat_pct, bat_chg, connected, net_kind, clip);

    let allow_smoke =
        cfg!(debug_assertions) || std::env::var("PINGNATIVE_SMOKE_TEST").as_deref() == Ok("1");
    let smoke_exit_ms = if allow_smoke {
        std::env::var("PINGNATIVE_SMOKE_EXIT_MS")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0)
    } else {
        0
    };

    let state = Box::into_raw(Box::new(LinuxWindowState {
        bridge: Box::new(engine),
    })) as *mut c_void;
    let title_c = CString::new(title.replace('\0', "")).unwrap_or_default();

    let callbacks = PnLinuxHostCallbacks {
        ctx: state,
        on_resize: cb_resize,
        on_click: cb_click,
        on_scroll: cb_scroll,
        on_text_input: cb_text_input,
        on_key_down: cb_key_down,
        has_focused_input: cb_has_focused_input,
        on_poll_reload: cb_poll_reload,
        on_draw: cb_draw,
        on_destroy: cb_destroy,
    };

    if let Some(argb) = load_linux_window_icon_argb_48() {
        unsafe {
            pn_linux_set_default_icon_argb(argb.as_ptr(), 48, 48);
        }
    }

    let rc =
        unsafe { pn_linux_run_window(title_c.as_ptr(), width, height, smoke_exit_ms, callbacks) };
    if rc != 0 {
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
fn load_linux_window_icon_argb_48() -> Option<Vec<u32>> {
    let mut cands = Vec::new();
    if let Ok(env_icon) = std::env::var("PINGNATIVE_APP_ICON") {
        let trimmed = env_icon.trim();
        if !trimmed.is_empty() {
            cands.push(std::path::PathBuf::from(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("app-icon.png"));
        }
    }
    if let Ok(root) = std::env::var("PINGNATIVE_ASSET_ROOT") {
        cands.push(std::path::PathBuf::from(root).join("app-icon.png"));
    }

    let rgba_48 = cands
        .into_iter()
        .find(|p| p.is_file())
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| crate::icon_assets::decode_png_rgba(&bytes))
        .map(|(sw, sh, rgba)| crate::icon_assets::resize_rgba(&rgba, sw, sh, 48, 48))
        .or_else(|| crate::icon_assets::default_icon_rgba_resized(48, 48))?;

    if rgba_48.len() < 48 * 48 * 4 {
        return None;
    }
    let mut argb = Vec::with_capacity(48 * 48);
    for i in 0..(48 * 48) {
        let off = i * 4;
        argb.push(
            (u32::from(rgba_48[off + 3]) << 24)
                | (u32::from(rgba_48[off]) << 16)
                | (u32::from(rgba_48[off + 1]) << 8)
                | u32::from(rgba_48[off + 2]),
        );
    }
    Some(argb)
}

#[cfg(test)]
mod tests {
    use super::{collect_atspi_tree, LinuxPreviewBridge};
    use crate::PingEngine;
    use pingnative_runtime::{EventId, NativeApp, RenderNode, StateStore, StateValue};

    struct LinuxCounterApp;
    impl NativeApp for LinuxCounterApp {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
            state.init_slot(1, StateValue::Text(String::new()));
        }
        fn render(&self, state: &StateStore) -> RenderNode {
            let n = state.get_i64(0);
            let q = state.get_text(1);
            RenderNode::element(1, "div", "p-4 flex flex-col gap-2").with_children(vec![
                RenderNode::element(2, "h1", "text-lg font-bold").with_text(format!("Linux: {n}")),
                RenderNode::element(3, "button", "bg-blue-600 text-white px-4 py-2")
                    .with_text("Tap")
                    .with_on_click(EventId(1)),
                RenderNode::element(4, "input", "border p-2")
                    .with_placeholder("Type")
                    .with_text(q)
                    .with_input_slot(1),
            ])
        }
        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                state.set(0, StateValue::Int(state.get_i64(0) + 1));
            }
        }
    }

    #[test]
    fn linux_preview_bridge_handles_hidpi_resize_click_unicode_and_atspi() {
        let _guard = crate::layout_test_guard();
        let mut engine = PingEngine::new(LinuxCounterApp, 800.0, 600.0);
        LinuxPreviewBridge::resize(&mut engine, 1024.0, 768.0, 2.0);
        assert_eq!(engine.host.state.os.pixel_ratio, 2.0);
        assert_eq!(engine.viewport_width, 1024.0);

        let layout = engine.layout().expect("layout tree");
        let a11y = collect_atspi_tree(layout);
        assert!(a11y
            .iter()
            .any(|n| n.role == "heading" && n.name == "Linux: 0"));
        assert!(a11y
            .iter()
            .any(|n| n.role == "push-button" && n.name == "Tap"));
        assert!(a11y.iter().any(|n| n.role == "text" && n.name == "Type"));

        let btn = layout.children[1].rect;
        let inp = layout.children[2].rect;
        assert!(LinuxPreviewBridge::click(
            &mut engine,
            btn.x + btn.width * 0.5,
            btn.y + btn.height * 0.5
        ));
        assert!(LinuxPreviewBridge::commands(&engine)
            .iter()
            .any(|c| matches!(
                c,
                crate::DrawCommand::DrawText { text, .. } if text == "Linux: 1"
            )));

        assert!(LinuxPreviewBridge::click(
            &mut engine,
            inp.x + inp.width * 0.5,
            inp.y + inp.height * 0.5
        ));
        assert!(LinuxPreviewBridge::text_input(&mut engine, "హైదరాబాద్ 🐧"));
        assert!(LinuxPreviewBridge::key_down(&mut engine, "Backspace"));
        assert_eq!(engine.host.state.get_text(1), "హైదరాబాద్ ");
    }
}
