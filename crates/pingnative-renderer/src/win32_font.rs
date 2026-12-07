//! Shared Win32 GDI font creation & exact pixel text measurement so layout and rendering match 1:1.

#![allow(non_camel_case_types, non_snake_case, clippy::upper_case_acronyms)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub type HDC = *mut c_void;
pub type HWND = *mut c_void;
pub type HFONT = *mut c_void;
pub type HGDIOBJ = *mut c_void;
type DWORD = u32;
type BOOL = i32;

const FW_NORMAL: i32 = 400;
const FW_BOLD: i32 = 700;
const DEFAULT_CHARSET: DWORD = 1;
const CLEARTYPE_QUALITY: DWORD = 5;
const FR_PRIVATE: DWORD = 0x10;
const HFONT_CACHE_CAP: usize = 64;

static CUSTOM_FONT_FAMILY: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static LOADED_FONT_PATHS: OnceLock<Mutex<Vec<Vec<u16>>>> = OnceLock::new();
static FONT_EPOCH: AtomicU64 = AtomicU64::new(1);

#[repr(C)]
struct SIZE {
    cx: i32,
    cy: i32,
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> BOOL;
    fn AddFontResourceExW(name: *const u16, fl: DWORD, res: *mut c_void) -> i32;
    fn RemoveFontResourceExW(name: *const u16, fl: DWORD, res: *mut c_void) -> BOOL;
    fn CreateFontW(
        cHeight: i32,
        cWidth: i32,
        cEscapement: i32,
        cOrientation: i32,
        cWeight: i32,
        bItalic: DWORD,
        bUnderline: DWORD,
        bStrikeOut: DWORD,
        iCharSet: DWORD,
        iOutPrecision: DWORD,
        iClipPrecision: DWORD,
        iQuality: DWORD,
        iPitchAndFamily: DWORD,
        pszFaceName: *const u16,
    ) -> HFONT;
    fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    fn GetTextExtentPoint32W(hdc: HDC, lpString: *const u16, c: i32, psizl: *mut SIZE) -> BOOL;
}

struct CachedMeasureGdi {
    hdc: HDC,
    epoch: u64,
    fonts: HashMap<(i32, bool, String), HFONT>,
    wide_scratch: Vec<u16>,
}

impl CachedMeasureGdi {
    fn new() -> Self {
        Self {
            hdc: unsafe { CreateCompatibleDC(null_mut()) },
            epoch: FONT_EPOCH.load(Ordering::Relaxed),
            fonts: HashMap::with_capacity(16),
            wide_scratch: Vec::with_capacity(128),
        }
    }

    fn clear_fonts(&mut self) {
        for (_, hfont) in self.fonts.drain() {
            if !hfont.is_null() {
                unsafe {
                    DeleteObject(hfont);
                }
            }
        }
    }

    fn get_or_create_font(
        &mut self,
        font_size: f32,
        bold: bool,
        font_family: Option<&str>,
    ) -> HFONT {
        let cur_epoch = FONT_EPOCH.load(Ordering::Relaxed);
        if self.epoch != cur_epoch {
            self.clear_fonts();
            self.epoch = cur_epoch;
        }
        let px_h = -(font_size.round() as i32);
        let fam_key = font_family.unwrap_or("").to_string();
        let key = (px_h, bold, fam_key);
        if let Some(&hfont) = self.fonts.get(&key) {
            return hfont;
        }
        if self.fonts.len() >= HFONT_CACHE_CAP {
            self.clear_fonts();
        }
        let hfont = unsafe { create_ui_font_with_family(font_size, bold, font_family) };
        if !hfont.is_null() {
            self.fonts.insert(key, hfont);
        }
        hfont
    }
}

impl Drop for CachedMeasureGdi {
    fn drop(&mut self) {
        self.clear_fonts();
        if !self.hdc.is_null() {
            unsafe {
                DeleteDC(self.hdc);
            }
            self.hdc = null_mut();
        }
    }
}

thread_local! {
    static GDI_MEASURE_CTX: RefCell<CachedMeasureGdi> = RefCell::new(CachedMeasureGdi::new());
}

pub fn register_custom_font_files(paths: &[&Path], family_name: Option<&str>) {
    let loaded_lock = LOADED_FONT_PATHS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut loaded) = loaded_lock.lock() {
        for prev in loaded.drain(..) {
            unsafe {
                RemoveFontResourceExW(prev.as_ptr(), FR_PRIVATE, null_mut());
            }
        }
        let mut loaded_count = 0i32;
        for path in paths {
            if !path.is_file() {
                continue;
            }
            let wide: Vec<u16> = path
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let added = unsafe { AddFontResourceExW(wide.as_ptr(), FR_PRIVATE, null_mut()) };
            if added > 0 {
                loaded_count += added;
                loaded.push(wide);
            }
        }
        let family_lock = CUSTOM_FONT_FAMILY.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = family_lock.lock() {
            *guard = if loaded_count > 0 {
                family_name
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            } else {
                None
            };
        }
    }
    FONT_EPOCH.fetch_add(1, Ordering::Relaxed);
    crate::layout::clear_layout_caches();
}

pub fn active_font_family() -> String {
    if let Some(lock) = CUSTOM_FONT_FAMILY.get() {
        if let Ok(guard) = lock.lock() {
            if let Some(family) = guard.as_ref() {
                return family.clone();
            }
        }
    }
    "Segoe UI".to_string()
}

pub fn resolve_win32_font_face(font_family: Option<&str>) -> String {
    match font_family {
        None | Some("") | Some("default") | Some("custom") | Some("display") => {
            active_font_family()
        }
        Some("sans") => "Segoe UI".to_string(),
        Some("serif") => "Georgia".to_string(),
        Some("mono") => "Consolas".to_string(),
        Some(custom) => {
            let active = active_font_family();
            let active_norm: String = active
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .map(|c| c.to_ascii_lowercase())
                .collect();
            let custom_norm: String = custom
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .map(|c| c.to_ascii_lowercase())
                .collect();
            if !custom_norm.is_empty() && active_norm.contains(&custom_norm) {
                active
            } else {
                custom.to_string()
            }
        }
    }
}

/// Creates a default Segoe UI GDI font handle at the given pixel size.
///
/// # Safety
/// Caller must destroy the returned `HFONT` via Win32 `DeleteObject` when no longer selected into a DC.
pub unsafe fn create_segoe_font(font_size: f32, bold: bool) -> HFONT {
    create_ui_font(font_size, bold)
}

/// Creates a default UI GDI font handle at the given pixel size.
///
/// # Safety
/// Caller must destroy the returned `HFONT` via Win32 `DeleteObject` when no longer selected into a DC.
pub unsafe fn create_ui_font(font_size: f32, bold: bool) -> HFONT {
    create_ui_font_with_family(font_size, bold, None)
}

/// Creates a Win32 GDI `HFONT` matching `font_family` (falling back to Segoe UI / registered custom fonts).
///
/// # Safety
/// Caller must destroy the returned `HFONT` via Win32 `DeleteObject` when no longer selected into a DC.
pub unsafe fn create_ui_font_with_family(
    font_size: f32,
    bold: bool,
    font_family: Option<&str>,
) -> HFONT {
    let family = resolve_win32_font_face(font_family);
    let font_name: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        CreateFontW(
            -(font_size.round() as i32),
            0,
            0,
            0,
            if bold { FW_BOLD } else { FW_NORMAL },
            0,
            0,
            0,
            DEFAULT_CHARSET,
            0,
            0,
            CLEARTYPE_QUALITY,
            0,
            font_name.as_ptr(),
        )
    }
}

pub fn measure_text_gdi(text: &str, font_size: f32, bold: bool) -> Option<(f32, f32)> {
    measure_text_gdi_with_font(text, font_size, bold, None)
}

pub fn measure_text_gdi_with_font(
    text: &str,
    font_size: f32,
    bold: bool,
    font_family: Option<&str>,
) -> Option<(f32, f32)> {
    if text.is_empty() {
        return Some((0.0, font_size * 1.35));
    }
    GDI_MEASURE_CTX.with(|cell| {
        let mut ctx = cell.borrow_mut();
        if ctx.hdc.is_null() {
            return None;
        }
        let font = ctx.get_or_create_font(font_size, bold, font_family);
        if font.is_null() {
            return None;
        }
        ctx.wide_scratch.clear();
        ctx.wide_scratch.extend(text.encode_utf16());
        let mut sz = SIZE { cx: 0, cy: 0 };
        let ok = unsafe {
            let old = SelectObject(ctx.hdc, font);
            let measured = GetTextExtentPoint32W(
                ctx.hdc,
                ctx.wide_scratch.as_ptr(),
                ctx.wide_scratch.len() as i32,
                &mut sz,
            );
            SelectObject(ctx.hdc, old);
            measured
        };
        if ok != 0 {
            Some((sz.cx as f32, sz.cy as f32))
        } else {
            None
        }
    })
}
