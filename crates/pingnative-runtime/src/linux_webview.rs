//! Native Linux WebKitGTK modal host (`dlopen` `libwebkit2gtk` + `libgtk-3` in `linux_services.c`)
//! with shared `checkout_server` loopback bridge and `xdg-open` fallback.

use std::ffi::CString;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

extern "C" {
    fn pn_linux_run_webview_modal(
        title_c: *const std::os::raw::c_char,
        url_c: *const std::os::raw::c_char,
        width: i32,
        height: i32,
        handle_slot: *const AtomicUsize,
    ) -> i32;
    fn pn_linux_close_webview_modal(modal_handle: usize);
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
        let modal_handle = Arc::new(AtomicUsize::new(0));
        let modal_for_post = Arc::clone(&modal_handle);

        let Ok(server) = crate::checkout_server::spawn_loopback_checkout_server(html_body, move || {
            let h = modal_for_post.load(Ordering::SeqCst);
            if h != 0 {
                unsafe { pn_linux_close_webview_modal(h) };
            }
        }) else {
            on_done(
                r#"{"kind":"failed","data":{"error":{"description":"Could not start local checkout bridge"}}}"#
                    .to_string(),
            );
            return;
        };

        let title_c = CString::new(title).unwrap_or_else(|_| CString::new("Checkout").unwrap());
        let url_c = CString::new(server.target_url.clone()).unwrap_or_default();

        let rc = unsafe {
            pn_linux_run_webview_modal(
                title_c.as_ptr(),
                url_c.as_ptr(),
                width,
                height,
                Arc::as_ptr(&modal_handle),
            )
        };
        modal_handle.store(0, Ordering::SeqCst);

        if rc < 0 {
            let _ = std::process::Command::new("xdg-open")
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
