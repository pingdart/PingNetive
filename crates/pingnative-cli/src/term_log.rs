use std::env;
use std::io::{self, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
}

#[cfg(target_os = "windows")]
pub fn init_console_colors() {
    const STD_OUTPUT_HANDLE: u32 = 0xFFFF_FFF5;
    const STD_ERROR_HANDLE: u32 = 0xFFFF_FFF4;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> isize;
        fn GetConsoleMode(h_console_handle: isize, lp_mode: *mut u32) -> i32;
        fn SetConsoleMode(h_console_handle: isize, dw_mode: u32) -> i32;
    }

    unsafe {
        for handle_id in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let h = GetStdHandle(handle_id);
            if h != 0 && h != -1 {
                let mut mode: u32 = 0;
                if GetConsoleMode(h, &mut mode) != 0 {
                    let _ = SetConsoleMode(h, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
                }
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn init_console_colors() {}

pub fn set_terminal_title(title: &str) {
    let clean: String = title.chars().filter(|c| !c.is_control()).collect();
    if clean.is_empty() {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        extern "system" {
            fn SetConsoleTitleW(lp_console_title: *const u16) -> i32;
        }
        let wide: Vec<u16> = clean.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = SetConsoleTitleW(wide.as_ptr());
        }
    }
    print!("\x1b]0;{clean}\x07\x1b]2;{clean}\x07");
    let _ = io::stdout().flush();
}

pub fn colors_enabled() -> bool {
    env::var_os("NO_COLOR").is_none()
}

pub fn error_text(msg: &str) -> String {
    if colors_enabled() {
        format!("\x1b[1;31m{msg}\x1b[0m")
    } else {
        msg.to_string()
    }
}

pub fn warn_text(msg: &str) -> String {
    if colors_enabled() {
        format!("\x1b[33m{msg}\x1b[0m")
    } else {
        msg.to_string()
    }
}

pub fn info_text(msg: &str) -> String {
    if colors_enabled() {
        format!("\x1b[36m{msg}\x1b[0m")
    } else {
        msg.to_string()
    }
}

pub fn success_text(msg: &str) -> String {
    if colors_enabled() {
        format!("\x1b[32m{msg}\x1b[0m")
    } else {
        msg.to_string()
    }
}

pub fn debug_text(msg: &str) -> String {
    if colors_enabled() {
        format!("\x1b[90m{msg}\x1b[0m")
    } else {
        msg.to_string()
    }
}

pub fn log_error(msg: &str) {
    eprintln!("{}", error_text(msg));
}

pub fn log_warn(msg: &str) {
    eprintln!("{}", warn_text(msg));
}

pub fn log_success(msg: &str) {
    println!("{}", success_text(msg));
}

pub fn classify_logcat_level(line: &str) -> LogLevel {
    if line.contains(" E/")
        || line.contains(" F/")
        || line.starts_with("E/")
        || line.starts_with("F/")
        || line.contains("FATAL EXCEPTION")
        || line.contains("AndroidRuntime")
        || line.contains("panicked at")
    {
        return LogLevel::Error;
    }
    if line.contains(" W/") || line.starts_with("W/") || line.contains("System.err") {
        return LogLevel::Warn;
    }
    if line.contains(" I/") || line.starts_with("I/") {
        return LogLevel::Info;
    }
    LogLevel::Debug
}

pub fn format_logcat_line(line: &str) -> String {
    match classify_logcat_level(line) {
        LogLevel::Error => error_text(line),
        LogLevel::Warn => warn_text(line),
        LogLevel::Info => info_text(line),
        LogLevel::Debug => debug_text(line),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_logcat_severities_accurately() {
        assert_eq!(
            classify_logcat_level("12-05 21:33:52.878 E/PingNative(32716): crash"),
            LogLevel::Error
        );
        assert_eq!(
            classify_logcat_level("12-05 21:33:52.878 F/libc(32716): Fatal signal 11"),
            LogLevel::Error
        );
        assert_eq!(
            classify_logcat_level("12-05 21:33:52.878 W/PingNative(32716): low memory"),
            LogLevel::Warn
        );
        assert_eq!(
            classify_logcat_level("12-05 21:33:53.558 I/PingNative(32716): nativeCreate"),
            LogLevel::Info
        );
        assert_eq!(
            classify_logcat_level("12-05 21:33:52.878 D/PingNative(32716): onDraw frame"),
            LogLevel::Debug
        );
    }
}
