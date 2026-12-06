use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub app_name: String,
    pub package_name: String,
    pub bundle_id: String,
    pub version: String,
    pub version_code: u32,
    pub safe_area_top: bool,
    pub safe_area_bottom: bool,
    pub safe_area_bg_color: String,
    pub safe_area_bottom_bg_color: String,
    pub safe_area_icon_style: String,
    pub android_min_sdk: u32,
    pub android_target_sdk: u32,
    pub android_compile_sdk: u32,
    pub android_abis: Vec<String>,
    pub android_abis_configured: bool,
    pub firebase_enabled: bool,
    pub google_services_json: String,
    pub google_service_info_plist: String,
    pub icon_src: Option<String>,
    pub icon_bg_color: String,
    pub icon_fg_color: String,
    pub icon_text: Option<String>,
    pub icon_adaptive: bool,
    pub fonts_dir: String,
    pub fonts_family: Option<String>,
    pub fonts_regular: Option<String>,
    pub fonts_bold: Option<String>,
    pub native_permissions: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            app_name: "PingNative".into(),
            package_name: "dev.pingnative.myapp".into(),
            bundle_id: "dev.pingnative.myapp".into(),
            version: "0.1.0".into(),
            version_code: 1,
            safe_area_top: true,
            safe_area_bottom: true,
            safe_area_bg_color: "#FFFFFF".into(),
            safe_area_bottom_bg_color: "#FFFFFF".into(),
            safe_area_icon_style: "dark".into(),
            android_min_sdk: 24,
            android_target_sdk: 35,
            android_compile_sdk: 35,
            android_abis: vec!["arm64-v8a".into(), "x86_64".into(), "armeabi-v7a".into()],
            android_abis_configured: false,
            firebase_enabled: false,
            google_services_json: "./google-services.json".into(),
            google_service_info_plist: "./GoogleService-Info.plist".into(),
            icon_src: None,
            icon_bg_color: "#2563EB".into(),
            icon_fg_color: "#FFFFFF".into(),
            icon_text: None,
            icon_adaptive: true,
            fonts_dir: "./public/fonts".into(),
            fonts_family: None,
            fonts_regular: None,
            fonts_bold: None,
            native_permissions: Vec::new(),
        }
    }
}

pub fn load_app_config(app_dir: &Path) -> AppConfig {
    let mut cfg = AppConfig::default();
    let path = app_dir.join("pingnative.config.ts");
    let Ok(raw_src) = fs::read_to_string(path) else {
        return cfg;
    };
    let src = strip_ts_comments(&raw_src);

    if let Some(v) = extract_string_prop(&src, "appName") {
        cfg.app_name = v;
    }
    let pkg = extract_string_prop(&src, "packageName");
    let bdl = extract_string_prop(&src, "bundleId");
    if let Some(p) = pkg.as_ref().or(bdl.as_ref()) {
        cfg.package_name = p.clone();
    }
    if let Some(b) = bdl.as_ref().or(pkg.as_ref()) {
        cfg.bundle_id = b.clone();
    }
    if let Some(v) = extract_string_prop(&src, "version") {
        cfg.version = v;
    }
    if let Some(v) = extract_int_prop(&src, "versionCode") {
        cfg.version_code = v;
    }

    if let Some(block) = extract_object_block(&src, "safeArea") {
        let enabled = extract_bool_prop(&block, "enabled").unwrap_or(true);
        cfg.safe_area_top = enabled && extract_bool_prop(&block, "top").unwrap_or(true);
        cfg.safe_area_bottom = enabled && extract_bool_prop(&block, "bottom").unwrap_or(true);
        if let Some(bg) = extract_string_prop(&block, "backgroundColor") {
            cfg.safe_area_bg_color = bg.clone();
            cfg.safe_area_bottom_bg_color = bg;
        }
        if let Some(bbg) = extract_string_prop(&block, "bottomBackgroundColor") {
            cfg.safe_area_bottom_bg_color = bbg;
        }
        if let Some(style) = extract_string_prop(&block, "iconStyle") {
            cfg.safe_area_icon_style = style;
        }
    } else if let Some(b) = extract_bool_prop(&src, "safeArea") {
        cfg.safe_area_top = b;
        cfg.safe_area_bottom = b;
    }

    if let Some(native_obj) = extract_object_block(&src, "native") {
        if let Some(perms) = extract_string_array(&native_obj, "permissions") {
            cfg.native_permissions = perms;
        }
    }

    if let Some(android) = extract_object_block(&src, "android") {
        if let Some(v) = extract_int_prop(&android, "minSdk") {
            cfg.android_min_sdk = v;
        }
        if let Some(v) = extract_int_prop(&android, "targetSdk") {
            cfg.android_target_sdk = v;
        }
        if let Some(v) = extract_int_prop(&android, "compileSdk") {
            cfg.android_compile_sdk = v;
        }
        if let Some(abis) = extract_string_array(&android, "abis") {
            if !abis.is_empty() {
                cfg.android_abis = abis;
                cfg.android_abis_configured = true;
            }
        }
    }

    if let Some(fb) = extract_object_block(&src, "firebase") {
        if let Some(v) = extract_bool_prop(&fb, "enabled") {
            cfg.firebase_enabled = v;
        }
        if let Some(v) = extract_string_prop(&fb, "googleServicesJson") {
            cfg.google_services_json = v;
        }
        if let Some(v) = extract_string_prop(&fb, "googleServiceInfoPlist") {
            cfg.google_service_info_plist = v;
        }
    }

    if let Some(icon_obj) = extract_object_block(&src, "icon") {
        if let Some(v) = extract_string_prop(&icon_obj, "src") {
            cfg.icon_src = Some(v);
        }
        if let Some(v) = extract_string_prop(&icon_obj, "backgroundColor") {
            cfg.icon_bg_color = v;
        }
        if let Some(v) = extract_string_prop(&icon_obj, "foregroundColor") {
            cfg.icon_fg_color = v;
        }
        if let Some(v) = extract_string_prop(&icon_obj, "text") {
            cfg.icon_text = Some(v);
        }
        if let Some(v) = extract_bool_prop(&icon_obj, "adaptive") {
            cfg.icon_adaptive = v;
        }
    } else if let Some(icon_path) = extract_string_prop(&src, "icon") {
        cfg.icon_src = Some(icon_path);
    }

    if let Some(fonts_obj) = extract_object_block(&src, "fonts") {
        if let Some(v) = extract_string_prop(&fonts_obj, "dir") {
            cfg.fonts_dir = v;
        }
        if let Some(v) = extract_string_prop(&fonts_obj, "family") {
            cfg.fonts_family = Some(v);
        }
        if let Some(v) = extract_string_prop(&fonts_obj, "regular") {
            cfg.fonts_regular = Some(v);
        }
        if let Some(v) = extract_string_prop(&fonts_obj, "bold") {
            cfg.fonts_bold = Some(v);
        }
    }

    cfg
}

fn strip_ts_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut in_quote: Option<u8> = None;
    while i < bytes.len() {
        if let Some(q) = in_quote {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i] as char);
                out.push(bytes[i + 1] as char);
                i += 2;
                continue;
            }
            if bytes[i] == q {
                in_quote = None;
            }
            let ch = src[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if src[i..].starts_with("//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if src[i..].starts_with("/*") {
            i += 2;
            while i < bytes.len() && !src[i..].starts_with("*/") {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        let b = bytes[i];
        if b == b'"' || b == b'\'' || b == b'`' {
            in_quote = Some(b);
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn find_prop_value<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    let mut search_from = 0;
    while let Some(idx) = src[search_from..].find(key) {
        let abs = search_from + idx;
        let before_ok = abs == 0
            || !src.as_bytes()[abs - 1].is_ascii_alphanumeric() && src.as_bytes()[abs - 1] != b'_';
        let after_idx = abs + key.len();
        let rest = src[after_idx..].trim_start();
        if before_ok && rest.starts_with(':') {
            return Some(rest[1..].trim_start());
        }
        search_from = after_idx;
    }
    None
}

fn extract_string_prop(src: &str, key: &str) -> Option<String> {
    let rest = find_prop_value(src, key)?;
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let after = &rest[1..];
    let end = after.find(quote)?;
    Some(after[..end].to_string())
}

fn extract_bool_prop(src: &str, key: &str) -> Option<bool> {
    let rest = find_prop_value(src, key)?;
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn extract_int_prop(src: &str, key: &str) -> Option<u32> {
    let rest = find_prop_value(src, key)?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().ok()
}

fn extract_object_block(src: &str, key: &str) -> Option<String> {
    let rest = find_prop_value(src, key)?;
    if !rest.starts_with('{') {
        return None;
    }
    let mut depth = 0usize;
    for (idx, ch) in rest.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(rest[..=idx].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_string_array(src: &str, key: &str) -> Option<Vec<String>> {
    let rest = find_prop_value(src, key)?;
    if !rest.starts_with('[') {
        return None;
    }
    let end = rest.find(']')?;
    let inside = &rest[1..end];
    let mut out = Vec::new();
    let mut chars = inside.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' || c == '\'' {
            let quote = c;
            let mut item = String::new();
            for nc in chars.by_ref() {
                if nc == quote {
                    break;
                }
                item.push(nc);
            }
            if !item.is_empty() {
                out.push(item);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn parses_example_pingnative_config() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let cfg = load_app_config(&dir);
        assert_eq!(cfg.app_name, "PingNative");
        assert_eq!(cfg.package_name, "dev.pingnative.myapp");
        assert!(cfg.safe_area_top);
        assert!(cfg.safe_area_bottom);
        assert_eq!(cfg.safe_area_bg_color, "#FFFFFF");
        assert_eq!(cfg.safe_area_icon_style, "dark");
        assert!(!cfg.firebase_enabled);
        assert!(cfg.icon_src.is_none());
        assert_eq!(cfg.icon_bg_color, "#2563EB");
        assert_eq!(cfg.icon_fg_color, "#FFFFFF");
        assert!(cfg.icon_adaptive);
    }

    #[test]
    fn parses_custom_icon_string_and_ignores_comments() {
        let tmp =
            std::env::temp_dir().join(format!("pingnative_cfg_icon_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(
            tmp.join("pingnative.config.ts"),
            r#"
export default defineConfig({
  appName: "CustomApp",
  // icon: "./ignored/commented.png",
  icon: "./assets/custom-icon.png",
  targets: ["android", "ios"],
});
"#,
        )
        .unwrap();
        let cfg = load_app_config(&tmp);
        assert_eq!(cfg.app_name, "CustomApp");
        assert_eq!(cfg.icon_src.as_deref(), Some("./assets/custom-icon.png"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_native_permissions_array() {
        let tmp =
            std::env::temp_dir().join(format!("pingnative_cfg_perms_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(
            tmp.join("pingnative.config.ts"),
            r#"
export default defineConfig({
  appName: "PermApp",
  targets: ["android", "ios"],
  native: {
    permissions: ["camera", "bluetooth", "location", "biometrics"],
  },
});
"#,
        )
        .unwrap();
        let cfg = load_app_config(&tmp);
        assert_eq!(
            cfg.native_permissions,
            vec!["camera", "bluetooth", "location", "biometrics"]
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_android_abis_array() {
        let tmp =
            std::env::temp_dir().join(format!("pingnative_cfg_abis_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(
            tmp.join("pingnative.config.ts"),
            r#"
export default defineConfig({
  appName: "AbiApp",
  targets: ["android"],
  android: {
    abis: ["arm64-v8a", "x86_64"],
  },
});
"#,
        )
        .unwrap();
        let cfg = load_app_config(&tmp);
        assert!(cfg.android_abis_configured);
        assert_eq!(cfg.android_abis, vec!["arm64-v8a", "x86_64"]);
        let _ = fs::remove_dir_all(&tmp);
    }
}
