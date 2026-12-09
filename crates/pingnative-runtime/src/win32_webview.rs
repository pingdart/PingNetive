//! Native Windows Edge WebView2 modal host (`EmbeddedBrowserWebView.dll`)
//! with ephemeral `127.0.0.1` loopback HTTP server and system-browser fallback.

#![allow(
    non_camel_case_types,
    non_snake_case,
    dead_code,
    clippy::upper_case_acronyms
)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HMODULE = *mut c_void;
type HBRUSH = *mut c_void;
type HCURSOR = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type UINT = u32;
type DWORD = u32;
type BOOL = i32;
type HRESULT = i32;

const S_OK: HRESULT = 0;
const COINIT_APARTMENTTHREADED: u32 = 0x2;
const WS_OVERLAPPEDWINDOW: DWORD = 0x00CF_0000;
const WS_VISIBLE: DWORD = 0x1000_0000;
const CW_USEDEFAULT: i32 = -2147483648;
const SW_SHOW: i32 = 5;
const CS_HREDRAW: UINT = 0x0002;
const CS_VREDRAW: UINT = 0x0001;
const IDC_ARROW: usize = 32512;
const GWLP_USERDATA: i32 = -21;

const WM_DESTROY: UINT = 0x0002;
const WM_SIZE: UINT = 0x0005;
const WM_CLOSE: UINT = 0x0010;
const WM_QUIT: UINT = 0x0012;
const WM_USER_WV2_READY: UINT = 0x0400 + 42;
const WM_USER_WV2_FAILED: UINT = 0x0400 + 43;

const HKEY_LOCAL_MACHINE: usize = 0x8000_0002;
const HKEY_CURRENT_USER: usize = 0x8000_0001;
const KEY_READ: u32 = 0x20019;
const REG_SZ: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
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
struct MSG {
    hwnd: HWND,
    message: UINT,
    wParam: WPARAM,
    lParam: LPARAM,
    time: DWORD,
    pt: POINT,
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
    fn GetProcAddress(hModule: HMODULE, lpProcName: *const u8) -> *mut c_void;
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
    fn PostMessageW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> BOOL;
    fn PostQuitMessage(nExitCode: i32);
    fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: UINT, wMsgFilterMax: UINT) -> BOOL;
    fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    fn DispatchMessageW(lpMsg: *const MSG) -> LRESULT;
    fn DefWindowProcW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn GetClientRect(hWnd: HWND, lpRect: *mut RECT) -> BOOL;
    fn GetSystemMetrics(nIndex: i32) -> i32;
    fn LoadCursorW(hInstance: HINSTANCE, lpCursorName: *const u16) -> HCURSOR;
    fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> isize;
    fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: isize) -> isize;
    fn GetSysColorBrush(nIndex: i32) -> HBRUSH;
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(pvReserved: *mut c_void, dwCoInit: u32) -> HRESULT;
    fn CoUninitialize();
}

#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(
        hKey: usize,
        lpSubKey: *const u16,
        ulOptions: u32,
        samDesired: u32,
        phkResult: *mut usize,
    ) -> i32;
    fn RegQueryValueExW(
        hKey: usize,
        lpValueName: *const u16,
        lpReserved: *mut u32,
        lpType: *mut u32,
        lpData: *mut u8,
        lpcbData: *mut u32,
    ) -> i32;
    fn RegCloseKey(hKey: usize) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: HWND,
        lpOperation: *const u16,
        lpFile: *const u16,
        lpParameters: *const u16,
        lpDirectory: *const u16,
        nShowCmd: i32,
    ) -> isize;
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn reg_read_string(root: usize, subkey: &str, value_name: &str) -> Option<String> {
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let mut hkey: usize = 0;
    let rc = unsafe { RegOpenKeyExW(root, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    if rc != 0 || hkey == 0 {
        return None;
    }
    let mut ty: u32 = 0;
    let mut bytes: u32 = 0;
    let rc_size = unsafe {
        RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            null_mut(),
            &mut ty,
            null_mut(),
            &mut bytes,
        )
    };
    if rc_size != 0 || ty != REG_SZ || bytes < 2 {
        unsafe { RegCloseKey(hkey) };
        return None;
    }
    let mut buf = vec![0u8; bytes as usize];
    let rc_val = unsafe {
        RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            null_mut(),
            &mut ty,
            buf.as_mut_ptr(),
            &mut bytes,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if rc_val != 0 {
        return None;
    }
    let u16s: Vec<u16> = buf
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&ch| ch != 0)
        .collect();
    let s = String::from_utf16_lossy(&u16s).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Locates Microsoft Edge WebView2's `EmbeddedBrowserWebView.dll` on Windows.
pub fn find_webview2_dll() -> Option<PathBuf> {
    let arch_sub = if cfg!(target_arch = "x86_64") {
        "EBWebView\\x64\\EmbeddedBrowserWebView.dll"
    } else if cfg!(target_arch = "aarch64") {
        "EBWebView\\arm64\\EmbeddedBrowserWebView.dll"
    } else {
        "EBWebView\\x86\\EmbeddedBrowserWebView.dll"
    };

    for (root, key) in [
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
        ),
        (
            HKEY_CURRENT_USER,
            "SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
        ),
    ] {
        if let Some(ebv) = reg_read_string(root, key, "ebwebview") {
            let p = PathBuf::from(&ebv);
            if p.is_file() {
                return Some(p);
            }
            let sub = p.join(arch_sub);
            if sub.is_file() {
                return Some(sub);
            }
        }
        if let Some(pv) = reg_read_string(root, key, "pv") {
            for base in [
                "C:\\Program Files (x86)\\Microsoft\\EdgeWebView\\Application",
                "C:\\Program Files\\Microsoft\\EdgeWebView\\Application",
            ] {
                let candidate = Path::new(base).join(&pv).join(arch_sub);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    for base in [
        "C:\\Program Files (x86)\\Microsoft\\EdgeWebView\\Application",
        "C:\\Program Files\\Microsoft\\EdgeWebView\\Application",
        "C:\\Program Files (x86)\\Microsoft\\Edge\\Application",
    ] {
        if let Ok(entries) = std::fs::read_dir(base) {
            let mut dirs: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|x| x.path()))
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            dirs.reverse();
            for d in dirs {
                let candidate = d.join(arch_sub);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub fn is_webview2_available() -> bool {
    find_webview2_dll().is_some()
}

type FnCreateWebViewEnvironmentWithOptionsInternal = unsafe extern "system" fn(
    check_edge_version: bool,
    runtime_type: u32,
    user_data_folder: *const u16,
    environment_options: *mut c_void,
    handler: *mut c_void,
) -> HRESULT;

// COM vtable call helpers (minimal wrappers matching WebView2.h vtable order)
#[inline]
unsafe fn com_release(obj: *mut c_void) {
    if obj.is_null() {
        return;
    }
    let vtbl = *(obj as *mut *const *const c_void);
    let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
    let _ = release(obj);
}

#[inline]
unsafe fn com_add_ref(obj: *mut c_void) {
    if obj.is_null() {
        return;
    }
    let vtbl = *(obj as *mut *const *const c_void);
    let add_ref: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(1));
    let _ = add_ref(obj);
}

#[inline]
unsafe fn env_create_controller(env: *mut c_void, hwnd: HWND, handler: *mut c_void) -> HRESULT {
    let vtbl = *(env as *mut *const *const c_void);
    let f: unsafe extern "system" fn(*mut c_void, HWND, *mut c_void) -> HRESULT =
        std::mem::transmute(*vtbl.add(3));
    f(env, hwnd, handler)
}

#[inline]
unsafe fn ctrl_put_is_visible(ctrl: *mut c_void, visible: BOOL) -> HRESULT {
    let vtbl = *(ctrl as *mut *const *const c_void);
    let f: unsafe extern "system" fn(*mut c_void, BOOL) -> HRESULT =
        std::mem::transmute(*vtbl.add(4));
    f(ctrl, visible)
}

#[inline]
unsafe fn ctrl_put_bounds(ctrl: *mut c_void, bounds: RECT) -> HRESULT {
    let vtbl = *(ctrl as *mut *const *const c_void);
    let f: unsafe extern "system" fn(*mut c_void, RECT) -> HRESULT =
        std::mem::transmute(*vtbl.add(6));
    f(ctrl, bounds)
}

#[inline]
unsafe fn ctrl_close(ctrl: *mut c_void) -> HRESULT {
    let vtbl = *(ctrl as *mut *const *const c_void);
    let f: unsafe extern "system" fn(*mut c_void) -> HRESULT = std::mem::transmute(*vtbl.add(24));
    f(ctrl)
}

#[inline]
unsafe fn ctrl_get_core_webview2(ctrl: *mut c_void, out: *mut *mut c_void) -> HRESULT {
    let vtbl = *(ctrl as *mut *const *const c_void);
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT =
        std::mem::transmute(*vtbl.add(25));
    f(ctrl, out)
}

#[inline]
unsafe fn wv_navigate(wv: *mut c_void, uri: *const u16) -> HRESULT {
    let vtbl = *(wv as *mut *const *const c_void);
    let f: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT =
        std::mem::transmute(*vtbl.add(5));
    f(wv, uri)
}

#[repr(C)]
struct ComCallbackVtbl {
    query_interface:
        unsafe extern "system" fn(*mut ComCallback, *const c_void, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut ComCallback) -> u32,
    release: unsafe extern "system" fn(*mut ComCallback) -> u32,
    invoke: unsafe extern "system" fn(*mut ComCallback, HRESULT, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct ComCallback {
    vtbl: *const ComCallbackVtbl,
    refs: AtomicU32,
    hwnd: HWND,
    is_env_stage: bool,
    target_url: String,
    modal_state: *mut ModalWindowState,
}

static COM_CB_VTBL: ComCallbackVtbl = ComCallbackVtbl {
    query_interface: cb_qi,
    add_ref: cb_add_ref,
    release: cb_release,
    invoke: cb_invoke,
};

unsafe extern "system" fn cb_qi(
    this: *mut ComCallback,
    _riid: *const c_void,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return -2147467261; // E_POINTER
    }
    *ppv = this.cast();
    cb_add_ref(this);
    S_OK
}

unsafe extern "system" fn cb_add_ref(this: *mut ComCallback) -> u32 {
    (*this).refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn cb_release(this: *mut ComCallback) -> u32 {
    let prev = (*this).refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this));
        0
    } else {
        prev - 1
    }
}

unsafe extern "system" fn cb_invoke(
    this: *mut ComCallback,
    hr: HRESULT,
    obj: *mut c_void,
) -> HRESULT {
    let cb = &*this;
    if hr < 0 || obj.is_null() {
        let _ = PostMessageW(cb.hwnd, WM_USER_WV2_FAILED, 0, 0);
        return S_OK;
    }
    if cb.is_env_stage {
        let ctrl_cb = Box::into_raw(Box::new(ComCallback {
            vtbl: &COM_CB_VTBL,
            refs: AtomicU32::new(1),
            hwnd: cb.hwnd,
            is_env_stage: false,
            target_url: cb.target_url.clone(),
            modal_state: cb.modal_state,
        }));
        let rc = env_create_controller(obj, cb.hwnd, ctrl_cb.cast());
        cb_release(ctrl_cb);
        if rc < 0 {
            let _ = PostMessageW(cb.hwnd, WM_USER_WV2_FAILED, 0, 0);
        }
    } else {
        let st_ptr = GetWindowLongPtrW(cb.hwnd, GWLP_USERDATA) as *mut ModalWindowState;
        if !st_ptr.is_null() && st_ptr == cb.modal_state {
            com_add_ref(obj);
            let st = &mut *st_ptr;
            st.controller = obj;
            let mut wv: *mut c_void = null_mut();
            if ctrl_get_core_webview2(obj, &mut wv) >= 0 && !wv.is_null() {
                st.webview = wv;
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 520,
                    bottom: 720,
                };
                let _ = GetClientRect(cb.hwnd, &mut rc);
                let _ = ctrl_put_bounds(obj, rc);
                let _ = ctrl_put_is_visible(obj, 1);
                let url_w = to_wide(&cb.target_url);
                let _ = wv_navigate(wv, url_w.as_ptr());
                let _ = PostMessageW(cb.hwnd, WM_USER_WV2_READY, 0, 0);
            } else {
                let _ = PostMessageW(cb.hwnd, WM_USER_WV2_FAILED, 0, 0);
            }
        }
    }
    S_OK
}

struct ModalWindowState {
    controller: *mut c_void,
    webview: *mut c_void,
    target_url: String,
    fallback_opened: Arc<AtomicBool>,
    wv2_failed: bool,
}

unsafe extern "system" fn modal_wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ModalWindowState;
    match msg {
        WM_SIZE => {
            if let Some(st) = ptr.as_ref() {
                if !st.controller.is_null() {
                    let mut rc = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    let _ = GetClientRect(hwnd, &mut rc);
                    let _ = ctrl_put_bounds(st.controller, rc);
                }
            }
            0
        }
        WM_USER_WV2_FAILED => {
            if let Some(st) = ptr.as_mut() {
                st.wv2_failed = true;
                if !st.fallback_opened.swap(true, Ordering::SeqCst) {
                    open_system_browser(&st.target_url);
                }
            }
            let _ = DestroyWindow(hwnd);
            0
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            if !ptr.is_null() {
                let st = Box::from_raw(ptr);
                let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                if !st.webview.is_null() {
                    com_release(st.webview);
                }
                if !st.controller.is_null() {
                    let _ = ctrl_close(st.controller);
                    com_release(st.controller);
                }
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn open_system_browser(url: &str) {
    let op = to_wide("open");
    let target = to_wide(url);
    unsafe {
        let _ = ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOW,
        );
    }
}

fn webview2_user_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("PingNative").join("WebView2");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Runs an Edge WebView2 checkout modal on a background thread and invokes `on_done`
/// with the JSON callback payload (`{"kind":"success"|"dismiss"|"failed","data":...}`).
pub fn launch_checkout_modal_async<F>(
    title: String,
    html_body: String,
    width: i32,
    height: i32,
    on_done: F,
) where
    F: FnOnce(String) + Send + 'static,
{
    std::thread::spawn(move || {
        let hwnd_slot: Arc<Mutex<Option<usize>>> = Arc::new(Mutex::new(None));
        let hwnd_for_post = Arc::clone(&hwnd_slot);
        let fallback_opened = Arc::new(AtomicBool::new(false));

        let server = match crate::checkout_server::spawn_loopback_checkout_server(html_body, move || {
            if let Ok(hguard) = hwnd_for_post.lock() {
                if let Some(raw_hwnd) = *hguard {
                    if raw_hwnd != 0 {
                        unsafe {
                            let _ = PostMessageW(raw_hwnd as HWND, WM_CLOSE, 0, 0);
                        }
                    }
                }
            }
        }) {
            Ok(s) => s,
            Err(e) => {
                on_done(format!(
                    "{{\"kind\":\"failed\",\"data\":{{\"error\":{{\"description\":{:?}}}}}}}",
                    format!("Could not start local checkout bridge: {e}")
                ));
                return;
            }
        };

        let result_slot = server.result_slot;
        let stop_flag = server.stop_flag;
        let target_url = server.target_url;

        let Some(dll_path) = find_webview2_dll() else {
            open_system_browser(&target_url);
            let deadline = std::time::Instant::now() + Duration::from_secs(600);
            while std::time::Instant::now() < deadline {
                if let Ok(guard) = result_slot.lock() {
                    if let Some(ref res) = *guard {
                        stop_flag.store(true, Ordering::Relaxed);
                        on_done(res.clone());
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            stop_flag.store(true, Ordering::Relaxed);
            on_done(r#"{"kind":"dismiss"}"#.to_string());
            return;
        };

        unsafe {
            let co_hr = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED);
            let hmod = LoadLibraryW(to_wide(&dll_path.to_string_lossy()).as_ptr());
            let create_env_fn: Option<FnCreateWebViewEnvironmentWithOptionsInternal> =
                if !hmod.is_null() {
                    let p = GetProcAddress(
                        hmod,
                        c"CreateWebViewEnvironmentWithOptionsInternal"
                            .as_ptr()
                            .cast(),
                    );
                    if p.is_null() {
                        None
                    } else {
                        Some(std::mem::transmute::<
                            *mut c_void,
                            FnCreateWebViewEnvironmentWithOptionsInternal,
                        >(p))
                    }
                } else {
                    None
                };

            let Some(create_env) = create_env_fn else {
                if co_hr >= 0 {
                    CoUninitialize();
                }
                open_system_browser(&target_url);
                let deadline = std::time::Instant::now() + Duration::from_secs(600);
                while std::time::Instant::now() < deadline {
                    if let Ok(guard) = result_slot.lock() {
                        if let Some(ref res) = *guard {
                            stop_flag.store(true, Ordering::Relaxed);
                            on_done(res.clone());
                            return;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                stop_flag.store(true, Ordering::Relaxed);
                on_done(r#"{"kind":"dismiss"}"#.to_string());
                return;
            };

            let hinstance = GetModuleHandleW(null());
            let class_name = to_wide("PingNativeWebViewModal");
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: modal_wnd_proc,
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW as *const u16),
                hbrBackground: GetSysColorBrush(5), // COLOR_WINDOW
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let scr_w = GetSystemMetrics(0).max(800);
            let scr_h = GetSystemMetrics(1).max(600);
            let win_x = ((scr_w - width) / 2).max(20);
            let win_y = ((scr_h - height) / 2).max(20);
            let title_w = to_wide(&title);

            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title_w.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                win_x,
                win_y,
                width,
                height,
                null_mut(),
                null_mut(),
                hinstance,
                null_mut(),
            );
            if hwnd.is_null() {
                if co_hr >= 0 {
                    CoUninitialize();
                }
                stop_flag.store(true, Ordering::Relaxed);
                on_done(r#"{"kind":"dismiss"}"#.to_string());
                return;
            }
            if let Ok(mut hg) = hwnd_slot.lock() {
                *hg = Some(hwnd as usize);
            }

            let state_ptr = Box::into_raw(Box::new(ModalWindowState {
                controller: null_mut(),
                webview: null_mut(),
                target_url: target_url.clone(),
                fallback_opened: Arc::clone(&fallback_opened),
                wv2_failed: false,
            }));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);

            let user_data_w = to_wide(&webview2_user_data_dir().to_string_lossy());
            let env_cb = Box::into_raw(Box::new(ComCallback {
                vtbl: &COM_CB_VTBL,
                refs: AtomicU32::new(1),
                hwnd,
                is_env_stage: true,
                target_url: target_url.clone(),
                modal_state: state_ptr,
            }));
            let hr = create_env(false, 0, user_data_w.as_ptr(), null_mut(), env_cb.cast());
            cb_release(env_cb);
            if hr < 0 {
                let _ = PostMessageW(hwnd, WM_USER_WV2_FAILED, 0, 0);
            }

            let mut msg = std::mem::MaybeUninit::<MSG>::zeroed();
            while GetMessageW(msg.as_mut_ptr(), null_mut(), 0, 0) > 0 {
                let m = msg.assume_init_ref();
                if m.message == WM_QUIT {
                    break;
                }
                TranslateMessage(msg.as_ptr());
                DispatchMessageW(msg.as_ptr());
            }

            if let Ok(mut hg) = hwnd_slot.lock() {
                *hg = None;
            }
            if co_hr >= 0 {
                CoUninitialize();
            }
        }

        if fallback_opened.load(Ordering::SeqCst) {
            let deadline = std::time::Instant::now() + Duration::from_secs(600);
            while std::time::Instant::now() < deadline {
                if let Ok(guard) = result_slot.lock() {
                    if guard.is_some() {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        stop_flag.store(true, Ordering::Relaxed);
        let payload = result_slot
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| r#"{"kind":"dismiss"}"#.to_string());
        on_done(payload);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_edge_webview2_runtime_on_windows() {
        let found = find_webview2_dll();
        assert!(
            found.is_some(),
            "Expected Microsoft Edge WebView2 EmbeddedBrowserWebView.dll on Windows"
        );
    }

    #[test]
    #[ignore = "Launches live Win32 + Edge WebView2 modal window outside sandbox"]
    fn smoke_launches_webview2_modal_and_receives_post_cb() {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let html = r#"<!DOCTYPE html>
<html>
<body>
  <script>
    fetch("/__pn_cb", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ kind: "success", data: { ok: true } })
    });
  </script>
</body>
</html>"#
            .to_string();
        launch_checkout_modal_async("PingNative WV2 Smoke".into(), html, 420, 320, move |payload| {
            let _ = tx.send(payload);
        });
        let got = rx
            .recv_timeout(Duration::from_secs(12))
            .expect("Expected WebView2 modal callback within 12s");
        assert!(
            got.contains(r#""kind":"success""#),
            "Unexpected WebView2 modal callback payload: {got}"
        );
    }
}
