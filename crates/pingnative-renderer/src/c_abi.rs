//! C ABI surface consumed by Android NDK (JNI) and iOS (Swift) host bridges.

use std::ffi::CString;
use std::os::raw::c_char;

use crate::{DrawCommand, PingEngine};
use pingnative_css::Color;
use pingnative_runtime::{IconStyle, NativeApp, SystemBarStyle};

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CSystemBarStyle {
    pub top_enabled: i8,    // -1 = inherit config, 0 = false, 1 = true
    pub bottom_enabled: i8, // -1 = inherit config, 0 = false, 1 = true
    pub has_top_bg: u8,
    pub top_bg_argb: u32,
    pub has_bottom_bg: u8,
    pub bottom_bg_argb: u32,
    pub icon_style: u8, // 0 = inherit, 1 = dark, 2 = light, 3 = auto
}

fn color_to_argb(c: Color) -> u32 {
    ((c.a as u32) << 24) | ((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32)
}

impl From<Option<SystemBarStyle>> for CSystemBarStyle {
    fn from(opt: Option<SystemBarStyle>) -> Self {
        let Some(bar) = opt else {
            return Self {
                top_enabled: -1,
                bottom_enabled: -1,
                has_top_bg: 0,
                top_bg_argb: 0,
                has_bottom_bg: 0,
                bottom_bg_argb: 0,
                icon_style: 0,
            };
        };
        Self {
            top_enabled: bar.top_enabled.map(i8::from).unwrap_or(-1),
            bottom_enabled: bar.bottom_enabled.map(i8::from).unwrap_or(-1),
            has_top_bg: u8::from(bar.top_bg.is_some()),
            top_bg_argb: bar.top_bg.map(color_to_argb).unwrap_or(0),
            has_bottom_bg: u8::from(bar.bottom_bg.is_some()),
            bottom_bg_argb: bar.bottom_bg.map(color_to_argb).unwrap_or(0),
            icon_style: bar.icon_style.map(|s| s as u8).unwrap_or(0),
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CCommandKind {
    FillRect = 0,
    StrokeRect = 1,
    DrawText = 2,
    PushClip = 3,
    PopClip = 4,
    DrawImage = 5,
    DrawSvg = 6,
}

#[repr(C)]
pub struct CDisplayCommand {
    pub kind: CCommandKind,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub border_radius: f32,
    pub stroke_width: f32,
    pub font_size: f32,
    pub bold: u8,
    pub center_x: u8,
    pub center_y: u8,
    pub box_x: f32,
    pub box_y: f32,
    pub box_width: f32,
    pub box_height: f32,
    pub color: CColor,
    pub text: *const c_char,
    pub font_family: *const c_char,
}

pub struct CFrameBuffer {
    commands: Vec<CDisplayCommand>,
    _owned_strings: Vec<CString>,
}

impl CFrameBuffer {
    pub fn from_commands(cmds: &[DrawCommand]) -> Self {
        let mut owned_strings = Vec::new();
        let mut out = Vec::with_capacity(cmds.len());

        for cmd in cmds {
            match cmd {
                DrawCommand::FillRect {
                    rect,
                    color,
                    border_radius,
                } => {
                    out.push(CDisplayCommand {
                        kind: CCommandKind::FillRect,
                        x: rect.x,
                        y: rect.y,
                        width: rect.width,
                        height: rect.height,
                        border_radius: *border_radius,
                        stroke_width: 0.0,
                        font_size: 0.0,
                        bold: 0,
                        center_x: 0,
                        center_y: 0,
                        box_x: 0.0,
                        box_y: 0.0,
                        box_width: 0.0,
                        box_height: 0.0,
                        color: CColor {
                            r: color.r,
                            g: color.g,
                            b: color.b,
                            a: color.a,
                        },
                        text: std::ptr::null(),
                        font_family: std::ptr::null(),
                    });
                }
                DrawCommand::StrokeRect {
                    rect,
                    color,
                    border_width,
                    border_radius,
                } => {
                    out.push(CDisplayCommand {
                        kind: CCommandKind::StrokeRect,
                        x: rect.x,
                        y: rect.y,
                        width: rect.width,
                        height: rect.height,
                        border_radius: *border_radius,
                        stroke_width: *border_width,
                        font_size: 0.0,
                        bold: 0,
                        center_x: 0,
                        center_y: 0,
                        box_x: 0.0,
                        box_y: 0.0,
                        box_width: 0.0,
                        box_height: 0.0,
                        color: CColor {
                            r: color.r,
                            g: color.g,
                            b: color.b,
                            a: color.a,
                        },
                        text: std::ptr::null(),
                        font_family: std::ptr::null(),
                    });
                }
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
                    let cstr = CString::new(text.replace('\0', "")).unwrap_or_default();
                    let ptr = cstr.as_ptr();
                    owned_strings.push(cstr);
                    let ff_ptr = if let Some(fam) = font_family {
                        let fc = CString::new(fam.replace('\0', "")).unwrap_or_default();
                        let fp = fc.as_ptr();
                        owned_strings.push(fc);
                        fp
                    } else {
                        std::ptr::null()
                    };
                    out.push(CDisplayCommand {
                        kind: CCommandKind::DrawText,
                        x: *x,
                        y: *y,
                        width: 0.0,
                        height: 0.0,
                        border_radius: 0.0,
                        stroke_width: 0.0,
                        font_size: *font_size,
                        bold: u8::from(*bold),
                        center_x: u8::from(*center_x),
                        center_y: u8::from(*center_y),
                        box_x: box_rect.x,
                        box_y: box_rect.y,
                        box_width: box_rect.width,
                        box_height: box_rect.height,
                        color: CColor {
                            r: color.r,
                            g: color.g,
                            b: color.b,
                            a: color.a,
                        },
                        text: ptr,
                        font_family: ff_ptr,
                    });
                }
                DrawCommand::PushClip { rect } => {
                    out.push(CDisplayCommand {
                        kind: CCommandKind::PushClip,
                        x: rect.x,
                        y: rect.y,
                        width: rect.width,
                        height: rect.height,
                        border_radius: 0.0,
                        stroke_width: 0.0,
                        font_size: 0.0,
                        bold: 0,
                        center_x: 0,
                        center_y: 0,
                        box_x: 0.0,
                        box_y: 0.0,
                        box_width: 0.0,
                        box_height: 0.0,
                        color: CColor {
                            r: 0,
                            g: 0,
                            b: 0,
                            a: 0,
                        },
                        text: std::ptr::null(),
                        font_family: std::ptr::null(),
                    });
                }
                DrawCommand::PopClip => {
                    out.push(CDisplayCommand {
                        kind: CCommandKind::PopClip,
                        x: 0.0,
                        y: 0.0,
                        width: 0.0,
                        height: 0.0,
                        border_radius: 0.0,
                        stroke_width: 0.0,
                        font_size: 0.0,
                        bold: 0,
                        center_x: 0,
                        center_y: 0,
                        box_x: 0.0,
                        box_y: 0.0,
                        box_width: 0.0,
                        box_height: 0.0,
                        color: CColor {
                            r: 0,
                            g: 0,
                            b: 0,
                            a: 0,
                        },
                        text: std::ptr::null(),
                        font_family: std::ptr::null(),
                    });
                }
                DrawCommand::DrawImage {
                    rect,
                    src,
                    border_radius,
                } => {
                    let cstr = CString::new(src.replace('\0', "")).unwrap_or_default();
                    let ptr = cstr.as_ptr();
                    owned_strings.push(cstr);
                    out.push(CDisplayCommand {
                        kind: CCommandKind::DrawImage,
                        x: rect.x,
                        y: rect.y,
                        width: rect.width,
                        height: rect.height,
                        border_radius: *border_radius,
                        stroke_width: 0.0,
                        font_size: 0.0,
                        bold: 0,
                        center_x: 0,
                        center_y: 0,
                        box_x: 0.0,
                        box_y: 0.0,
                        box_width: 0.0,
                        box_height: 0.0,
                        color: CColor {
                            r: 0,
                            g: 0,
                            b: 0,
                            a: 0,
                        },
                        text: ptr,
                        font_family: std::ptr::null(),
                    });
                }
                DrawCommand::DrawSvg { rect, markup } => {
                    let cstr = CString::new(markup.replace('\0', "")).unwrap_or_default();
                    let ptr = cstr.as_ptr();
                    owned_strings.push(cstr);
                    out.push(CDisplayCommand {
                        kind: CCommandKind::DrawSvg,
                        x: rect.x,
                        y: rect.y,
                        width: rect.width,
                        height: rect.height,
                        border_radius: 0.0,
                        stroke_width: 0.0,
                        font_size: 0.0,
                        bold: 0,
                        center_x: 0,
                        center_y: 0,
                        box_x: 0.0,
                        box_y: 0.0,
                        box_width: 0.0,
                        box_height: 0.0,
                        color: CColor {
                            r: 0,
                            g: 0,
                            b: 0,
                            a: 0,
                        },
                        text: ptr,
                        font_family: std::ptr::null(),
                    });
                }
            }
        }

        Self {
            commands: out,
            _owned_strings: owned_strings,
        }
    }

    pub fn as_slice(&self) -> &[CDisplayCommand] {
        &self.commands
    }
}

pub trait ErasedEngine {
    fn resize(&mut self, width: f32, height: f32);
    fn touch_down(&mut self, x: f32, y: f32) -> bool;
    fn scroll_by(&mut self, delta_y: f32) -> bool;
    fn text_input(&mut self, text: &str) -> bool;
    fn key_down(&mut self, key: &str) -> bool;
    fn has_focused_input(&self) -> bool;
    fn snapshot(&self) -> CFrameBuffer;
    fn accessibility_json(&self) -> String;
    fn system_bar(&mut self) -> CSystemBarStyle;
    fn set_device_info(
        &mut self,
        os_version: String,
        device_model: String,
        device_manufacturer: String,
        sdk_version: String,
        is_emulator: bool,
        is_tablet: bool,
    );
    fn set_storage_dir(&mut self, dir: std::path::PathBuf);
    fn drain_native_calls(&mut self) -> Vec<pingnative_runtime::NativeCallRequest>;
    fn set_native_telemetry(
        &mut self,
        battery_level: f64,
        battery_charging: bool,
        network_connected: bool,
        network_type: String,
        clipboard_text: String,
    );
    fn resolve_native_async(
        &mut self,
        request_id: u64,
        ok: bool,
        value_text: &str,
        error: Option<&str>,
    ) -> bool;
}

impl<A: NativeApp> ErasedEngine for PingEngine<A> {
    fn resize(&mut self, width: f32, height: f32) {
        PingEngine::resize(self, width, height);
    }

    fn touch_down(&mut self, x: f32, y: f32) -> bool {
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

    fn snapshot(&self) -> CFrameBuffer {
        CFrameBuffer::from_commands(self.commands())
    }

    fn accessibility_json(&self) -> String {
        self.layout()
            .map(|l| crate::accessibility_nodes_json(l, self.focused_input_id, self.scroll_y))
            .unwrap_or_else(|| "[]".into())
    }

    fn system_bar(&mut self) -> CSystemBarStyle {
        CSystemBarStyle::from(self.active_system_bar())
    }

    fn set_device_info(
        &mut self,
        os_version: String,
        device_model: String,
        device_manufacturer: String,
        sdk_version: String,
        is_emulator: bool,
        is_tablet: bool,
    ) {
        PingEngine::set_device_info(
            self,
            os_version,
            device_model,
            device_manufacturer,
            sdk_version,
            is_emulator,
            is_tablet,
        );
    }

    fn set_storage_dir(&mut self, dir: std::path::PathBuf) {
        PingEngine::set_storage_dir(self, dir);
    }

    fn drain_native_calls(&mut self) -> Vec<pingnative_runtime::NativeCallRequest> {
        PingEngine::drain_native_calls(self)
    }

    fn set_native_telemetry(
        &mut self,
        battery_level: f64,
        battery_charging: bool,
        network_connected: bool,
        network_type: String,
        clipboard_text: String,
    ) {
        PingEngine::set_native_telemetry(
            self,
            battery_level,
            battery_charging,
            network_connected,
            network_type,
            clipboard_text,
        );
    }

    fn resolve_native_async(
        &mut self,
        request_id: u64,
        ok: bool,
        value_text: &str,
        error: Option<&str>,
    ) -> bool {
        PingEngine::resolve_native_async(self, request_id, ok, value_text, error)
    }
}

pub struct EngineHandle {
    engine: Box<dyn ErasedEngine>,
    frame: CFrameBuffer,
    bar: CSystemBarStyle,
    native_calls: Vec<(u64, CString, CString, CString)>,
}

impl EngineHandle {
    pub fn new<A: NativeApp + 'static>(app: A, width: f32, height: f32) -> *mut Self {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut engine = PingEngine::new(app, width, height);
            let frame = CFrameBuffer::from_commands(engine.commands());
            let bar = CSystemBarStyle::from(engine.active_system_bar());
            let mut handle = Self {
                engine: Box::new(engine),
                frame,
                bar,
                native_calls: Vec::new(),
            };
            drain_c_native_calls(&mut handle);
            Box::into_raw(Box::new(handle))
        })) {
            Ok(ptr) => ptr,
            Err(_) => std::ptr::null_mut(),
        }
    }
}

/// Resizes the engine viewport and refreshes the cached frame.
///
/// # Safety
/// `handle` must be a valid pointer returned by `EngineHandle::new` (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_resize(
    handle: *mut EngineHandle,
    width: f32,
    height: f32,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(h) = unsafe { handle.as_mut() } {
            h.engine.resize(width, height);
            h.frame = h.engine.snapshot();
            h.bar = h.engine.system_bar();
        }
    }));
}

fn drain_c_native_calls(h: &mut EngineHandle) {
    h.native_calls = h
        .engine
        .drain_native_calls()
        .into_iter()
        .map(|c| {
            (
                c.request_id,
                CString::new(c.module).unwrap_or_default(),
                CString::new(c.method).unwrap_or_default(),
                CString::new(c.arg).unwrap_or_default(),
            )
        })
        .collect();
}

/// Dispatches a pointer-down event at `(x, y)` and drains queued native calls.
///
/// # Safety
/// `handle` must be a valid pointer returned by `EngineHandle::new` (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_touch_down(
    handle: *mut EngineHandle,
    x: f32,
    y: f32,
) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(h) = unsafe { handle.as_mut() } {
            let changed = h.engine.touch_down(x, y);
            drain_c_native_calls(h);
            if changed {
                h.frame = h.engine.snapshot();
                h.bar = h.engine.system_bar();
            }
            return changed;
        }
        false
    }))
    .unwrap_or(false)
}

/// Returns the active system bar style for the current frame.
///
/// # Safety
/// `handle` must be a valid pointer returned by `EngineHandle::new` (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_system_bar(
    handle: *const EngineHandle,
) -> CSystemBarStyle {
    if let Some(h) = unsafe { handle.as_ref() } {
        h.bar
    } else {
        CSystemBarStyle::from(None::<SystemBarStyle>)
    }
}

#[allow(dead_code)]
fn _use_icon_style(_: IconStyle) {}

/// Returns the number of display commands in the cached frame.
///
/// # Safety
/// `handle` must be a valid pointer returned by `EngineHandle::new` (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_command_count(handle: *const EngineHandle) -> usize {
    if let Some(h) = unsafe { handle.as_ref() } {
        h.frame.as_slice().len()
    } else {
        0
    }
}

/// Returns a pointer to the `index`-th display command in the cached frame, or null.
///
/// # Safety
/// `handle` must be a valid pointer returned by `EngineHandle::new` (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_command_at(
    handle: *const EngineHandle,
    index: usize,
) -> *const CDisplayCommand {
    if let Some(h) = unsafe { handle.as_ref() } {
        if let Some(cmd) = h.frame.as_slice().get(index) {
            return cmd as *const CDisplayCommand;
        }
    }
    std::ptr::null()
}

/// Returns the NUL-terminated font family C string for the `index`-th display command, or null.
///
/// # Safety
/// `handle` must be a valid pointer returned by `EngineHandle::new` (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_command_font_family(
    handle: *const EngineHandle,
    index: usize,
) -> *const c_char {
    if let Some(h) = unsafe { handle.as_ref() } {
        if let Some(cmd) = h.frame.as_slice().get(index) {
            return cmd.font_family;
        }
    }
    std::ptr::null()
}

/// Updates runtime OS/device metadata and refreshes the cached frame.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null); string pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_set_device_info(
    handle: *mut EngineHandle,
    os_version: *const c_char,
    device_model: *const c_char,
    device_manufacturer: *const c_char,
    sdk_version: *const c_char,
    is_emulator: bool,
    is_tablet: bool,
) {
    let read_str = |ptr: *const c_char| -> String {
        if ptr.is_null() {
            return String::new();
        }
        unsafe { std::ffi::CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    };
    if let Some(h) = unsafe { handle.as_mut() } {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            h.engine.set_device_info(
                read_str(os_version),
                read_str(device_model),
                read_str(device_manufacturer),
                read_str(sdk_version),
                is_emulator,
                is_tablet,
            );
            h.frame = h.engine.snapshot();
            h.bar = h.engine.system_bar();
        }));
    }
}

/// Sets the app persistence directory for `stor` and refreshes the cached frame.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null); `dir` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_set_storage_dir(
    handle: *mut EngineHandle,
    dir: *const c_char,
) {
    if dir.is_null() {
        return;
    }
    let path_str = unsafe { std::ffi::CStr::from_ptr(dir) }
        .to_string_lossy()
        .into_owned();
    if path_str.is_empty() {
        return;
    }
    if let Some(h) = unsafe { handle.as_mut() } {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            h.engine.set_storage_dir(std::path::PathBuf::from(path_str));
            h.frame = h.engine.snapshot();
            h.bar = h.engine.system_bar();
        }));
    }
}

/// Returns the number of drained pending native calls from the last interaction.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_native_call_count(handle: *const EngineHandle) -> usize {
    if let Some(h) = unsafe { handle.as_ref() } {
        h.native_calls.len()
    } else {
        0
    }
}

/// Returns the unique request ID of the `index`-th pending native call.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_native_call_id(
    handle: *const EngineHandle,
    index: usize,
) -> u64 {
    if let Some(h) = unsafe { handle.as_ref() } {
        h.native_calls.get(index).map(|c| c.0).unwrap_or(0)
    } else {
        0
    }
}

/// Returns the module C string of the `index`-th pending native call, or null.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_native_call_module(
    handle: *const EngineHandle,
    index: usize,
) -> *const c_char {
    if let Some(h) = unsafe { handle.as_ref() } {
        h.native_calls
            .get(index)
            .map(|c| c.1.as_ptr())
            .unwrap_or(std::ptr::null())
    } else {
        std::ptr::null()
    }
}

/// Returns the method C string of the `index`-th pending native call, or null.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_native_call_method(
    handle: *const EngineHandle,
    index: usize,
) -> *const c_char {
    if let Some(h) = unsafe { handle.as_ref() } {
        h.native_calls
            .get(index)
            .map(|c| c.2.as_ptr())
            .unwrap_or(std::ptr::null())
    } else {
        std::ptr::null()
    }
}

/// Returns the serialized argument C string of the `index`-th pending native call, or null.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_native_call_arg(
    handle: *const EngineHandle,
    index: usize,
) -> *const c_char {
    if let Some(h) = unsafe { handle.as_ref() } {
        h.native_calls
            .get(index)
            .map(|c| c.3.as_ptr())
            .unwrap_or(std::ptr::null())
    } else {
        std::ptr::null()
    }
}

/// Resolves an in-flight asynchronous native call and updates state if bound to a slot.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null); string pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_resolve_native_call(
    handle: *mut EngineHandle,
    request_id: u64,
    ok: bool,
    value_text: *const c_char,
    error_text: *const c_char,
) -> bool {
    let read_str = |ptr: *const c_char| -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        Some(
            unsafe { std::ffi::CStr::from_ptr(ptr) }
                .to_string_lossy()
                .into_owned(),
        )
    };
    let val = read_str(value_text).unwrap_or_default();
    let err = read_str(error_text);
    if let Some(h) = unsafe { handle.as_mut() } {
        return std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let changed = h
                .engine
                .resolve_native_async(request_id, ok, &val, err.as_deref());
            drain_c_native_calls(h);
            if changed {
                h.frame = h.engine.snapshot();
                h.bar = h.engine.system_bar();
            }
            changed
        }))
        .unwrap_or(false);
    }
    false
}

/// Updates host hardware telemetry (battery, network, clipboard) inside runtime state.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null); string pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_set_native_telemetry(
    handle: *mut EngineHandle,
    battery_level: f32,
    battery_charging: bool,
    network_connected: bool,
    network_type: *const c_char,
    clipboard_text: *const c_char,
) {
    let read_str = |ptr: *const c_char| -> String {
        if ptr.is_null() {
            return String::new();
        }
        unsafe { std::ffi::CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    };
    if let Some(h) = unsafe { handle.as_mut() } {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            h.engine.set_native_telemetry(
                battery_level as f64,
                battery_charging,
                network_connected,
                read_str(network_type),
                read_str(clipboard_text),
            );
            h.frame = h.engine.snapshot();
        }));
    }
}

/// Scrolls vertical viewport content by `delta_y` logical pixels and refreshes the cached frame.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_scroll_by(
    handle: *mut EngineHandle,
    delta_y: f32,
) -> bool {
    if let Some(h) = unsafe { handle.as_mut() } {
        return std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let changed = h.engine.scroll_by(delta_y);
            if changed {
                h.frame = h.engine.snapshot();
            }
            changed
        }))
        .unwrap_or(false);
    }
    false
}

/// Returns `true` when an `<input>` node currently has focus in the engine.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_has_focused_input(handle: *const EngineHandle) -> bool {
    if let Some(h) = unsafe { handle.as_ref() } {
        h.engine.has_focused_input()
    } else {
        false
    }
}

/// Inserts UTF-8 text into the currently focused `<input>` and fires `onChange`.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null); `text` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_text_input(
    handle: *mut EngineHandle,
    text: *const c_char,
) -> bool {
    if text.is_null() {
        return false;
    }
    let txt = unsafe { std::ffi::CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned();
    if let Some(h) = unsafe { handle.as_mut() } {
        return std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let changed = h.engine.text_input(&txt);
            if changed {
                h.frame = h.engine.snapshot();
                h.bar = h.engine.system_bar();
            }
            changed
        }))
        .unwrap_or(false);
    }
    false
}

/// Dispatches a named navigation/editing key (`Backspace`, `Delete`, `Enter`, `Tab`, `ArrowLeft`, `ArrowRight`, etc.).
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null); `key` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_key_down(
    handle: *mut EngineHandle,
    key: *const c_char,
) -> bool {
    if key.is_null() {
        return false;
    }
    let k = unsafe { std::ffi::CStr::from_ptr(key) }
        .to_string_lossy()
        .into_owned();
    if let Some(h) = unsafe { handle.as_mut() } {
        return std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let changed = h.engine.key_down(&k);
            if changed {
                h.frame = h.engine.snapshot();
                h.bar = h.engine.system_bar();
            }
            changed
        }))
        .unwrap_or(false);
    }
    false
}

/// Returns newly allocated JSON string describing current semantic accessibility nodes;
/// caller must free with `pingnative_free_string`.
///
/// # Safety
/// `handle` must be a valid `EngineHandle` pointer (or null).
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_accessibility_json(
    handle: *const EngineHandle,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return std::ptr::null_mut();
    };
    let json = h.engine.accessibility_json();
    CString::new(json)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

/// Frees a C string allocated by PingNative C ABI (e.g. `pingnative_engine_accessibility_json`).
///
/// # Safety
/// `ptr` must be null or previously returned by `pingnative_engine_accessibility_json`.
#[no_mangle]
pub unsafe extern "C" fn pingnative_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(unsafe { CString::from_raw(ptr) });
    }
}

/// Destroys and frees an `EngineHandle` created by `EngineHandle::new`.
///
/// # Safety
/// `handle` must be null or a unique pointer previously returned by `EngineHandle::new`.
#[no_mangle]
pub unsafe extern "C" fn pingnative_engine_destroy(handle: *mut EngineHandle) {
    if !handle.is_null() {
        drop(unsafe { Box::from_raw(handle) });
    }
}
