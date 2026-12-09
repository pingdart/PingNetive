//! Native macOS WKWebView modal host backed by `WebKit.framework` in `macos_services.m`
//! with shared `checkout_server` loopback bridge and `open` system-browser fallback.

use std::ffi::{c_void, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

extern "C" {
    fn pn_macos_open_webview_modal(
        title_c: *const std::os::raw::c_char,
        url_c: *const std::os::raw::c_char,
        width: i32,
        height: i32,
        on_close_cb: extern "C" fn(*mut c_void),
        ctx: *mut c_void,
    ) -> *mut c_void;
    fn pn_macos_close_webview_modal(modal_ptr: *mut c_void);
    fn pn_macos_free_webview_modal(modal_ptr: *mut c_void);
}

extern "C" fn on_macos_modal_closed(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let closed_flag = unsafe { &*(ctx as *const AtomicBool) };
    closed_flag.store(true, Ordering::SeqCst);
}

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
        let modal_holder: Arc<std::sync::Mutex<Option<usize>>> =
            Arc::new(std::sync::Mutex::new(None));
        let modal_for_post = Arc::clone(&modal_holder);

        let Ok(server) = crate::checkout_server::spawn_loopback_checkout_server(html_body, move || {
            if let Ok(guard) = modal_for_post.lock() {
                if let Some(raw) = *guard {
                    if raw != 0 {
                        unsafe { pn_macos_close_webview_modal(raw as *mut c_void) };
                    }
                }
            }
        }) else {
            on_done(
                r#"{"kind":"failed","data":{"error":{"description":"Could not start local checkout bridge"}}}"#
                    .to_string(),
            );
            return;
        };

        let closed_flag = Arc::new(AtomicBool::new(false));
        let title_c = CString::new(title).unwrap_or_else(|_| CString::new("Checkout").unwrap());
        let url_c = CString::new(server.target_url.clone()).unwrap_or_default();

        let modal_ptr = unsafe {
            pn_macos_open_webview_modal(
                title_c.as_ptr(),
                url_c.as_ptr(),
                width,
                height,
                on_macos_modal_closed,
                Arc::as_ptr(&closed_flag) as *mut c_void,
            )
        };

        if modal_ptr.is_null() {
            let _ = std::process::Command::new("open")
                .arg(&server.target_url)
                .spawn();
            let deadline = std::time::Instant::now() + Duration::from_secs(600);
            while std::time::Instant::now() < deadline {
                if server
                    .result_slot
                    .lock()
                    .ok()
                    .is_some_and(|g| g.is_some())
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        } else {
            if let Ok(mut guard) = modal_holder.lock() {
                *guard = Some(modal_ptr as usize);
            }
            if server
                .result_slot
                .lock()
                .ok()
                .is_some_and(|g| g.is_some())
            {
                unsafe { pn_macos_close_webview_modal(modal_ptr) };
            }
            let deadline = std::time::Instant::now() + Duration::from_secs(600);
            while std::time::Instant::now() < deadline {
                if closed_flag.load(Ordering::SeqCst)
                    || server
                        .result_slot
                        .lock()
                        .ok()
                        .is_some_and(|g| g.is_some())
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            // Brief grace wait so an in-flight POST /__pn_cb completes before reading result_slot.
            std::thread::sleep(Duration::from_millis(60));
            if let Ok(mut guard) = modal_holder.lock() {
                *guard = None;
            }
            unsafe {
                pn_macos_close_webview_modal(modal_ptr);
                pn_macos_free_webview_modal(modal_ptr);
            }
        }

        server.stop_flag.store(true, Ordering::Relaxed);
        let payload = server
            .result_slot
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| r#"{"kind":"dismiss"}"#.to_string());
        on_done(payload);
    });
}
