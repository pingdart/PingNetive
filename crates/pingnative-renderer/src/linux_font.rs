//! Linux Fontconfig & Pango custom font registration + pixel text measurement.

use std::path::Path;

#[cfg(target_os = "linux")]
use std::ffi::CString;
#[cfg(target_os = "linux")]
use std::os::raw::c_char;

#[cfg(target_os = "linux")]
extern "C" {
    fn pn_linux_register_font_file(path: *const c_char) -> i32;
    fn pn_linux_set_custom_font_family(family: *const c_char);
    fn pn_linux_measure_text(
        text: *const c_char,
        font_size: f32,
        bold: u8,
        font_family: *const c_char,
        out_w: *mut f32,
        out_h: *mut f32,
    ) -> i32;
}

pub fn register_custom_font_files(paths: &[&Path], family_name: Option<&str>) {
    #[cfg(target_os = "linux")]
    {
        if let Some(fam) = family_name.map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(c) = CString::new(fam) {
                unsafe { pn_linux_set_custom_font_family(c.as_ptr()) };
            }
        }
        for path in paths {
            if !path.is_file() {
                continue;
            }
            if let Ok(c) = CString::new(path.to_string_lossy().as_ref()) {
                unsafe {
                    let _ = pn_linux_register_font_file(c.as_ptr());
                }
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (paths, family_name);
    }
    crate::layout::clear_layout_caches();
}

pub fn measure_text_pango_with_font(
    text: &str,
    font_size: f32,
    bold: bool,
    font_family: Option<&str>,
) -> Option<(f32, f32)> {
    #[cfg(target_os = "linux")]
    {
        let text_c = CString::new(text.replace('\0', "")).ok()?;
        let fam_c = font_family.and_then(|f| CString::new(f.replace('\0', "")).ok());
        let fam_ptr = fam_c
            .as_ref()
            .map(|c| c.as_ptr())
            .unwrap_or(std::ptr::null());
        let mut w = 0.0f32;
        let mut h = 0.0f32;
        let ok = unsafe {
            pn_linux_measure_text(
                text_c.as_ptr(),
                font_size,
                u8::from(bold),
                fam_ptr,
                &mut w,
                &mut h,
            )
        };
        if ok != 0 {
            Some((w, h))
        } else {
            None
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (text, font_size, bold, font_family);
        None
    }
}
