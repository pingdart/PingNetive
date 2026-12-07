//! Shared Win32 DirectWrite + GDI font creation & exact pixel text measurement so layout and rendering match 1:1.

#![allow(non_camel_case_types, non_snake_case, clippy::upper_case_acronyms)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub type HDC = *mut c_void;
pub type HWND = *mut c_void;
pub type HFONT = *mut c_void;
pub type HGDIOBJ = *mut c_void;
type HMODULE = *mut c_void;
type HRESULT = i32;
type DWORD = u32;
type BOOL = i32;

const FW_NORMAL: i32 = 400;
const FW_BOLD: i32 = 700;
const DEFAULT_CHARSET: DWORD = 1;
const CLEARTYPE_QUALITY: DWORD = 5;
const FR_PRIVATE: DWORD = 0x10;
const HFONT_CACHE_CAP: usize = 64;

const DWRITE_FACTORY_TYPE_SHARED: u32 = 0;
const DWRITE_WORD_WRAPPING_NO_WRAP: u32 = 1;
const DWRITE_FONT_WEIGHT_NORMAL: u32 = 400;
const DWRITE_FONT_WEIGHT_BOLD: u32 = 700;
const DWRITE_FONT_STYLE_NORMAL: u32 = 0;
const DWRITE_FONT_STRETCH_NORMAL: u32 = 5;

static CUSTOM_FONT_FAMILY: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static LOADED_FONT_PATHS: OnceLock<Mutex<Vec<Vec<u16>>>> = OnceLock::new();
static FONT_EPOCH: AtomicU64 = AtomicU64::new(1);
static DWRITE_GLOBAL: OnceLock<Option<DWriteGlobal>> = OnceLock::new();
static CUSTOM_DWRITE_COLLECTION: OnceLock<Mutex<(u64, Option<Arc<ComPtr>>)>> = OnceLock::new();

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

const IID_IDWRITE_FACTORY: Guid = Guid {
    data1: 0xb859ee5a,
    data2: 0xd838,
    data3: 0x4b5b,
    data4: [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48],
};
const IID_IDWRITE_FACTORY2: Guid = Guid {
    data1: 0x0439fc60,
    data2: 0xca44,
    data3: 0x4994,
    data4: [0x8d, 0xee, 0x3a, 0x9a, 0xf7, 0xb7, 0x32, 0xec],
};
const IID_IDWRITE_FACTORY3: Guid = Guid {
    data1: 0x9a1b41c3,
    data2: 0xd3bb,
    data3: 0x466a,
    data4: [0x87, 0xfc, 0xfe, 0x67, 0x55, 0x6a, 0x3b, 0x65],
};
const IID_IDWRITE_FONT_SET_BUILDER1: Guid = Guid {
    data1: 0x3ff7715f,
    data2: 0x3cdc,
    data3: 0x4dc6,
    data4: [0x9b, 0x72, 0xec, 0x56, 0x21, 0xdc, 0xca, 0xfd],
};
const IID_IDWRITE_TEXT_LAYOUT2: Guid = Guid {
    data1: 0x1093c18f,
    data2: 0x8d5e,
    data3: 0x43f0,
    data4: [0xb0, 0x64, 0x09, 0x17, 0x31, 0x1b, 0x52, 0x5e],
};

#[repr(C)]
#[derive(Default)]
struct DWriteTextMetrics {
    left: f32,
    top: f32,
    width: f32,
    width_including_trailing_whitespace: f32,
    height: f32,
    layout_width: f32,
    layout_height: f32,
    max_bidi_reordering_depth: u32,
    line_count: u32,
}

#[repr(C)]
struct SIZE {
    cx: i32,
    cy: i32,
}

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(lpLibFileName: *const u16) -> HMODULE;
    fn GetProcAddress(hModule: HMODULE, lpProcName: *const u8) -> *const c_void;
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

pub(crate) struct ComPtr(*mut c_void);

unsafe impl Send for ComPtr {}
unsafe impl Sync for ComPtr {}

impl ComPtr {
    #[inline]
    pub(crate) unsafe fn from_raw(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self(ptr))
        }
    }

    #[inline]
    pub(crate) fn as_ptr(&self) -> *mut c_void {
        self.0
    }

    #[inline]
    pub(crate) unsafe fn vtable_fn<F: Copy>(&self, slot: usize) -> F {
        let vtbl = *(self.0 as *const *const *const c_void);
        std::mem::transmute_copy(&(*vtbl.add(slot)))
    }

    pub(crate) unsafe fn query_interface(&self, iid: &Guid) -> Option<Self> {
        type FnQi =
            unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> HRESULT;
        let f: FnQi = self.vtable_fn(0);
        let mut out = null_mut();
        if f(self.0, iid, &mut out) >= 0 {
            Self::from_raw(out)
        } else {
            None
        }
    }
}

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            type FnRelease = unsafe extern "system" fn(*mut c_void) -> u32;
            unsafe {
                let f: FnRelease = self.vtable_fn(2);
                let _ = f(self.0);
            }
            self.0 = null_mut();
        }
    }
}

struct DWriteGlobal {
    factory: ComPtr,
    factory3: Option<ComPtr>,
    system_fallback: Option<ComPtr>,
}

impl DWriteGlobal {
    fn init() -> Option<Self> {
        type FnDWriteCreateFactory =
            unsafe extern "system" fn(u32, *const Guid, *mut *mut c_void) -> HRESULT;
        let dll: Vec<u16> = "dwrite.dll\0".encode_utf16().collect();
        unsafe {
            let hmod = LoadLibraryW(dll.as_ptr());
            if hmod.is_null() {
                return None;
            }
            let proc_addr = GetProcAddress(hmod, c"DWriteCreateFactory".as_ptr().cast());
            if proc_addr.is_null() {
                return None;
            }
            let create: FnDWriteCreateFactory = std::mem::transmute(proc_addr);
            let mut raw = null_mut();
            if create(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWRITE_FACTORY, &mut raw) < 0 {
                return None;
            }
            let factory = ComPtr::from_raw(raw)?;
            let factory3 = factory.query_interface(&IID_IDWRITE_FACTORY3);
            let system_fallback = factory
                .query_interface(&IID_IDWRITE_FACTORY2)
                .and_then(|f2| {
                    type FnGetFallback =
                        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
                    let f: FnGetFallback = f2.vtable_fn(26);
                    let mut fb = null_mut();
                    if f(f2.as_ptr(), &mut fb) >= 0 {
                        ComPtr::from_raw(fb)
                    } else {
                        None
                    }
                });
            Some(Self {
                factory,
                factory3,
                system_fallback,
            })
        }
    }
}

fn dwrite_global() -> Option<&'static DWriteGlobal> {
    DWRITE_GLOBAL.get_or_init(DWriteGlobal::init).as_ref()
}

fn build_custom_dwrite_collection() -> Option<Arc<ComPtr>> {
    let dw = dwrite_global()?;
    let f3 = dw.factory3.as_ref()?;
    let paths_lock = LOADED_FONT_PATHS.get()?;
    let paths = paths_lock.lock().ok()?.clone();
    if paths.is_empty() {
        return None;
    }
    unsafe {
        type FnCreateBuilder = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        type FnCreateFontFileRef = unsafe extern "system" fn(
            *mut c_void,
            *const u16,
            *const c_void,
            *mut *mut c_void,
        ) -> HRESULT;
        type FnAddFontFile = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
        type FnCreateSet = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        type FnCreateCollection =
            unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;

        let create_builder: FnCreateBuilder = f3.vtable_fn(36);
        let mut raw_builder = null_mut();
        if create_builder(f3.as_ptr(), &mut raw_builder) < 0 {
            return None;
        }
        let builder = ComPtr::from_raw(raw_builder)?;
        let builder1 = builder.query_interface(&IID_IDWRITE_FONT_SET_BUILDER1)?;
        let create_file_ref: FnCreateFontFileRef = dw.factory.vtable_fn(7);
        let add_file: FnAddFontFile = builder1.vtable_fn(7);
        let mut added_any = false;
        for wide_path in &paths {
            let mut raw_ff = null_mut();
            if create_file_ref(dw.factory.as_ptr(), wide_path.as_ptr(), null(), &mut raw_ff) >= 0 {
                if let Some(ff) = ComPtr::from_raw(raw_ff) {
                    if add_file(builder1.as_ptr(), ff.as_ptr()) >= 0 {
                        added_any = true;
                    }
                }
            }
        }
        if !added_any {
            return None;
        }
        let create_set: FnCreateSet = builder.vtable_fn(6);
        let mut raw_set = null_mut();
        if create_set(builder.as_ptr(), &mut raw_set) < 0 {
            return None;
        }
        let font_set = ComPtr::from_raw(raw_set)?;
        let create_col: FnCreateCollection = f3.vtable_fn(37);
        let mut raw_col = null_mut();
        if create_col(f3.as_ptr(), font_set.as_ptr(), &mut raw_col) < 0 {
            return None;
        }
        ComPtr::from_raw(raw_col).map(Arc::new)
    }
}

fn current_custom_collection() -> Option<Arc<ComPtr>> {
    let epoch = FONT_EPOCH.load(Ordering::Relaxed);
    let cell = CUSTOM_DWRITE_COLLECTION.get_or_init(|| Mutex::new((0, None)));
    let mut guard = cell.lock().ok()?;
    if guard.0 != epoch {
        guard.1 = build_custom_dwrite_collection();
        guard.0 = epoch;
    }
    guard.1.clone()
}

fn collection_has_family(col: &ComPtr, wide_family: &[u16]) -> bool {
    type FnFindFamily =
        unsafe extern "system" fn(*mut c_void, *const u16, *mut u32, *mut BOOL) -> HRESULT;
    unsafe {
        let find: FnFindFamily = col.vtable_fn(5);
        let mut idx = 0u32;
        let mut exists: BOOL = 0;
        find(col.as_ptr(), wide_family.as_ptr(), &mut idx, &mut exists) >= 0 && exists != 0
    }
}

pub(crate) struct DWriteLayout {
    layout: ComPtr,
    width: f32,
    height: f32,
}

impl DWriteLayout {
    #[inline]
    pub(crate) fn as_raw(&self) -> *mut c_void {
        self.layout.as_ptr()
    }

    #[inline]
    pub(crate) fn width(&self) -> f32 {
        self.width
    }

    #[inline]
    pub(crate) fn height(&self) -> f32 {
        self.height
    }
}

struct CachedDWriteCtx {
    epoch: u64,
    custom_col: Option<Arc<ComPtr>>,
    formats: HashMap<(u32, bool, String), ComPtr>,
    wide_scratch: Vec<u16>,
    locale_w: Vec<u16>,
}

impl CachedDWriteCtx {
    fn new() -> Self {
        Self {
            epoch: 0,
            custom_col: None,
            formats: HashMap::with_capacity(16),
            wide_scratch: Vec::with_capacity(128),
            locale_w: "en-us\0".encode_utf16().collect(),
        }
    }

    fn get_or_create_format(
        &mut self,
        font_size: f32,
        bold: bool,
        font_family: Option<&str>,
    ) -> Option<*mut c_void> {
        let dw = dwrite_global()?;
        let cur_epoch = FONT_EPOCH.load(Ordering::Relaxed);
        if self.epoch != cur_epoch {
            self.formats.clear();
            self.custom_col = current_custom_collection();
            self.epoch = cur_epoch;
        }
        let size_tenths = (font_size.max(1.0) * 10.0).round() as u32;
        let face = resolve_win32_font_face(font_family);
        let key = (size_tenths, bold, face.clone());
        if let Some(fmt) = self.formats.get(&key) {
            return Some(fmt.as_ptr());
        }
        if self.formats.len() >= HFONT_CACHE_CAP {
            self.formats.clear();
        }
        let face_w: Vec<u16> = face.encode_utf16().chain(std::iter::once(0)).collect();
        let col_ptr = self
            .custom_col
            .as_ref()
            .filter(|col| collection_has_family(col, &face_w))
            .map(|col| col.as_ptr())
            .unwrap_or(null_mut());

        type FnCreateTextFormat = unsafe extern "system" fn(
            *mut c_void,
            *const u16,
            *mut c_void,
            u32,
            u32,
            u32,
            f32,
            *const u16,
            *mut *mut c_void,
        ) -> HRESULT;
        type FnSetWordWrapping = unsafe extern "system" fn(*mut c_void, u32) -> HRESULT;

        unsafe {
            let create_fmt: FnCreateTextFormat = dw.factory.vtable_fn(15);
            let mut raw_fmt = null_mut();
            let weight = if bold {
                DWRITE_FONT_WEIGHT_BOLD
            } else {
                DWRITE_FONT_WEIGHT_NORMAL
            };
            if create_fmt(
                dw.factory.as_ptr(),
                face_w.as_ptr(),
                col_ptr,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font_size.max(1.0),
                self.locale_w.as_ptr(),
                &mut raw_fmt,
            ) < 0
            {
                return None;
            }
            let fmt = ComPtr::from_raw(raw_fmt)?;
            let set_wrap: FnSetWordWrapping = fmt.vtable_fn(5);
            let _ = set_wrap(fmt.as_ptr(), DWRITE_WORD_WRAPPING_NO_WRAP);
            let ptr = fmt.as_ptr();
            self.formats.insert(key, fmt);
            Some(ptr)
        }
    }
}

thread_local! {
    static DWRITE_CTX: RefCell<CachedDWriteCtx> = RefCell::new(CachedDWriteCtx::new());
}

pub(crate) fn create_dwrite_text_layout(
    text: &str,
    font_size: f32,
    bold: bool,
    font_family: Option<&str>,
) -> Option<DWriteLayout> {
    let dw = dwrite_global()?;
    DWRITE_CTX.with(|cell| {
        let mut ctx = cell.borrow_mut();
        let fmt_ptr = ctx.get_or_create_format(font_size, bold, font_family)?;
        ctx.wide_scratch.clear();
        ctx.wide_scratch.extend(text.encode_utf16());

        type FnCreateLayout = unsafe extern "system" fn(
            *mut c_void,
            *const u16,
            u32,
            *mut c_void,
            f32,
            f32,
            *mut *mut c_void,
        ) -> HRESULT;
        type FnGetMetrics =
            unsafe extern "system" fn(*mut c_void, *mut DWriteTextMetrics) -> HRESULT;
        type FnSetFontFallback = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;

        unsafe {
            let create_layout: FnCreateLayout = dw.factory.vtable_fn(18);
            let mut raw_layout = null_mut();
            if create_layout(
                dw.factory.as_ptr(),
                ctx.wide_scratch.as_ptr(),
                ctx.wide_scratch.len() as u32,
                fmt_ptr,
                100_000.0,
                10_000.0,
                &mut raw_layout,
            ) < 0
            {
                return None;
            }
            let layout = ComPtr::from_raw(raw_layout)?;
            if let Some(fb) = dw.system_fallback.as_ref() {
                if let Some(l2) = layout.query_interface(&IID_IDWRITE_TEXT_LAYOUT2) {
                    let set_fb: FnSetFontFallback = l2.vtable_fn(78);
                    let _ = set_fb(l2.as_ptr(), fb.as_ptr());
                }
            }
            let get_metrics: FnGetMetrics = layout.vtable_fn(60);
            let mut metrics = DWriteTextMetrics::default();
            if get_metrics(layout.as_ptr(), &mut metrics) < 0 {
                return None;
            }
            Some(DWriteLayout {
                layout,
                width: metrics.width_including_trailing_whitespace.max(0.0),
                height: metrics.height.max(font_size * 1.2),
            })
        }
    })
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
    if let Some(layout) = create_dwrite_text_layout(text, font_size, bold, font_family) {
        return Some((layout.width(), layout.height()));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directwrite_initializes_and_measures_rupee_fallback() {
        let plain =
            measure_text_gdi_with_font("Plan 499 INR", 14.0, false, None).expect("dwrite plan");
        let with_rupee =
            measure_text_gdi_with_font("Plan ₹499 INR", 14.0, false, None).expect("dwrite rupee");
        assert!(
            with_rupee.0 > plain.0,
            "Expected ₹ glyph fallback to contribute width: with_rupee={} vs plain={}",
            with_rupee.0,
            plain.0
        );
        assert!(with_rupee.1 > 10.0);

        let otf = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app")
            .join("public")
            .join("fonts")
            .join("MagettasDEMO.otf");
        if otf.is_file() {
            register_custom_font_files(&[otf.as_path()], Some("Magettas DEMO"));
            let custom_plain =
                measure_text_gdi_with_font("Plan 499 INR", 14.0, false, Some("display"))
                    .expect("dwrite custom plain");
            let custom_rupee =
                measure_text_gdi_with_font("Plan ₹499 INR", 14.0, false, Some("display"))
                    .expect("dwrite custom rupee");
            assert!(custom_rupee.0 > custom_plain.0);
        }
    }
}
