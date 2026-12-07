//! Native Win32 desktop preview backend for `pingnative dev desktop`.
//! Uses Per-Monitor DPI awareness, double-buffered GDI/GDI+ rendering, and ClearType fonts
//! directly with zero external crates or WebView.

#![allow(
    non_camel_case_types,
    non_snake_case,
    dead_code,
    clippy::upper_case_acronyms
)]

use std::ffi::c_void;
use std::io::Write;
use std::ptr::{null, null_mut};
use std::time::Instant;

use pingnative_css::Color;
use pingnative_runtime::NativeApp;

use crate::win32_font::{create_dwrite_text_layout, ComPtr, DWriteLayout, Guid};
use crate::{DrawCommand, MonotonicFrameScheduler, PingEngine};

type HWND = *mut c_void;
type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HINSTANCE = *mut c_void;
type HMODULE = *mut c_void;
type HBRUSH = *mut c_void;
type HPEN = *mut c_void;
type HFONT = *mut c_void;
type HGDIOBJ = *mut c_void;
type HCURSOR = *mut c_void;
type HICON = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type UINT = u32;
type DWORD = u32;
type BOOL = i32;
type COLORREF = u32;

const WM_DESTROY: UINT = 0x0002;
const WM_SIZE: UINT = 0x0005;
const WM_PAINT: UINT = 0x000F;
const WM_QUIT: UINT = 0x0012;
const WM_ERASEBKGND: UINT = 0x0014;
const PM_REMOVE: UINT = 0x0001;
const WM_KEYDOWN: UINT = 0x0100;
const WM_CHAR: UINT = 0x0102;
const WM_TIMER: UINT = 0x0113;
const WM_LBUTTONDOWN: UINT = 0x0201;
const WM_MOUSEWHEEL: UINT = 0x020A;
const WM_GETOBJECT: UINT = 0x003D;
const WM_SETICON: UINT = 0x0080;
const WM_DPICHANGED: UINT = 0x02E0;
const ICON_SMALL: WPARAM = 0;
const ICON_BIG: WPARAM = 1;
const IMAGE_ICON: UINT = 1;
const LR_LOADFROMFILE: UINT = 0x0010;
const LR_DEFAULTSIZE: UINT = 0x0040;
const SM_CXICON: i32 = 11;
const SM_CXSMICON: i32 = 49;
const VK_BACK: WPARAM = 0x08;
const VK_TAB: WPARAM = 0x09;
const VK_RETURN: WPARAM = 0x0D;
const VK_ESCAPE: WPARAM = 0x1B;
const VK_END: WPARAM = 0x23;
const VK_HOME: WPARAM = 0x24;
const VK_LEFT: WPARAM = 0x25;
const VK_RIGHT: WPARAM = 0x27;
const VK_DELETE: WPARAM = 0x2E;
const RELOAD_TIMER_ID: usize = 1;
const CS_HREDRAW: UINT = 0x0002;
const CS_VREDRAW: UINT = 0x0001;
const WS_OVERLAPPEDWINDOW: DWORD = 0x00CF0000;
const CW_USEDEFAULT: i32 = -2147483648;
const SW_SHOW: i32 = 5;
const SWP_NOZORDER: UINT = 0x0004;
const SWP_NOACTIVATE: UINT = 0x0010;
const TRANSPARENT_BK: i32 = 1;
const PS_SOLID: i32 = 0;
const IDC_ARROW: usize = 32512;
const GWLP_USERDATA: i32 = -21;
const SRCCOPY: DWORD = 0x00CC0020;
const LOGPIXELSX: i32 = 88;

#[repr(C)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
struct SIZE {
    cx: i32,
    cy: i32,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: UINT,
    wParam: WPARAM,
    lParam: LPARAM,
    time: DWORD,
    pt: POINT,
}

#[repr(C)]
struct PAINTSTRUCT {
    hdc: HDC,
    fErase: BOOL,
    rcPaint: RECT,
    fRestore: BOOL,
    fIncUpdate: BOOL,
    rgbReserved: [u8; 32],
}

#[repr(C)]
struct WNDCLASSW {
    style: UINT,
    lpfnWndProc: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: *mut c_void,
    hCursor: HCURSOR,
    hbrBackground: HBRUSH,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lpModuleName: *const u16) -> HINSTANCE;
    fn LoadLibraryW(lpLibFileName: *const u16) -> HMODULE;
    fn GetProcAddress(hModule: HMODULE, lpProcName: *const u8) -> *const c_void;
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(lpWndClass: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(
        dwExStyle: DWORD,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: DWORD,
        X: i32,
        Y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: HWND,
        hMenu: *mut c_void,
        hInstance: HINSTANCE,
        lpParam: *mut c_void,
    ) -> HWND;
    fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> BOOL;
    fn UpdateWindow(hWnd: HWND) -> BOOL;
    fn DestroyWindow(hWnd: HWND) -> BOOL;
    fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: UINT, wMsgFilterMax: UINT) -> BOOL;
    fn PeekMessageW(
        lpMsg: *mut MSG,
        hWnd: HWND,
        wMsgFilterMin: UINT,
        wMsgFilterMax: UINT,
        wRemoveMsg: UINT,
    ) -> BOOL;
    fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    fn DispatchMessageW(lpMsg: *const MSG) -> LRESULT;
    fn PostQuitMessage(nExitCode: i32);
    fn DefWindowProcW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn BeginPaint(hWnd: HWND, lpPaint: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(hWnd: HWND, lpPaint: *const PAINTSTRUCT) -> BOOL;
    fn InvalidateRect(hWnd: HWND, lpRect: *const RECT, bErase: BOOL) -> BOOL;
    fn GetClientRect(hWnd: HWND, lpRect: *mut RECT) -> BOOL;
    fn AdjustWindowRectEx(lpRect: *mut RECT, dwStyle: DWORD, bMenu: BOOL, dwExStyle: DWORD)
        -> BOOL;
    fn SetWindowPos(
        hWnd: HWND,
        hWndInsertAfter: HWND,
        X: i32,
        Y: i32,
        cx: i32,
        cy: i32,
        uFlags: UINT,
    ) -> BOOL;
    fn LoadCursorW(hInstance: HINSTANCE, lpCursorName: *const u16) -> HCURSOR;
    fn LoadImageW(
        hInst: HINSTANCE,
        name: *const u16,
        img_type: UINT,
        cx: i32,
        cy: i32,
        fu_load: UINT,
    ) -> *mut c_void;
    fn CreateIconFromResourceEx(
        presbits: *const u8,
        dwResSize: DWORD,
        fIcon: BOOL,
        dwVer: DWORD,
        cxDesired: i32,
        cyDesired: i32,
        Flags: UINT,
    ) -> HICON;
    fn DestroyIcon(hIcon: HICON) -> BOOL;
    fn SendMessageW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn GetSystemMetrics(nIndex: i32) -> i32;
    fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: isize) -> isize;
    fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> isize;
    fn SetTimer(hWnd: HWND, nIDEvent: usize, uElapse: UINT, lpTimerFunc: *const c_void) -> usize;
    fn KillTimer(hWnd: HWND, uIDEvent: usize) -> BOOL;
    fn GetDC(hWnd: HWND) -> HDC;
    fn ReleaseDC(hWnd: HWND, hDC: HDC) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> BOOL;
    fn CreateCompatibleBitmap(hdc: HDC, cx: i32, cy: i32) -> HBITMAP;
    fn BitBlt(
        hdc: HDC,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        hdcSrc: HDC,
        x1: i32,
        y1: i32,
        rop: DWORD,
    ) -> BOOL;
    fn CreateSolidBrush(color: COLORREF) -> HBRUSH;
    fn GetStockObject(i: i32) -> HGDIOBJ;
    fn CreatePen(iStyle: i32, cWidth: i32, color: COLORREF) -> HPEN;
    fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    fn RoundRect(
        hdc: HDC,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        width: i32,
        height: i32,
    ) -> BOOL;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn SetTextColor(hdc: HDC, color: COLORREF) -> COLORREF;
    fn TextOutW(hdc: HDC, x: i32, y: i32, lpString: *const u16, c: i32) -> BOOL;
    fn GetTextExtentPoint32W(hdc: HDC, lpString: *const u16, c: i32, psizl: *mut SIZE) -> BOOL;
    fn FillRect(hdc: HDC, lprc: *const RECT, hbr: HBRUSH) -> i32;
    fn GetDeviceCaps(hdc: HDC, index: i32) -> i32;
    fn SaveDC(hdc: HDC) -> i32;
    fn RestoreDC(hdc: HDC, nSavedDC: i32) -> BOOL;
    fn IntersectClipRect(hdc: HDC, left: i32, top: i32, right: i32, bottom: i32) -> i32;
}

#[repr(C)]
struct GdiplusStartupInput {
    gdiplus_version: u32,
    debug_event_callback: *const c_void,
    suppress_background_thread: BOOL,
    suppress_external_codecs: BOOL,
}

type FnGdiplusStartup =
    unsafe extern "system" fn(*mut usize, *const GdiplusStartupInput, *mut c_void) -> i32;
type FnGdiplusShutdown = unsafe extern "system" fn(usize);
type FnGdipCreateFromHDC = unsafe extern "system" fn(HDC, *mut *mut c_void) -> i32;
type FnGdipDeleteGraphics = unsafe extern "system" fn(*mut c_void) -> i32;
type FnGdipSetSmoothingMode = unsafe extern "system" fn(*mut c_void, i32) -> i32;
type FnGdipSetPixelOffsetMode = unsafe extern "system" fn(*mut c_void, i32) -> i32;
type FnGdipCreateSolidFill = unsafe extern "system" fn(u32, *mut *mut c_void) -> i32;
type FnGdipDeleteBrush = unsafe extern "system" fn(*mut c_void) -> i32;
type FnGdipCreatePen1 = unsafe extern "system" fn(u32, f32, i32, *mut *mut c_void) -> i32;
type FnGdipDeletePen = unsafe extern "system" fn(*mut c_void) -> i32;
type FnGdipCreatePath = unsafe extern "system" fn(i32, *mut *mut c_void) -> i32;
type FnGdipDeletePath = unsafe extern "system" fn(*mut c_void) -> i32;
type FnGdipAddPathArc = unsafe extern "system" fn(*mut c_void, f32, f32, f32, f32, f32, f32) -> i32;
type FnGdipClosePathFigure = unsafe extern "system" fn(*mut c_void) -> i32;
type FnGdipFillPath = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;
type FnGdipDrawPath = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;
type FnGdipFillRectangle =
    unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
type FnGdipDrawRectangle =
    unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
type FnGdipFillEllipse =
    unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
type FnGdipDrawEllipse =
    unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
type FnGdipDrawLine =
    unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
type FnGdipAddPathLine = unsafe extern "system" fn(*mut c_void, f32, f32, f32, f32) -> i32;
type FnGdipLoadImageFromFile = unsafe extern "system" fn(*const u16, *mut *mut c_void) -> i32;
type FnGdipLoadImageFromStream = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
type FnGdipDrawImageRect =
    unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
type FnGdipSetClipPath = unsafe extern "system" fn(*mut c_void, *mut c_void, i32) -> i32;
type FnGdipResetClip = unsafe extern "system" fn(*mut c_void) -> i32;
type FnGdipCreateHICONFromBitmap = unsafe extern "system" fn(*mut c_void, *mut HICON) -> i32;
type FnGdipDisposeImage = unsafe extern "system" fn(*mut c_void) -> i32;

struct GdiPlusApi {
    token: usize,
    shutdown: FnGdiplusShutdown,
    create_from_hdc: FnGdipCreateFromHDC,
    delete_graphics: FnGdipDeleteGraphics,
    set_smoothing_mode: FnGdipSetSmoothingMode,
    set_pixel_offset_mode: FnGdipSetPixelOffsetMode,
    create_solid_fill: FnGdipCreateSolidFill,
    delete_brush: FnGdipDeleteBrush,
    create_pen1: FnGdipCreatePen1,
    delete_pen: FnGdipDeletePen,
    create_path: FnGdipCreatePath,
    delete_path: FnGdipDeletePath,
    add_path_arc: FnGdipAddPathArc,
    close_path_figure: FnGdipClosePathFigure,
    fill_path: FnGdipFillPath,
    draw_path: FnGdipDrawPath,
    fill_rectangle: FnGdipFillRectangle,
    draw_rectangle: FnGdipDrawRectangle,
    fill_ellipse: FnGdipFillEllipse,
    draw_ellipse: FnGdipDrawEllipse,
    draw_line: FnGdipDrawLine,
    add_path_line: FnGdipAddPathLine,
    load_image_file: FnGdipLoadImageFromFile,
    load_image_stream: FnGdipLoadImageFromStream,
    draw_image_rect: FnGdipDrawImageRect,
    set_clip_path: Option<FnGdipSetClipPath>,
    reset_clip: Option<FnGdipResetClip>,
    create_hicon_from_bitmap: Option<FnGdipCreateHICONFromBitmap>,
    dispose_image: Option<FnGdipDisposeImage>,
}

impl GdiPlusApi {
    unsafe fn load() -> Option<Self> {
        let dll_name = to_wide("gdiplus.dll");
        let hmod = LoadLibraryW(dll_name.as_ptr());
        if hmod.is_null() {
            return None;
        }
        macro_rules! load_sym {
            ($name:literal, $ty:ty) => {{
                let ptr = GetProcAddress(hmod, concat!($name, "\0").as_ptr());
                if ptr.is_null() {
                    return None;
                }
                std::mem::transmute::<*const c_void, $ty>(ptr)
            }};
        }
        let startup = load_sym!("GdiplusStartup", FnGdiplusStartup);
        let shutdown = load_sym!("GdiplusShutdown", FnGdiplusShutdown);
        let input = GdiplusStartupInput {
            gdiplus_version: 1,
            debug_event_callback: null(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        let mut token = 0usize;
        if startup(&mut token, &input, null_mut()) != 0 {
            return None;
        }
        Some(Self {
            token,
            shutdown,
            create_from_hdc: load_sym!("GdipCreateFromHDC", FnGdipCreateFromHDC),
            delete_graphics: load_sym!("GdipDeleteGraphics", FnGdipDeleteGraphics),
            set_smoothing_mode: load_sym!("GdipSetSmoothingMode", FnGdipSetSmoothingMode),
            set_pixel_offset_mode: load_sym!("GdipSetPixelOffsetMode", FnGdipSetPixelOffsetMode),
            create_solid_fill: load_sym!("GdipCreateSolidFill", FnGdipCreateSolidFill),
            delete_brush: load_sym!("GdipDeleteBrush", FnGdipDeleteBrush),
            create_pen1: load_sym!("GdipCreatePen1", FnGdipCreatePen1),
            delete_pen: load_sym!("GdipDeletePen", FnGdipDeletePen),
            create_path: load_sym!("GdipCreatePath", FnGdipCreatePath),
            delete_path: load_sym!("GdipDeletePath", FnGdipDeletePath),
            add_path_arc: load_sym!("GdipAddPathArc", FnGdipAddPathArc),
            close_path_figure: load_sym!("GdipClosePathFigure", FnGdipClosePathFigure),
            fill_path: load_sym!("GdipFillPath", FnGdipFillPath),
            draw_path: load_sym!("GdipDrawPath", FnGdipDrawPath),
            fill_rectangle: load_sym!("GdipFillRectangle", FnGdipFillRectangle),
            draw_rectangle: load_sym!("GdipDrawRectangle", FnGdipDrawRectangle),
            fill_ellipse: load_sym!("GdipFillEllipse", FnGdipFillEllipse),
            draw_ellipse: load_sym!("GdipDrawEllipse", FnGdipDrawEllipse),
            draw_line: load_sym!("GdipDrawLine", FnGdipDrawLine),
            add_path_line: load_sym!("GdipAddPathLine", FnGdipAddPathLine),
            load_image_file: load_sym!("GdipLoadImageFromFile", FnGdipLoadImageFromFile),
            load_image_stream: load_sym!("GdipLoadImageFromStream", FnGdipLoadImageFromStream),
            draw_image_rect: load_sym!("GdipDrawImageRect", FnGdipDrawImageRect),
            set_clip_path: {
                let ptr = GetProcAddress(hmod, c"GdipSetClipPath".as_ptr().cast());
                if ptr.is_null() {
                    None
                } else {
                    Some(std::mem::transmute::<*const c_void, FnGdipSetClipPath>(ptr))
                }
            },
            reset_clip: {
                let ptr = GetProcAddress(hmod, c"GdipResetClip".as_ptr().cast());
                if ptr.is_null() {
                    None
                } else {
                    Some(std::mem::transmute::<*const c_void, FnGdipResetClip>(ptr))
                }
            },
            create_hicon_from_bitmap: {
                let ptr = GetProcAddress(hmod, c"GdipCreateHICONFromBitmap".as_ptr().cast());
                if ptr.is_null() {
                    None
                } else {
                    Some(std::mem::transmute::<
                        *const c_void,
                        FnGdipCreateHICONFromBitmap,
                    >(ptr))
                }
            },
            dispose_image: {
                let ptr = GetProcAddress(hmod, c"GdipDisposeImage".as_ptr().cast());
                if ptr.is_null() {
                    None
                } else {
                    Some(std::mem::transmute::<*const c_void, FnGdipDisposeImage>(
                        ptr,
                    ))
                }
            },
        })
    }

    unsafe fn cached_image(&self, src: &str) -> Option<*mut c_void> {
        use std::collections::HashMap;
        use std::sync::{Mutex, OnceLock};

        static CACHE: OnceLock<Mutex<HashMap<String, Option<usize>>>> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(guard) = cache.lock() {
            if let Some(entry) = guard.get(src) {
                return entry.map(|p| p as *mut c_void);
            }
        }

        let loaded = self.load_image_uncached(src);
        if let Ok(mut guard) = cache.lock() {
            guard.insert(src.to_string(), loaded.map(|p| p as usize));
        }
        loaded
    }

    unsafe fn load_image_uncached(&self, src: &str) -> Option<*mut c_void> {
        if src.starts_with("http://") || src.starts_with("https://") {
            let bytes = pingnative_runtime::http_fetch_bytes(src).ok()?;
            return self.load_image_from_bytes(&bytes);
        }
        let rel = pingnative_runtime::normalize_public_asset_rel(src);
        let mut candidates = Vec::new();
        if !rel.is_empty() {
            if let Some(root) = std::env::var_os("PINGNATIVE_ASSET_ROOT") {
                let base = std::path::PathBuf::from(root);
                candidates.push(base.join("public").join(&rel));
                candidates.push(base.join(&rel));
            }
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    candidates.push(dir.join("public").join(&rel));
                    candidates.push(dir.join(&rel));
                }
            }
            candidates.push(std::path::PathBuf::from("public").join(&rel));
            candidates.push(std::path::PathBuf::from(&rel));
        }
        candidates.push(std::path::PathBuf::from(src));
        let path = candidates.into_iter().find(|p| p.is_file())?;
        let wide = to_wide(&path.to_string_lossy());
        let mut img = null_mut();
        if (self.load_image_file)(wide.as_ptr(), &mut img) == 0 && !img.is_null() {
            Some(img)
        } else {
            None
        }
    }

    unsafe fn load_image_from_bytes(&self, bytes: &[u8]) -> Option<*mut c_void> {
        type FnGlobalAlloc = unsafe extern "system" fn(u32, usize) -> *mut c_void;
        type FnGlobalLock = unsafe extern "system" fn(*mut c_void) -> *mut c_void;
        type FnGlobalUnlock = unsafe extern "system" fn(*mut c_void) -> i32;
        type FnCreateStreamOnHGlobal =
            unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> i32;

        let k32 = LoadLibraryW(to_wide("kernel32.dll").as_ptr());
        let ole = LoadLibraryW(to_wide("ole32.dll").as_ptr());
        if k32.is_null() || ole.is_null() {
            return None;
        }
        let p_alloc = GetProcAddress(k32, c"GlobalAlloc".as_ptr().cast());
        let p_lock = GetProcAddress(k32, c"GlobalLock".as_ptr().cast());
        let p_unlock = GetProcAddress(k32, c"GlobalUnlock".as_ptr().cast());
        let p_stream = GetProcAddress(ole, c"CreateStreamOnHGlobal".as_ptr().cast());
        if p_alloc.is_null() || p_lock.is_null() || p_unlock.is_null() || p_stream.is_null() {
            return None;
        }
        let g_alloc: FnGlobalAlloc = std::mem::transmute(p_alloc);
        let g_lock: FnGlobalLock = std::mem::transmute(p_lock);
        let g_unlock: FnGlobalUnlock = std::mem::transmute(p_unlock);
        let mk_stream: FnCreateStreamOnHGlobal = std::mem::transmute(p_stream);

        let hmem = g_alloc(0x0002, bytes.len());
        if hmem.is_null() {
            return None;
        }
        let dst = g_lock(hmem) as *mut u8;
        if dst.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
        let _ = g_unlock(hmem);

        let mut stream = null_mut();
        if mk_stream(hmem, 1, &mut stream) != 0 || stream.is_null() {
            return None;
        }
        let mut img = null_mut();
        if (self.load_image_stream)(stream, &mut img) == 0 && !img.is_null() {
            Some(img)
        } else {
            None
        }
    }

    unsafe fn rounded_rect_path(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut c_void {
        let mut path = null_mut();
        if (self.create_path)(0, &mut path) != 0 || path.is_null() {
            return null_mut();
        }
        let d = r * 2.0;
        (self.add_path_arc)(path, x, y, d, d, 180.0, 90.0);
        (self.add_path_arc)(path, x + w - d, y, d, d, 270.0, 90.0);
        (self.add_path_arc)(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        (self.add_path_arc)(path, x, y + h - d, d, d, 90.0, 90.0);
        (self.close_path_figure)(path);
        path
    }
}

impl Drop for GdiPlusApi {
    fn drop(&mut self) {
        unsafe {
            (self.shutdown)(self.token);
        }
    }
}

fn enable_per_monitor_dpi_awareness() {
    type FnSetProcessDpiAwarenessContext = unsafe extern "system" fn(isize) -> BOOL;
    type FnSetProcessDPIAware = unsafe extern "system" fn() -> BOOL;

    unsafe {
        let u32_name = to_wide("user32.dll");
        let hmod = LoadLibraryW(u32_name.as_ptr());
        if !hmod.is_null() {
            let p_ctx = GetProcAddress(hmod, c"SetProcessDpiAwarenessContext".as_ptr().cast());
            if !p_ctx.is_null() {
                let f: FnSetProcessDpiAwarenessContext = std::mem::transmute(p_ctx);
                // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
                if f(-4) != 0 {
                    return;
                }
                // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE = -3
                if f(-3) != 0 {
                    return;
                }
            }
            let p_aware = GetProcAddress(hmod, c"SetProcessDPIAware".as_ptr().cast());
            if !p_aware.is_null() {
                let f: FnSetProcessDPIAware = std::mem::transmute(p_aware);
                let _ = f();
            }
        }
    }
}

fn query_window_dpi_scale(hwnd: HWND) -> f32 {
    type FnGetDpiForWindow = unsafe extern "system" fn(HWND) -> UINT;
    type FnGetDpiForSystem = unsafe extern "system" fn() -> UINT;

    unsafe {
        let u32_name = to_wide("user32.dll");
        let hmod = LoadLibraryW(u32_name.as_ptr());
        if !hmod.is_null() {
            if !hwnd.is_null() {
                let ptr = GetProcAddress(hmod, c"GetDpiForWindow".as_ptr().cast());
                if !ptr.is_null() {
                    let f: FnGetDpiForWindow = std::mem::transmute(ptr);
                    let dpi = f(hwnd);
                    if dpi >= 96 {
                        return (dpi as f32) / 96.0;
                    }
                }
            }
            let ptr = GetProcAddress(hmod, c"GetDpiForSystem".as_ptr().cast());
            if !ptr.is_null() {
                let f: FnGetDpiForSystem = std::mem::transmute(ptr);
                let dpi = f();
                if dpi >= 96 {
                    return (dpi as f32) / 96.0;
                }
            }
        }
        let hdc = GetDC(hwnd);
        let dpi = if !hdc.is_null() {
            let d = GetDeviceCaps(hdc, LOGPIXELSX);
            ReleaseDC(hwnd, hdc);
            d
        } else {
            96
        };
        (dpi.max(96) as f32) / 96.0
    }
}

fn adjust_window_size_for_dpi(
    client_w: i32,
    client_h: i32,
    style: DWORD,
    dpi_scale: f32,
) -> (i32, i32) {
    type FnAdjustWindowRectExForDpi =
        unsafe extern "system" fn(*mut RECT, DWORD, BOOL, DWORD, UINT) -> BOOL;

    let mut r = RECT {
        left: 0,
        top: 0,
        right: client_w,
        bottom: client_h,
    };
    let dpi = (96.0 * dpi_scale).round().max(96.0) as UINT;
    unsafe {
        let u32_name = to_wide("user32.dll");
        let hmod = LoadLibraryW(u32_name.as_ptr());
        if !hmod.is_null() {
            let ptr = GetProcAddress(hmod, c"AdjustWindowRectExForDpi".as_ptr().cast());
            if !ptr.is_null() {
                let f: FnAdjustWindowRectExForDpi = std::mem::transmute(ptr);
                if f(&mut r, style, 0, 0, dpi) != 0 {
                    return (r.right - r.left, r.bottom - r.top);
                }
            }
        }
        AdjustWindowRectEx(&mut r, style, 0, 0);
    }
    (r.right - r.left, r.bottom - r.top)
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn colorref(c: Color) -> COLORREF {
    (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16)
}

fn argb_u32(c: Color) -> u32 {
    ((c.a as u32) << 24) | ((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32)
}

fn clamped_round_diameter(border_radius: f32, width: f32, height: f32) -> i32 {
    let max_r = (width * 0.5).min(height * 0.5).max(0.0);
    let eff_r = border_radius.clamp(0.0, max_r);
    (eff_r * 2.0).round() as i32
}

const IID_ID2D1_FACTORY: Guid = Guid {
    data1: 0x06152247,
    data2: 0x6f50,
    data3: 0x465a,
    data4: [0x92, 0x45, 0x11, 0x8b, 0xfd, 0x3b, 0x60, 0x07],
};
const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
const D2D1_ALPHA_MODE_IGNORE: u32 = 3;
const D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE: u32 = 1;
const D2D1_ANTIALIAS_MODE_ALIASED: u32 = 1;
const D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT: u32 = 0x4;

#[repr(C)]
#[derive(Clone, Copy)]
struct D2dPixelFormat {
    format: u32,
    alpha_mode: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D2dRenderTargetProps {
    ty: u32,
    pixel_format: D2dPixelFormat,
    dpi_x: f32,
    dpi_y: f32,
    usage: u32,
    min_level: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D2dColorF {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D2dPoint2f {
    x: f32,
    y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D2dRectF {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

struct Direct2dTextRenderer {
    _factory: ComPtr,
    dc_target: ComPtr,
    brush: ComPtr,
}

impl Direct2dTextRenderer {
    unsafe fn new() -> Option<Self> {
        type FnD2dCreateFactory =
            unsafe extern "system" fn(u32, *const Guid, *const c_void, *mut *mut c_void) -> i32;
        type FnCreateDcRt = unsafe extern "system" fn(
            *mut c_void,
            *const D2dRenderTargetProps,
            *mut *mut c_void,
        ) -> i32;
        type FnCreateSolidBrush = unsafe extern "system" fn(
            *mut c_void,
            *const D2dColorF,
            *const c_void,
            *mut *mut c_void,
        ) -> i32;

        let dll = to_wide("d2d1.dll");
        let hmod = LoadLibraryW(dll.as_ptr());
        if hmod.is_null() {
            return None;
        }
        let proc_addr = GetProcAddress(hmod, c"D2D1CreateFactory".as_ptr().cast());
        if proc_addr.is_null() {
            return None;
        }
        let create_fac: FnD2dCreateFactory = std::mem::transmute(proc_addr);
        let mut raw_fac = null_mut();
        if create_fac(0, &IID_ID2D1_FACTORY, null(), &mut raw_fac) < 0 {
            return None;
        }
        let factory = ComPtr::from_raw(raw_fac)?;
        let props = D2dRenderTargetProps {
            ty: 0,
            pixel_format: D2dPixelFormat {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alpha_mode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpi_x: 96.0,
            dpi_y: 96.0,
            usage: 0,
            min_level: 0,
        };
        let create_dc_rt: FnCreateDcRt = factory.vtable_fn(16);
        let mut raw_rt = null_mut();
        if create_dc_rt(factory.as_ptr(), &props, &mut raw_rt) < 0 {
            return None;
        }
        let dc_target = ComPtr::from_raw(raw_rt)?;
        let create_brush: FnCreateSolidBrush = dc_target.vtable_fn(8);
        let init_color = D2dColorF {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let mut raw_brush = null_mut();
        if create_brush(dc_target.as_ptr(), &init_color, null(), &mut raw_brush) < 0 {
            return None;
        }
        let brush = ComPtr::from_raw(raw_brush)?;
        Some(Self {
            _factory: factory,
            dc_target,
            brush,
        })
    }

    unsafe fn begin(&self, hdc: HDC, client: &RECT, clips: &[D2dRectF]) -> bool {
        type FnBindDc = unsafe extern "system" fn(*mut c_void, HDC, *const RECT) -> i32;
        type FnSetTextAa = unsafe extern "system" fn(*mut c_void, u32);
        type FnBeginDraw = unsafe extern "system" fn(*mut c_void);
        type FnPushClip = unsafe extern "system" fn(*mut c_void, *const D2dRectF, u32);

        let bind_dc: FnBindDc = self.dc_target.vtable_fn(57);
        if bind_dc(self.dc_target.as_ptr(), hdc, client) < 0 {
            return false;
        }
        let set_aa: FnSetTextAa = self.dc_target.vtable_fn(34);
        set_aa(self.dc_target.as_ptr(), D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
        let begin_draw: FnBeginDraw = self.dc_target.vtable_fn(48);
        begin_draw(self.dc_target.as_ptr());
        let push_clip: FnPushClip = self.dc_target.vtable_fn(45);
        for clip in clips {
            push_clip(self.dc_target.as_ptr(), clip, D2D1_ANTIALIAS_MODE_ALIASED);
        }
        true
    }

    unsafe fn draw_layout(&self, x: f32, y: f32, color: Color, layout: &DWriteLayout) {
        type FnSetColor = unsafe extern "system" fn(*mut c_void, *const D2dColorF);
        type FnDrawTextLayout =
            unsafe extern "system" fn(*mut c_void, D2dPoint2f, *mut c_void, *mut c_void, u32);

        let c = D2dColorF {
            r: (color.r as f32) / 255.0,
            g: (color.g as f32) / 255.0,
            b: (color.b as f32) / 255.0,
            a: (color.a as f32) / 255.0,
        };
        let set_color: FnSetColor = self.brush.vtable_fn(8);
        set_color(self.brush.as_ptr(), &c);
        let draw_tl: FnDrawTextLayout = self.dc_target.vtable_fn(28);
        draw_tl(
            self.dc_target.as_ptr(),
            D2dPoint2f { x, y },
            layout.as_raw(),
            self.brush.as_ptr(),
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        );
    }

    unsafe fn end(&self, clip_count: usize) {
        type FnPopClip = unsafe extern "system" fn(*mut c_void);
        type FnEndDraw = unsafe extern "system" fn(*mut c_void, *mut u64, *mut u64) -> i32;

        let pop_clip: FnPopClip = self.dc_target.vtable_fn(46);
        for _ in 0..clip_count {
            pop_clip(self.dc_target.as_ptr());
        }
        let end_draw: FnEndDraw = self.dc_target.vtable_fn(49);
        let _ = end_draw(self.dc_target.as_ptr(), null_mut(), null_mut());
    }
}

trait PreviewBridge {
    fn resize(&mut self, w: f32, h: f32);
    fn click(&mut self, x: f32, y: f32) -> bool;
    fn scroll_by(&mut self, delta_y: f32) -> bool;
    fn text_input(&mut self, text: &str) -> bool;
    fn key_down(&mut self, key: &str) -> bool;
    fn poll_reload(&mut self) -> bool;
    fn layout(&self) -> Option<&crate::LayoutNode>;
    fn draw(
        &self,
        hdc: HDC,
        client: &RECT,
        dpi_scale: f32,
        gdip: Option<&GdiPlusApi>,
        d2d: Option<&Direct2dTextRenderer>,
    );
}

impl<A: NativeApp> PreviewBridge for PingEngine<A> {
    fn resize(&mut self, w: f32, h: f32) {
        PingEngine::resize(self, w, h);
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

    fn poll_reload(&mut self) -> bool {
        PingEngine::poll_reload(self)
    }

    fn layout(&self) -> Option<&crate::LayoutNode> {
        PingEngine::layout(self)
    }

    fn draw(
        &self,
        hdc: HDC,
        client: &RECT,
        dpi_scale: f32,
        gdip: Option<&GdiPlusApi>,
        d2d: Option<&Direct2dTextRenderer>,
    ) {
        let s = dpi_scale.max(1.0);
        unsafe {
            let bg = CreateSolidBrush(colorref(Color::WHITE));
            FillRect(hdc, client, bg);
            DeleteObject(bg);
            SetBkMode(hdc, TRANSPARENT_BK);
        }

        let mut graphics: Option<*mut c_void> = None;
        let mut d2d_active = false;
        let mut clip_stack: Vec<i32> = Vec::new();
        let mut clip_rects: Vec<D2dRectF> = Vec::new();
        let flush_gdip = |gfx_opt: &mut Option<*mut c_void>| {
            if let (Some(g), Some(gfx)) = (gdip, gfx_opt.take()) {
                unsafe {
                    (g.delete_graphics)(gfx);
                }
            }
        };
        let flush_d2d = |active: &mut bool, clips: &[D2dRectF]| {
            if *active {
                if let Some(rt) = d2d {
                    unsafe {
                        rt.end(clips.len());
                    }
                }
                *active = false;
            }
        };
        let get_gdip = |gfx_opt: &mut Option<*mut c_void>,
                        d2d_on: &mut bool,
                        clips: &[D2dRectF]|
         -> Option<*mut c_void> {
            flush_d2d(d2d_on, clips);
            if gfx_opt.is_none() {
                if let Some(g) = gdip {
                    let mut gfx = null_mut();
                    if unsafe { (g.create_from_hdc)(hdc, &mut gfx) } == 0 && !gfx.is_null() {
                        unsafe {
                            (g.set_smoothing_mode)(gfx, 4);
                            (g.set_pixel_offset_mode)(gfx, 4);
                        }
                        *gfx_opt = Some(gfx);
                    }
                }
            }
            *gfx_opt
        };

        for cmd in self.commands() {
            match cmd {
                DrawCommand::FillRect {
                    rect,
                    color,
                    border_radius,
                } => unsafe {
                    let x = rect.x * s;
                    let y = rect.y * s;
                    let w = rect.width * s;
                    let h = rect.height * s;
                    let r = (*border_radius * s).clamp(0.0, (w * 0.5).min(h * 0.5));
                    if let (Some(g), Some(gfx)) =
                        (gdip, get_gdip(&mut graphics, &mut d2d_active, &clip_rects))
                    {
                        let mut brush = null_mut();
                        if (g.create_solid_fill)(argb_u32(*color), &mut brush) == 0
                            && !brush.is_null()
                        {
                            if r > 0.5 {
                                let path = g.rounded_rect_path(x, y, w, h, r);
                                if !path.is_null() {
                                    (g.fill_path)(gfx, brush, path);
                                    (g.delete_path)(path);
                                }
                            } else {
                                (g.fill_rectangle)(gfx, brush, x, y, w, h);
                            }
                            (g.delete_brush)(brush);
                            continue;
                        }
                    }
                    let brush = CreateSolidBrush(colorref(*color));
                    let pen = CreatePen(PS_SOLID, 1, colorref(*color));
                    let old_b = SelectObject(hdc, brush);
                    let old_p = SelectObject(hdc, pen);
                    let d = clamped_round_diameter(*border_radius * s, w, h);
                    RoundRect(
                        hdc,
                        x.round() as i32,
                        y.round() as i32,
                        (x + w).round() as i32,
                        (y + h).round() as i32,
                        d,
                        d,
                    );
                    SelectObject(hdc, old_b);
                    SelectObject(hdc, old_p);
                    DeleteObject(brush);
                    DeleteObject(pen);
                },
                DrawCommand::StrokeRect {
                    rect,
                    color,
                    border_width,
                    border_radius,
                } => unsafe {
                    let x = rect.x * s;
                    let y = rect.y * s;
                    let w = rect.width * s;
                    let h = rect.height * s;
                    let sw = (*border_width * s).max(1.0);
                    let r = (*border_radius * s).clamp(0.0, (w * 0.5).min(h * 0.5));
                    if let (Some(g), Some(gfx)) =
                        (gdip, get_gdip(&mut graphics, &mut d2d_active, &clip_rects))
                    {
                        let mut pen = null_mut();
                        // UnitPixel = 2
                        if (g.create_pen1)(argb_u32(*color), sw, 2, &mut pen) == 0 && !pen.is_null()
                        {
                            if r > 0.5 {
                                let path = g.rounded_rect_path(x, y, w, h, r);
                                if !path.is_null() {
                                    (g.draw_path)(gfx, pen, path);
                                    (g.delete_path)(path);
                                }
                            } else {
                                (g.draw_rectangle)(gfx, pen, x, y, w, h);
                            }
                            (g.delete_pen)(pen);
                            continue;
                        }
                    }
                    let hollow_brush = GetStockObject(5); // NULL_BRUSH
                    let pen = CreatePen(PS_SOLID, sw.round() as i32, colorref(*color));
                    let old_b = SelectObject(hdc, hollow_brush);
                    let old_p = SelectObject(hdc, pen);
                    let d = clamped_round_diameter(*border_radius * s, w, h);
                    RoundRect(
                        hdc,
                        x.round() as i32,
                        y.round() as i32,
                        (x + w).round() as i32,
                        (y + h).round() as i32,
                        d,
                        d,
                    );
                    SelectObject(hdc, old_b);
                    SelectObject(hdc, old_p);
                    DeleteObject(pen);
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
                } => unsafe {
                    flush_gdip(&mut graphics);
                    let phys_size = (*font_size) * s;
                    if let Some(d2d_rt) = d2d {
                        if let Some(dw_layout) = create_dwrite_text_layout(
                            text,
                            phys_size,
                            *bold,
                            font_family.as_deref(),
                        ) {
                            let draw_x = if *center_x && box_rect.width > 0.0 {
                                (box_rect.x * s + (box_rect.width * s - dw_layout.width()) * 0.5)
                                    .round()
                            } else {
                                (*x * s).round()
                            };
                            let draw_y = if *center_y && box_rect.height > 0.0 {
                                (box_rect.y * s + (box_rect.height * s - dw_layout.height()) * 0.5)
                                    .round()
                            } else {
                                (*y * s).round()
                            };
                            if !d2d_active {
                                d2d_active = d2d_rt.begin(hdc, client, &clip_rects);
                            }
                            if d2d_active {
                                d2d_rt.draw_layout(draw_x, draw_y, *color, &dw_layout);
                                continue;
                            }
                        }
                    }
                    flush_d2d(&mut d2d_active, &clip_rects);
                    let font = crate::win32_font::create_ui_font_with_family(
                        phys_size,
                        *bold,
                        font_family.as_deref(),
                    );
                    let old_f = SelectObject(hdc, font);
                    SetTextColor(hdc, colorref(*color));
                    let wtext: Vec<u16> = text.encode_utf16().collect();
                    let mut sz = SIZE { cx: 0, cy: 0 };
                    let measured = !wtext.is_empty()
                        && GetTextExtentPoint32W(hdc, wtext.as_ptr(), wtext.len() as i32, &mut sz)
                            != 0;

                    let draw_x = if *center_x && box_rect.width > 0.0 && measured {
                        (box_rect.x * s + (box_rect.width * s - sz.cx as f32) * 0.5).round() as i32
                    } else {
                        (*x * s).round() as i32
                    };
                    let draw_y = if *center_y && box_rect.height > 0.0 && measured {
                        (box_rect.y * s + (box_rect.height * s - sz.cy as f32) * 0.5).round() as i32
                    } else {
                        (*y * s).round() as i32
                    };

                    TextOutW(hdc, draw_x, draw_y, wtext.as_ptr(), wtext.len() as i32);
                    SelectObject(hdc, old_f);
                    DeleteObject(font);
                },
                DrawCommand::PushClip { rect } => unsafe {
                    flush_gdip(&mut graphics);
                    flush_d2d(&mut d2d_active, &clip_rects);
                    let saved = SaveDC(hdc);
                    clip_stack.push(saved);
                    let x1 = (rect.x * s).floor() as i32;
                    let y1 = (rect.y * s).floor() as i32;
                    let x2 = ((rect.x + rect.width) * s).ceil() as i32;
                    let y2 = ((rect.y + rect.height) * s).ceil() as i32;
                    clip_rects.push(D2dRectF {
                        left: x1 as f32,
                        top: y1 as f32,
                        right: x2 as f32,
                        bottom: y2 as f32,
                    });
                    let _ = IntersectClipRect(hdc, x1, y1, x2, y2);
                },
                DrawCommand::PopClip => unsafe {
                    flush_gdip(&mut graphics);
                    flush_d2d(&mut d2d_active, &clip_rects);
                    let _ = clip_rects.pop();
                    if let Some(saved) = clip_stack.pop() {
                        let _ = RestoreDC(hdc, saved);
                    }
                },
                DrawCommand::DrawImage {
                    rect,
                    src,
                    border_radius,
                } => unsafe {
                    let x = rect.x * s;
                    let y = rect.y * s;
                    let w = rect.width * s;
                    let h = rect.height * s;
                    let r = (*border_radius * s).clamp(0.0, (w * 0.5).min(h * 0.5));
                    if let (Some(g), Some(gfx)) =
                        (gdip, get_gdip(&mut graphics, &mut d2d_active, &clip_rects))
                    {
                        if let Some(img) = g.cached_image(src) {
                            let mut clipped_round = false;
                            if r > 0.5 {
                                if let Some(set_clip) = g.set_clip_path {
                                    let path = g.rounded_rect_path(x, y, w, h, r);
                                    if !path.is_null() {
                                        // CombineModeReplace = 0
                                        clipped_round = set_clip(gfx, path, 0) == 0;
                                        (g.delete_path)(path);
                                    }
                                }
                            }
                            let _ = (g.draw_image_rect)(gfx, img, x, y, w, h);
                            if clipped_round {
                                if let Some(reset_clip) = g.reset_clip {
                                    let _ = reset_clip(gfx);
                                }
                            }
                            continue;
                        }
                    }
                    // Clean visual placeholder when local/remote asset cannot be decoded yet.
                    let bg = CreateSolidBrush(colorref(Color::rgb(226, 232, 240)));
                    let r = RECT {
                        left: x.round() as i32,
                        top: y.round() as i32,
                        right: (x + w).round() as i32,
                        bottom: (y + h).round() as i32,
                    };
                    FillRect(hdc, &r, bg);
                    DeleteObject(bg);
                },
                DrawCommand::DrawSvg { rect, markup } => unsafe {
                    let scaled_rect = crate::LayoutRect {
                        x: rect.x * s,
                        y: rect.y * s,
                        width: rect.width * s,
                        height: rect.height * s,
                    };
                    let prims = crate::svg::parse_svg_primitives(markup, scaled_rect);
                    if let (Some(g), Some(gfx)) =
                        (gdip, get_gdip(&mut graphics, &mut d2d_active, &clip_rects))
                    {
                        for prim in prims {
                            match prim {
                                crate::svg::SvgPrimitive::Rect {
                                    x,
                                    y,
                                    w,
                                    h,
                                    fill,
                                    stroke,
                                    stroke_width,
                                    ..
                                } => {
                                    if let Some(c) = fill {
                                        let mut br = null_mut();
                                        if (g.create_solid_fill)(argb_u32(c), &mut br) == 0 {
                                            let _ = (g.fill_rectangle)(gfx, br, x, y, w, h);
                                            let _ = (g.delete_brush)(br);
                                        }
                                    }
                                    if let Some(c) = stroke {
                                        let mut pen = null_mut();
                                        if (g.create_pen1)(
                                            argb_u32(c),
                                            stroke_width.max(1.0),
                                            2,
                                            &mut pen,
                                        ) == 0
                                        {
                                            let _ = (g.draw_rectangle)(gfx, pen, x, y, w, h);
                                            let _ = (g.delete_pen)(pen);
                                        }
                                    }
                                }
                                crate::svg::SvgPrimitive::Circle {
                                    cx,
                                    cy,
                                    r,
                                    fill,
                                    stroke,
                                    stroke_width,
                                } => {
                                    if let Some(c) = fill {
                                        let mut br = null_mut();
                                        if (g.create_solid_fill)(argb_u32(c), &mut br) == 0 {
                                            let _ = (g.fill_ellipse)(
                                                gfx,
                                                br,
                                                cx - r,
                                                cy - r,
                                                r * 2.0,
                                                r * 2.0,
                                            );
                                            let _ = (g.delete_brush)(br);
                                        }
                                    }
                                    if let Some(c) = stroke {
                                        let mut pen = null_mut();
                                        if (g.create_pen1)(
                                            argb_u32(c),
                                            stroke_width.max(1.0),
                                            2,
                                            &mut pen,
                                        ) == 0
                                        {
                                            let _ = (g.draw_ellipse)(
                                                gfx,
                                                pen,
                                                cx - r,
                                                cy - r,
                                                r * 2.0,
                                                r * 2.0,
                                            );
                                            let _ = (g.delete_pen)(pen);
                                        }
                                    }
                                }
                                crate::svg::SvgPrimitive::Line {
                                    x1,
                                    y1,
                                    x2,
                                    y2,
                                    stroke,
                                    stroke_width,
                                } => {
                                    let mut pen = null_mut();
                                    if (g.create_pen1)(
                                        argb_u32(stroke),
                                        stroke_width.max(1.0),
                                        2,
                                        &mut pen,
                                    ) == 0
                                    {
                                        let _ = (g.draw_line)(gfx, pen, x1, y1, x2, y2);
                                        let _ = (g.delete_pen)(pen);
                                    }
                                }
                                crate::svg::SvgPrimitive::Polyline {
                                    points,
                                    closed,
                                    fill,
                                    stroke,
                                    stroke_width,
                                } => {
                                    let mut path = null_mut();
                                    if points.len() >= 2
                                        && (g.create_path)(0, &mut path) == 0
                                        && !path.is_null()
                                    {
                                        for win in points.windows(2) {
                                            let _ = (g.add_path_line)(
                                                path, win[0].0, win[0].1, win[1].0, win[1].1,
                                            );
                                        }
                                        if closed {
                                            let _ = (g.close_path_figure)(path);
                                        }
                                        if let Some(c) = fill {
                                            let mut br = null_mut();
                                            if (g.create_solid_fill)(argb_u32(c), &mut br) == 0 {
                                                let _ = (g.fill_path)(gfx, br, path);
                                                let _ = (g.delete_brush)(br);
                                            }
                                        }
                                        if let Some(c) = stroke {
                                            let mut pen = null_mut();
                                            if (g.create_pen1)(
                                                argb_u32(c),
                                                stroke_width.max(1.0),
                                                2,
                                                &mut pen,
                                            ) == 0
                                            {
                                                let _ = (g.draw_path)(gfx, pen, path);
                                                let _ = (g.delete_pen)(pen);
                                            }
                                        }
                                        let _ = (g.delete_path)(path);
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }

        while let Some(saved) = clip_stack.pop() {
            unsafe {
                let _ = RestoreDC(hdc, saved);
            }
        }
        flush_d2d(&mut d2d_active, &clip_rects);
        flush_gdip(&mut graphics);
    }
}

fn decode_wm_char(unit: u16, pending_surrogate: &mut Option<u16>) -> Option<char> {
    if (0xD800..=0xDBFF).contains(&unit) {
        *pending_surrogate = Some(unit);
        return None;
    }
    if (0xDC00..=0xDFFF).contains(&unit) {
        if let Some(hi) = pending_surrogate.take() {
            let cp = 0x10000 + ((((hi as u32) - 0xD800) << 10) | ((unit as u32) - 0xDC00));
            return char::from_u32(cp);
        }
        return None;
    }
    *pending_surrogate = None;
    char::from_u32(unit as u32)
}

fn emit_win32_perf_line(perf_out: Option<&str>, line: &str) {
    eprintln!("{line}");
    if let Some(path) = perf_out {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "{line}");
        }
    }
}

struct WindowState {
    bridge: Box<dyn PreviewBridge>,
    dpi_scale: f32,
    gdip: Option<GdiPlusApi>,
    d2d: Option<Direct2dTextRenderer>,
    pending_surrogate: Option<u16>,
    smoke_exit_ms: Option<u64>,
    smoke_painted: bool,
    launch_start: Instant,
    perf_log: bool,
    perf_out: Option<String>,
    first_draw_ms: f64,
    paint_samples_ms: Vec<f64>,
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WindowState;
    match msg {
        WM_ERASEBKGND => 1,
        WM_DPICHANGED => {
            if let Some(state) = unsafe { ptr.as_mut() } {
                let new_dpi = (wparam & 0xFFFF) as f32;
                if new_dpi >= 96.0 {
                    state.dpi_scale = new_dpi / 96.0;
                }
                let suggested = lparam as *const RECT;
                if !suggested.is_null() {
                    let r = unsafe { &*suggested };
                    unsafe {
                        SetWindowPos(
                            hwnd,
                            null_mut(),
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_SIZE => {
            if let Some(state) = unsafe { ptr.as_mut() } {
                let s = state.dpi_scale.max(1.0);
                let width = ((lparam & 0xFFFF) as f32) / s;
                let height = (((lparam >> 16) & 0xFFFF) as f32) / s;
                state.bridge.resize(width, height);
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(state) = unsafe { ptr.as_mut() } {
                let s = state.dpi_scale.max(1.0);
                let x = (((lparam & 0xFFFF) as i16) as f32) / s;
                let y = ((((lparam >> 16) & 0xFFFF) as i16) as f32) / s;
                if state.bridge.click(x, y) {
                    unsafe { InvalidateRect(hwnd, null(), 0) };
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            if let Some(state) = unsafe { ptr.as_mut() } {
                let delta = ((wparam >> 16) as i16) as f32 / 120.0;
                if state.bridge.scroll_by(-delta * 48.0) {
                    unsafe { InvalidateRect(hwnd, null(), 0) };
                }
            }
            0
        }
        WM_KEYDOWN => {
            if let Some(state) = unsafe { ptr.as_mut() } {
                let key = match wparam {
                    VK_BACK => Some("Backspace"),
                    VK_DELETE => Some("Delete"),
                    VK_LEFT => Some("ArrowLeft"),
                    VK_RIGHT => Some("ArrowRight"),
                    VK_HOME => Some("Home"),
                    VK_END => Some("End"),
                    VK_RETURN => Some("Enter"),
                    VK_TAB => Some("Tab"),
                    VK_ESCAPE => Some("Escape"),
                    _ => None,
                };
                if let Some(k) = key {
                    if state.bridge.key_down(k) {
                        unsafe { InvalidateRect(hwnd, null(), 0) };
                    }
                    return 0;
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CHAR => {
            if let Some(state) = unsafe { ptr.as_mut() } {
                let unit = (wparam & 0xFFFF) as u16;
                if let Some(ch) = decode_wm_char(unit, &mut state.pending_surrogate) {
                    if !ch.is_control() {
                        let mut buf = [0u8; 4];
                        let s = ch.encode_utf8(&mut buf);
                        if state.bridge.text_input(s) {
                            unsafe { InvalidateRect(hwnd, null(), 0) };
                        }
                    }
                }
            }
            0
        }
        WM_TIMER => {
            if wparam == RELOAD_TIMER_ID {
                if let Some(state) = unsafe { ptr.as_mut() } {
                    if state.bridge.poll_reload() {
                        unsafe { InvalidateRect(hwnd, null(), 0) };
                    }
                }
            } else if wparam == 2 {
                unsafe {
                    KillTimer(hwnd, 2);
                    PostQuitMessage(0);
                }
            }
            0
        }
        WM_PAINT => {
            let mut ps = std::mem::MaybeUninit::<PAINTSTRUCT>::zeroed();
            let hdc = unsafe { BeginPaint(hwnd, ps.as_mut_ptr()) };
            let mut client = RECT {
                left: 0,
                top: 0,
                right: 800,
                bottom: 600,
            };
            unsafe { GetClientRect(hwnd, &mut client) };
            let cw = (client.right - client.left).max(1);
            let ch = (client.bottom - client.top).max(1);

            if let Some(state) = unsafe { ptr.as_mut() } {
                let paint_t0 = Instant::now();
                unsafe {
                    let mem_dc = CreateCompatibleDC(hdc);
                    let mem_bmp = CreateCompatibleBitmap(hdc, cw, ch);
                    if !mem_dc.is_null() && !mem_bmp.is_null() {
                        let old_bmp = SelectObject(mem_dc, mem_bmp);
                        state.bridge.draw(
                            mem_dc,
                            &client,
                            state.dpi_scale,
                            state.gdip.as_ref(),
                            state.d2d.as_ref(),
                        );
                        BitBlt(hdc, 0, 0, cw, ch, mem_dc, 0, 0, SRCCOPY);
                        SelectObject(mem_dc, old_bmp);
                        DeleteObject(mem_bmp);
                        DeleteDC(mem_dc);
                    } else {
                        if !mem_bmp.is_null() {
                            DeleteObject(mem_bmp);
                        }
                        if !mem_dc.is_null() {
                            DeleteDC(mem_dc);
                        }
                        state.bridge.draw(
                            hdc,
                            &client,
                            state.dpi_scale,
                            state.gdip.as_ref(),
                            state.d2d.as_ref(),
                        );
                    }
                }
                let draw_ms = paint_t0.elapsed().as_secs_f64() * 1000.0;
                if state.perf_log {
                    state.paint_samples_ms.push(draw_ms);
                }
                if !state.smoke_painted {
                    state.smoke_painted = true;
                    state.first_draw_ms = draw_ms;
                    if state.perf_log {
                        let ttff_ms = state.launch_start.elapsed().as_secs_f64() * 1000.0;
                        emit_win32_perf_line(
                            state.perf_out.as_deref(),
                            &format!(
                                "[pingnative-win32-perf] ttff_ms={ttff_ms:.2} first_draw_ms={draw_ms:.2}"
                            ),
                        );
                    }
                    if let Some(ms) = state.smoke_exit_ms {
                        unsafe { SetTimer(hwnd, 2, ms.max(50) as UINT, null()) };
                    }
                }
            }
            unsafe { EndPaint(hwnd, ps.as_ptr()) };
            0
        }
        WM_GETOBJECT => {
            if !ptr.is_null() {
                let st = unsafe { &*ptr };
                if lparam == -25 {
                    let count = st
                        .bridge
                        .layout()
                        .map(|l| crate::collect_uia_nodes(l).len())
                        .unwrap_or(0);
                    if count > 0 {
                        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
                    }
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DESTROY => {
            unsafe { KillTimer(hwnd, RELOAD_TIMER_ID) };
            if !ptr.is_null() {
                drop(unsafe { Box::from_raw(ptr) });
                unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
            }
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub fn run_window<A: NativeApp + 'static>(title: &str, app: A, width: i32, height: i32) {
    let launch_start = Instant::now();
    enable_per_monitor_dpi_awareness();
    let initial_scale = query_window_dpi_scale(null_mut());
    let phys_client_w = ((width as f32) * initial_scale).round() as i32;
    let phys_client_h = ((height as f32) * initial_scale).round() as i32;
    let (win_w, win_h) = adjust_window_size_for_dpi(
        phys_client_w,
        phys_client_h,
        WS_OVERLAPPEDWINDOW,
        initial_scale,
    );

    let mut engine = PingEngine::new(app, width as f32, height as f32);
    if let Some(storage_dir) = std::env::var_os("PINGNATIVE_STORAGE_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| pingnative_runtime::default_app_storage_dir("default"))
    {
        engine.set_storage_dir(storage_dir);
    }
    engine.set_device_info(
        "Windows".to_string(),
        "Desktop".to_string(),
        "Microsoft".to_string(),
        env!("CARGO_PKG_VERSION").to_string(),
        false,
        false,
    );
    let perf_fps_mode = std::env::var("PINGNATIVE_PERF_FPS").as_deref() == Ok("1")
        || std::env::var("PINGNATIVE_SUSTAINED_SECS").is_ok();
    let perf_log = perf_fps_mode || std::env::var("PINGNATIVE_PERF_LOG").as_deref() == Ok("1");
    let perf_out = std::env::var("PINGNATIVE_PERF_OUT")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let smoke_exit_ms = if perf_fps_mode {
        None
    } else {
        std::env::var("PINGNATIVE_SMOKE_EXIT_MS")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
    };
    let gdip = unsafe { GdiPlusApi::load() };
    let d2d = unsafe { Direct2dTextRenderer::new() };
    let state = Box::into_raw(Box::new(WindowState {
        bridge: Box::new(engine),
        dpi_scale: initial_scale,
        gdip,
        d2d,
        pending_surrogate: None,
        smoke_exit_ms,
        smoke_painted: false,
        launch_start,
        perf_log,
        perf_out: perf_out.clone(),
        first_draw_ms: 0.0,
        paint_samples_ms: Vec::with_capacity(if perf_fps_mode { 4096 } else { 0 }),
    }));

    unsafe {
        let hinstance = GetModuleHandleW(null());
        let (hicon_big, hicon_small) = load_or_create_window_icons(hinstance, state_gdip(state));
        let class_name = to_wide("PingNativePreviewWindow");
        let title_w = to_wide(title);

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: wnd_proc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: hicon_big,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW as *const u16),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title_w.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            win_w,
            win_h,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        );
        if !hicon_big.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG, hicon_big as LPARAM);
        }
        if !hicon_small.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL, hicon_small as LPARAM);
        }

        let live_scale = query_window_dpi_scale(hwnd);
        if let Some(st) = (state).as_mut() {
            st.dpi_scale = live_scale;
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
        SetTimer(hwnd, RELOAD_TIMER_ID, 250, null());
        ShowWindow(hwnd, SW_SHOW);
        InvalidateRect(hwnd, null(), 0);
        UpdateWindow(hwnd);

        let mut msg = std::mem::MaybeUninit::<MSG>::zeroed();
        if perf_fps_mode {
            let target_hz = std::env::var("PINGNATIVE_TARGET_FPS")
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok())
                .unwrap_or(60)
                .clamp(1, 240);
            let duration_secs = std::env::var("PINGNATIVE_SUSTAINED_SECS")
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .or_else(|| {
                    std::env::var("PINGNATIVE_SMOKE_EXIT_MS")
                        .ok()
                        .and_then(|s| s.trim().parse::<f64>().ok())
                        .map(|ms| (ms / 1000.0).max(0.2))
                })
                .unwrap_or(2.0);
            let mut scheduler = MonotonicFrameScheduler::new(target_hz);
            let bench_start = Instant::now();
            let mut deadline_misses = 0u64;
            let mut compute_overruns = 0u64;
            let mut user_quit = false;

            while bench_start.elapsed().as_secs_f64() < duration_secs {
                let frame_start = Instant::now();
                while PeekMessageW(msg.as_mut_ptr(), null_mut(), 0, 0, PM_REMOVE) != 0 {
                    let m = msg.assume_init_ref();
                    if m.message == WM_QUIT {
                        user_quit = true;
                        break;
                    }
                    TranslateMessage(msg.as_ptr());
                    DispatchMessageW(msg.as_ptr());
                }
                if user_quit {
                    break;
                }
                InvalidateRect(hwnd, null(), 0);
                UpdateWindow(hwnd);
                let step = scheduler.pace_frame(frame_start.elapsed(), false);
                if step.deadline_missed {
                    deadline_misses += 1;
                }
                if step.compute_overrun {
                    compute_overruns += 1;
                }
            }

            let elapsed_ms = bench_start.elapsed().as_secs_f64() * 1000.0;
            if let Some(st) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState).as_mut()
            {
                let mut samples = st.paint_samples_ms.clone();
                let frames = samples.len();
                let actual_fps = if elapsed_ms > 0.0 {
                    (frames as f64) / (elapsed_ms / 1000.0)
                } else {
                    0.0
                };
                samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let avg_draw_ms = if frames > 0 {
                    samples.iter().sum::<f64>() / (frames as f64)
                } else {
                    0.0
                };
                let pct = |p: usize| -> f64 {
                    if samples.is_empty() {
                        0.0
                    } else {
                        samples[((samples.len() - 1) * p) / 100]
                    }
                };
                emit_win32_perf_line(
                    st.perf_out.as_deref(),
                    &format!(
                        "[pingnative-win32-fps] target_hz={target_hz} frames={frames} elapsed_ms={elapsed_ms:.2} actual_fps={actual_fps:.2} avg_draw_ms={avg_draw_ms:.2} p50_draw_ms={:.2} p95_draw_ms={:.2} p99_draw_ms={:.2} deadline_misses={deadline_misses} compute_overruns={compute_overruns}",
                        pct(50),
                        pct(95),
                        pct(99),
                    ),
                );
            }
            if !user_quit {
                DestroyWindow(hwnd);
                while GetMessageW(msg.as_mut_ptr(), null_mut(), 0, 0) > 0 {
                    TranslateMessage(msg.as_ptr());
                    DispatchMessageW(msg.as_ptr());
                }
            }
        } else {
            while GetMessageW(msg.as_mut_ptr(), null_mut(), 0, 0) > 0 {
                TranslateMessage(msg.as_ptr());
                DispatchMessageW(msg.as_ptr());
            }
        }
        if !hicon_small.is_null() && hicon_small != hicon_big {
            DestroyIcon(hicon_small);
        }
        if !hicon_big.is_null() {
            DestroyIcon(hicon_big);
        }
    }
}

unsafe fn state_gdip(state: *mut WindowState) -> Option<&'static GdiPlusApi> {
    state.as_ref().and_then(|s| s.gdip.as_ref())
}

unsafe fn load_or_create_window_icons(
    hinstance: HINSTANCE,
    gdip: Option<&GdiPlusApi>,
) -> (HICON, HICON) {
    let big_px = GetSystemMetrics(SM_CXICON).max(32);
    let small_px = GetSystemMetrics(SM_CXSMICON).max(16);

    // 1. Embedded PE resource #1 (present in standalone `pingnative build windows` executables).
    if !hinstance.is_null() {
        let res_id = std::ptr::without_provenance::<u16>(1);
        let big = LoadImageW(
            hinstance,
            res_id,
            IMAGE_ICON,
            big_px,
            big_px,
            LR_DEFAULTSIZE,
        );
        let small = LoadImageW(
            hinstance,
            res_id,
            IMAGE_ICON,
            small_px,
            small_px,
            LR_DEFAULTSIZE,
        );
        if !big.is_null() && !small.is_null() {
            return (big, small);
        }
        if !big.is_null() {
            return (big, big);
        }
        if !small.is_null() {
            let _ = DestroyIcon(small);
        }
    }

    // 2. Runtime icon file override (`PINGNATIVE_APP_ICON`, `<exe>/app.ico`, `<exe>/app-icon.png`, `<asset_root>/app-icon.png`).
    let mut candidates = Vec::new();
    if let Ok(env_path) = std::env::var("PINGNATIVE_APP_ICON") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            candidates.push(std::path::PathBuf::from(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("app.ico"));
            candidates.push(dir.join("app-icon.png"));
        }
    }
    if let Ok(root) = std::env::var("PINGNATIVE_ASSET_ROOT") {
        let r = std::path::PathBuf::from(root);
        candidates.push(r.join("app.ico"));
        candidates.push(r.join("app-icon.png"));
    }

    for path in candidates {
        if !path.is_file() {
            continue;
        }
        let is_ico = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("ico"));
        if is_ico {
            let wide = to_wide(&path.to_string_lossy());
            let big = LoadImageW(
                null_mut(),
                wide.as_ptr(),
                IMAGE_ICON,
                big_px,
                big_px,
                LR_LOADFROMFILE,
            );
            let small = LoadImageW(
                null_mut(),
                wide.as_ptr(),
                IMAGE_ICON,
                small_px,
                small_px,
                LR_LOADFROMFILE,
            );
            if !big.is_null() || !small.is_null() {
                return (
                    if !big.is_null() { big } else { small },
                    if !small.is_null() { small } else { big },
                );
            }
        } else if let Some(gp) = gdip {
            if let Some(create_hicon) = gp.create_hicon_from_bitmap {
                let wide = to_wide(&path.to_string_lossy());
                let mut bmp: *mut c_void = null_mut();
                if (gp.load_image_file)(wide.as_ptr(), &mut bmp) == 0 && !bmp.is_null() {
                    let mut hicon: HICON = null_mut();
                    let status = create_hicon(bmp, &mut hicon);
                    if let Some(dispose) = gp.dispose_image {
                        let _ = dispose(bmp);
                    }
                    if status == 0 && !hicon.is_null() {
                        return (hicon, hicon);
                    }
                }
            }
        }
    }

    // 3. Built-in PingNative default vector-rendered icon (guarantees non-blank `HICON` everywhere).
    let big = create_default_pn_hicon(big_px as u32);
    let small = create_default_pn_hicon(small_px as u32);
    (big, if !small.is_null() { small } else { big })
}

unsafe fn create_default_pn_hicon(size: u32) -> HICON {
    let w = size.clamp(16, 128) as usize;
    let sf = w as f32;
    let cx = sf * 0.5;
    let cy = sf * 0.5;
    let and_stride = w.div_ceil(32) * 4;
    let mut dib = Vec::with_capacity(40 + w * w * 4 + and_stride * w);
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(w as i32).to_le_bytes());
    dib.extend_from_slice(&((w * 2) as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&((w * w * 4 + and_stride * w) as u32).to_le_bytes());
    dib.extend_from_slice(&[0u8; 16]);

    let seg_dist = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let vx = bx - ax;
        let vy = by - ay;
        let len2 = vx * vx + vy * vy;
        let t = if len2 > 0.0 {
            (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dx = px - (ax + t * vx);
        let dy = py - (ay + t * vy);
        (dx * dx + dy * dy).sqrt()
    };

    let mut rgba_pixels = vec![0u8; w * w * 4];
    for py in 0..w {
        for px in 0..w {
            let x = px as f32 + 0.5;
            let y = py as f32 + 0.5;
            let t = ((x + y) / (2.0 * sf)).clamp(0.0, 1.0);
            let margin = sf * 0.05;
            let rad = sf * 0.22;
            let half = sf * 0.5 - margin - rad;
            let dx = (x - cx).abs() - half;
            let dy = (y - cy).abs() - half;
            let sd = (dx.max(0.0).hypot(dy.max(0.0))) + dx.max(dy).min(0.0) - rad;
            let bg_a = (1.0 - sd).clamp(0.0, 1.0);
            if bg_a <= 0.0 {
                continue;
            }
            let boost = 1.08 - t * 0.20;
            let mut r = (37.0 * boost).clamp(0.0, 255.0);
            let mut g = (99.0 * boost).clamp(0.0, 255.0);
            let mut b = (235.0 * boost).clamp(0.0, 255.0);

            // White 'PN' monogram + subtle ping arc
            let scale = sf * 0.78;
            let nx = (x - cx) / scale + 0.02;
            let ny = (y - cy) / scale + 0.03;
            let gx_p = (nx + 0.155) / 0.105;
            let gy = ny / 0.175;
            let p_d = seg_dist(gx_p, gy, -0.8, -1.0, -0.8, 1.0)
                .min(seg_dist(gx_p, gy, -0.8, -1.0, 0.25, -1.0))
                .min(seg_dist(gx_p, gy, -0.8, 0.05, 0.25, 0.05))
                .min(if gx_p >= 0.25 {
                    ((gx_p - 0.25).hypot(gy + 0.475) - 0.525).abs()
                } else {
                    9.0
                });
            let gx_n = (nx - 0.145) / 0.105;
            let n_d = seg_dist(gx_n, gy, -0.8, -1.0, -0.8, 1.0)
                .min(seg_dist(gx_n, gy, -0.8, -1.0, 0.8, 1.0))
                .min(seg_dist(gx_n, gy, 0.8, -1.0, 0.8, 1.0));
            let aa = (1.15 / scale).max(0.01) / 0.105;
            let stroke = 0.036 / 0.105;
            let fg_cov = (1.0 - (p_d.min(n_d) - stroke) / aa).clamp(0.0, 1.0);
            if fg_cov > 0.0 {
                r = r + (255.0 - r) * fg_cov;
                g = g + (255.0 - g) * fg_cov;
                b = b + (255.0 - b) * fg_cov;
            }
            let idx = (py * w + px) * 4;
            rgba_pixels[idx] = r.round() as u8;
            rgba_pixels[idx + 1] = g.round() as u8;
            rgba_pixels[idx + 2] = b.round() as u8;
            rgba_pixels[idx + 3] = (bg_a * 255.0).round() as u8;
        }
    }

    for y in (0..w).rev() {
        for x in 0..w {
            let idx = (y * w + x) * 4;
            dib.push(rgba_pixels[idx + 2]);
            dib.push(rgba_pixels[idx + 1]);
            dib.push(rgba_pixels[idx]);
            dib.push(rgba_pixels[idx + 3]);
        }
    }
    for y in (0..w).rev() {
        let mut row = vec![0u8; and_stride];
        for x in 0..w {
            if rgba_pixels[(y * w + x) * 4 + 3] == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        dib.extend_from_slice(&row);
    }

    CreateIconFromResourceEx(
        dib.as_ptr(),
        dib.len() as DWORD,
        1,
        0x0003_0000,
        w as i32,
        w as i32,
        0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf16_surrogate_pairs_and_bmp_unicode_chars() {
        let mut pending = None;
        // Telugu 'హ' (0x0C39) + 'ై' (0x0C48)
        assert_eq!(decode_wm_char(0x0C39, &mut pending), Some('హ'));
        assert_eq!(pending, None);
        assert_eq!(decode_wm_char(0x0C48, &mut pending), Some('ై'));
        // Rocket emoji '🚀' (U+1F680 -> 0xD83D, 0xDE80)
        assert_eq!(decode_wm_char(0xD83D, &mut pending), None);
        assert_eq!(pending, Some(0xD83D));
        assert_eq!(decode_wm_char(0xDE80, &mut pending), Some('🚀'));
        assert_eq!(pending, None);
    }

    #[test]
    fn direct2d_draws_crisp_rupee_and_telugu_pixels_into_mem_dc() {
        #[repr(C)]
        struct BitmapInfoHeader {
            bi_size: u32,
            bi_width: i32,
            bi_height: i32,
            bi_planes: u16,
            bi_bit_count: u16,
            bi_compression: u32,
            bi_size_image: u32,
            bi_x_pels_per_meter: i32,
            bi_y_pels_per_meter: i32,
            bi_clr_used: u32,
            bi_clr_important: u32,
        }
        #[link(name = "gdi32")]
        extern "system" {
            fn CreateDIBSection(
                hdc: HDC,
                lpbmi: *const BitmapInfoHeader,
                usage: UINT,
                ppv_bits: *mut *mut c_void,
                h_section: *mut c_void,
                offset: DWORD,
            ) -> HBITMAP;
        }

        let d2d = unsafe { Direct2dTextRenderer::new() }.expect("Direct2dTextRenderer::new");
        let w = 240i32;
        let h = 48i32;
        let bmi = BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: w,
            bi_height: -h,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        };
        unsafe {
            let mem_dc = CreateCompatibleDC(null_mut());
            assert!(!mem_dc.is_null());
            let mut bits: *mut c_void = null_mut();
            let dib = CreateDIBSection(mem_dc, &bmi, 0, &mut bits, null_mut(), 0);
            assert!(!dib.is_null() && !bits.is_null());
            let old_bmp = SelectObject(mem_dc, dib);

            let client = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            let white = CreateSolidBrush(colorref(Color::WHITE));
            FillRect(mem_dc, &client, white);
            DeleteObject(white);

            let layout = create_dwrite_text_layout("₹499 హై 🚀", 18.0, false, Some("Magettas DEMO"))
                .expect("dwrite layout");
            assert!(d2d.begin(mem_dc, &client, &[]));
            d2d.draw_layout(4.0, 4.0, Color::rgb(15, 23, 42), &layout);
            d2d.end(0);

            let pixels = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let non_white = pixels
                .iter()
                .filter(|&&px| (px & 0x00FF_FFFF) != 0x00FF_FFFF)
                .count();
            assert!(
                non_white > 40,
                "Expected Direct2D ClearType text pixels rendered into DIB, got {non_white}"
            );

            SelectObject(mem_dc, old_bmp);
            DeleteObject(dib);
            DeleteDC(mem_dc);
        }
    }

    #[test]
    fn creates_valid_default_win32_hicon_big_and_small() {
        unsafe {
            let (big, small) = load_or_create_window_icons(null_mut(), None);
            assert!(!big.is_null(), "expected non-null Win32 ICON_BIG");
            assert!(!small.is_null(), "expected non-null Win32 ICON_SMALL");
            if small != big {
                DestroyIcon(small);
            }
            DestroyIcon(big);
        }
    }
}
