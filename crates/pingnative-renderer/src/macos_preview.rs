//! Native macOS AppKit / CoreGraphics / CoreText desktop host for `pingnative dev macos`
//! and standalone `.app` bundles (zero WebView, zero JS engine).

#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::{c_void, CStr, CString};
use std::os::raw::c_char;

use pingnative_css::Color;
use pingnative_runtime::NativeApp;

use crate::{DrawCommand, PingEngine};

#[repr(C)]
struct PnMacHostCallbacks {
    ctx: *mut c_void,
    on_resize: unsafe extern "C" fn(*mut c_void, f32, f32, f32),
    on_click: unsafe extern "C" fn(*mut c_void, f32, f32) -> bool,
    on_scroll: unsafe extern "C" fn(*mut c_void, f32) -> bool,
    on_text_input: unsafe extern "C" fn(*mut c_void, *const c_char) -> bool,
    on_key_down: unsafe extern "C" fn(*mut c_void, *const c_char) -> bool,
    has_focused_input: unsafe extern "C" fn(*mut c_void) -> bool,
    on_poll_reload: unsafe extern "C" fn(*mut c_void) -> bool,
    on_draw: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, f32, f32),
    on_destroy: unsafe extern "C" fn(*mut c_void),
}

extern "C" {
    fn pn_macos_set_default_icon_png(bytes: *const u8, len: usize);
    fn pn_macos_run_window(
        title: *const c_char,
        width: i32,
        height: i32,
        smoke_exit_ms: u64,
        callbacks: PnMacHostCallbacks,
    );
    fn pn_macos_cg_fill_rect(
        cg_ctx: *mut c_void,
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
    fn pn_macos_cg_stroke_rect(
        cg_ctx: *mut c_void,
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
    fn pn_macos_cg_draw_text(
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
    fn pn_macos_cg_push_clip(cg_ctx: *mut c_void, x: f32, y: f32, w: f32, h: f32);
    fn pn_macos_cg_pop_clip(cg_ctx: *mut c_void);
    fn pn_macos_set_accessibility_json(ns_view: *mut c_void, json: *const c_char);
    fn pn_macos_cg_draw_image(
        ns_view: *mut c_void,
        cg_ctx: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        src: *const c_char,
    );
    fn pn_macos_cg_fill_circle(
        cg_ctx: *mut c_void,
        cx: f32,
        cy: f32,
        rad: f32,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    );
    fn pn_macos_cg_stroke_circle(
        cg_ctx: *mut c_void,
        cx: f32,
        cy: f32,
        rad: f32,
        stroke_w: f32,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    );
    fn pn_macos_cg_draw_line(
        cg_ctx: *mut c_void,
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
    fn pn_macos_cg_draw_polyline(
        cg_ctx: *mut c_void,
        xs: *const f32,
        ys: *const f32,
        count: usize,
        closed: bool,
        has_fill: bool,
        fr: u8,
        fg: u8,
        fb: u8,
        fa: u8,
        has_stroke: bool,
        stroke_w: f32,
        sr: u8,
        sg: u8,
        sb: u8,
        sa: u8,
    );
}

trait MacPreviewBridge {
    fn resize(&mut self, w: f32, h: f32, scale: f32);
    fn click(&mut self, x: f32, y: f32) -> bool;
    fn scroll_by(&mut self, delta_y: f32) -> bool;
    fn text_input(&mut self, text: &str) -> bool;
    fn key_down(&mut self, key: &str) -> bool;
    fn has_focused_input(&self) -> bool;
    fn poll_reload(&mut self) -> bool;
    fn draw(&self, cg_ctx: *mut c_void, ns_view: *mut c_void);
}

impl<A: NativeApp> MacPreviewBridge for PingEngine<A> {
    fn resize(&mut self, w: f32, h: f32, scale: f32) {
        self.host.state.os.pixel_ratio = scale.max(1.0);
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

    fn draw(&self, cg_ctx: *mut c_void, ns_view: *mut c_void) {
        let mut clip_depth = 0usize;
        for cmd in self.commands() {
            match cmd {
                DrawCommand::FillRect {
                    rect,
                    color,
                    border_radius,
                } => unsafe {
                    pn_macos_cg_fill_rect(
                        cg_ctx,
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
                    pn_macos_cg_stroke_rect(
                        cg_ctx,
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
                        pn_macos_cg_draw_text(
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
                DrawCommand::PushClip { rect } => unsafe {
                    pn_macos_cg_push_clip(cg_ctx, rect.x, rect.y, rect.width, rect.height);
                    clip_depth += 1;
                },
                DrawCommand::PopClip => {
                    if clip_depth > 0 {
                        unsafe { pn_macos_cg_pop_clip(cg_ctx) };
                        clip_depth -= 1;
                    }
                }
                DrawCommand::DrawImage {
                    rect,
                    src,
                    border_radius,
                } => {
                    let src_c = CString::new(src.replace('\0', "")).unwrap_or_default();
                    unsafe {
                        pn_macos_cg_draw_image(
                            ns_view,
                            cg_ctx,
                            rect.x,
                            rect.y,
                            rect.width,
                            rect.height,
                            *border_radius,
                            src_c.as_ptr(),
                        );
                    }
                }
                DrawCommand::DrawSvg { rect, markup } => {
                    let prims = crate::svg::parse_svg_primitives(markup, *rect);
                    for prim in prims {
                        match prim {
                            crate::svg::SvgPrimitive::Rect {
                                x,
                                y,
                                w,
                                h,
                                rx,
                                fill,
                                stroke,
                                stroke_width,
                            } => unsafe {
                                if let Some(c) = fill {
                                    pn_macos_cg_fill_rect(
                                        cg_ctx, x, y, w, h, rx, c.r, c.g, c.b, c.a,
                                    );
                                }
                                if let Some(c) = stroke {
                                    pn_macos_cg_stroke_rect(
                                        cg_ctx,
                                        x,
                                        y,
                                        w,
                                        h,
                                        stroke_width,
                                        rx,
                                        c.r,
                                        c.g,
                                        c.b,
                                        c.a,
                                    );
                                }
                            },
                            crate::svg::SvgPrimitive::Circle {
                                cx,
                                cy,
                                r,
                                fill,
                                stroke,
                                stroke_width,
                            } => unsafe {
                                if let Some(c) = fill {
                                    pn_macos_cg_fill_circle(cg_ctx, cx, cy, r, c.r, c.g, c.b, c.a);
                                }
                                if let Some(c) = stroke {
                                    pn_macos_cg_stroke_circle(
                                        cg_ctx,
                                        cx,
                                        cy,
                                        r,
                                        stroke_width,
                                        c.r,
                                        c.g,
                                        c.b,
                                        c.a,
                                    );
                                }
                            },
                            crate::svg::SvgPrimitive::Line {
                                x1,
                                y1,
                                x2,
                                y2,
                                stroke,
                                stroke_width,
                            } => unsafe {
                                pn_macos_cg_draw_line(
                                    cg_ctx,
                                    x1,
                                    y1,
                                    x2,
                                    y2,
                                    stroke_width,
                                    stroke.r,
                                    stroke.g,
                                    stroke.b,
                                    stroke.a,
                                );
                            },
                            crate::svg::SvgPrimitive::Polyline {
                                points,
                                closed,
                                fill,
                                stroke,
                                stroke_width,
                            } => {
                                if points.len() >= 2 {
                                    let xs: Vec<f32> = points.iter().map(|p| p.0).collect();
                                    let ys: Vec<f32> = points.iter().map(|p| p.1).collect();
                                    let fc = fill.unwrap_or(Color::TRANSPARENT);
                                    let sc = stroke.unwrap_or(Color::TRANSPARENT);
                                    unsafe {
                                        pn_macos_cg_draw_polyline(
                                            cg_ctx,
                                            xs.as_ptr(),
                                            ys.as_ptr(),
                                            points.len(),
                                            closed,
                                            fill.is_some(),
                                            fc.r,
                                            fc.g,
                                            fc.b,
                                            fc.a,
                                            stroke.is_some(),
                                            stroke_width,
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
                }
            }
        }
        while clip_depth > 0 {
            unsafe { pn_macos_cg_pop_clip(cg_ctx) };
            clip_depth -= 1;
        }
        if !ns_view.is_null() {
            if let Some(layout) = self.layout() {
                let json =
                    crate::accessibility_nodes_json(layout, self.focused_input_id, self.scroll_y);
                if let Ok(cstr) = CString::new(json) {
                    unsafe { pn_macos_set_accessibility_json(ns_view, cstr.as_ptr()) };
                }
            }
        }
    }
}

struct MacWindowState {
    bridge: Box<dyn MacPreviewBridge>,
}

unsafe extern "C" fn cb_resize(ctx: *mut c_void, width: f32, height: f32, scale: f32) {
    crate::set_layout_display_scale(scale);
    if let Some(st) = unsafe { (ctx as *mut MacWindowState).as_mut() } {
        st.bridge.resize(width, height, scale);
    }
}

unsafe extern "C" fn cb_click(ctx: *mut c_void, x: f32, y: f32) -> bool {
    if let Some(st) = unsafe { (ctx as *mut MacWindowState).as_mut() } {
        return st.bridge.click(x, y);
    }
    false
}

unsafe extern "C" fn cb_scroll(ctx: *mut c_void, delta_y: f32) -> bool {
    if let Some(st) = unsafe { (ctx as *mut MacWindowState).as_mut() } {
        return st.bridge.scroll_by(delta_y);
    }
    false
}

unsafe extern "C" fn cb_text_input(ctx: *mut c_void, utf8: *const c_char) -> bool {
    if utf8.is_null() {
        return false;
    }
    if let Some(st) = unsafe { (ctx as *mut MacWindowState).as_mut() } {
        let s = unsafe { CStr::from_ptr(utf8) }.to_string_lossy();
        return st.bridge.text_input(&s);
    }
    false
}

unsafe extern "C" fn cb_key_down(ctx: *mut c_void, key_name: *const c_char) -> bool {
    if key_name.is_null() {
        return false;
    }
    if let Some(st) = unsafe { (ctx as *mut MacWindowState).as_mut() } {
        let k = unsafe { CStr::from_ptr(key_name) }.to_string_lossy();
        return st.bridge.key_down(&k);
    }
    false
}

unsafe extern "C" fn cb_has_focused_input(ctx: *mut c_void) -> bool {
    if let Some(st) = unsafe { (ctx as *mut MacWindowState).as_ref() } {
        return st.bridge.has_focused_input();
    }
    false
}

unsafe extern "C" fn cb_poll_reload(ctx: *mut c_void) -> bool {
    if let Some(st) = unsafe { (ctx as *mut MacWindowState).as_mut() } {
        return st.bridge.poll_reload();
    }
    false
}

unsafe extern "C" fn cb_draw(
    ctx: *mut c_void,
    cg_ctx: *mut c_void,
    ns_view: *mut c_void,
    _width: f32,
    _height: f32,
) {
    if let Some(st) = unsafe { (ctx as *mut MacWindowState).as_ref() } {
        st.bridge.draw(cg_ctx, ns_view);
    }
}

unsafe extern "C" fn cb_destroy(ctx: *mut c_void) {
    if !ctx.is_null() {
        drop(unsafe { Box::from_raw(ctx as *mut MacWindowState) });
    }
}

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
    let os_ver = pingnative_runtime::native::macos::os_version();
    let model = pingnative_runtime::native::macos::device_model();
    engine.set_device_info(
        os_ver,
        model,
        "Apple".to_string(),
        env!("CARGO_PKG_VERSION").to_string(),
        false,
        false,
    );
    let (connected, net_kind) = pingnative_runtime::native::macos::network_status();
    let (bat_pct, bat_chg) =
        pingnative_runtime::native::macos::battery_status().unwrap_or((1.0, true));
    let clip = pingnative_runtime::native::macos::clipboard_read().unwrap_or_default();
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

    let state = Box::into_raw(Box::new(MacWindowState {
        bridge: Box::new(engine),
    })) as *mut c_void;
    let title_c = CString::new(title.replace('\0', "")).unwrap_or_default();

    let callbacks = PnMacHostCallbacks {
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

    unsafe {
        pn_macos_set_default_icon_png(
            crate::icon_assets::DEFAULT_ICON_PNG.as_ptr(),
            crate::icon_assets::DEFAULT_ICON_PNG.len(),
        );
        pn_macos_run_window(title_c.as_ptr(), width, height, smoke_exit_ms, callbacks);
    }
}

#[cfg(test)]
mod tests {
    use super::MacPreviewBridge;
    use crate::PingEngine;
    use pingnative_runtime::{EventId, NativeApp, RenderNode, StateStore, StateValue};

    struct SmokeCounter;
    impl NativeApp for SmokeCounter {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
        }
        fn render(&self, state: &StateStore) -> RenderNode {
            let n = state.get_i64(0);
            RenderNode::element(1, "div", "p-4 flex flex-col gap-2").with_children(vec![
                RenderNode::element(2, "h1", "text-lg font-bold").with_text(format!("Mac: {n}")),
                RenderNode::element(3, "button", "bg-blue-600 text-white px-4 py-2")
                    .with_text("Tap")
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
    fn macos_preview_bridge_handles_hidpi_resize_click_and_unicode_input() {
        let _guard = crate::layout_test_guard();
        let mut engine = PingEngine::new(SmokeCounter, 800.0, 600.0);
        MacPreviewBridge::resize(&mut engine, 960.0, 680.0, 2.0);
        assert_eq!(engine.host.state.os.pixel_ratio, 2.0);
        assert_eq!(engine.viewport_width, 960.0);
        let btn = engine.layout().unwrap().children[1].rect;
        assert!(MacPreviewBridge::click(
            &mut engine,
            btn.x + btn.width * 0.5,
            btn.y + btn.height * 0.5
        ));
        assert!(engine.commands().iter().any(|c| matches!(
            c,
            crate::DrawCommand::DrawText { text, .. } if text == "Mac: 1"
        )));
        let a11y_json = crate::accessibility_nodes_json(
            engine.layout().expect("layout"),
            engine.focused_input_id,
            engine.scroll_y,
        );
        assert!(a11y_json.contains("\"role\":\"Button\""));
        assert!(a11y_json.contains("\"name\":\"Tap\""));
    }
}
