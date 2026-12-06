use std::fs;
use std::path::{Path, PathBuf};

use crate::config::AppConfig;

#[derive(Debug, Clone, Default)]
pub struct DiscoveredFonts {
    pub files: Vec<PathBuf>,
    pub regular: Option<PathBuf>,
    pub bold: Option<PathBuf>,
    pub family_name: Option<String>,
    pub regular_ps_name: Option<String>,
    pub bold_ps_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AndroidFontAssets {
    pub family: String,
    pub regular_asset: String,
    pub bold_asset: String,
}

#[derive(Debug, Clone, Default)]
pub struct IosFontAssets {
    pub files: Vec<String>,
    pub regular_name: String,
    pub bold_name: String,
}

#[derive(Debug, Clone, Default)]
struct SfntMeta {
    family: Option<String>,
    postscript: Option<String>,
}

fn is_font_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| {
                let lower = e.to_ascii_lowercase();
                lower == "ttf" || lower == "otf"
            })
            .unwrap_or(false)
}

fn resolve_font_path(app_dir: &Path, raw: &str, fonts_dir: &Path) -> PathBuf {
    let direct = app_dir.join(raw);
    if direct.is_file() {
        return direct;
    }
    let in_dir = fonts_dir.join(raw);
    if in_dir.is_file() {
        return in_dir;
    }
    direct
}

pub fn discover_app_fonts(app_dir: &Path, cfg: &AppConfig) -> DiscoveredFonts {
    let mut out = DiscoveredFonts::default();
    let configured_dir = app_dir.join(&cfg.fonts_dir);
    let scan_dir = if configured_dir.is_dir() {
        configured_dir
    } else if app_dir.join("fonts").is_dir() {
        app_dir.join("fonts")
    } else {
        configured_dir
    };

    if scan_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(&scan_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if is_font_file(&p) {
                    out.files.push(p);
                }
            }
        }
    }
    out.files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    if let Some(reg) = cfg.fonts_regular.as_deref() {
        let p = resolve_font_path(app_dir, reg, &scan_dir);
        if p.is_file() {
            if !out.files.contains(&p) {
                out.files.push(p.clone());
            }
            out.regular = Some(p);
        }
    }
    if let Some(bold) = cfg.fonts_bold.as_deref() {
        let p = resolve_font_path(app_dir, bold, &scan_dir);
        if p.is_file() {
            if !out.files.contains(&p) {
                out.files.push(p.clone());
            }
            out.bold = Some(p);
        }
    }

    if out.bold.is_none() {
        out.bold = out
            .files
            .iter()
            .find(|p| {
                let name = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                name.contains("bold")
                    || name.contains("heavy")
                    || name.contains("black")
                    || name.contains("semibold")
                    || name.contains("demibold")
                    || name.contains("700")
            })
            .cloned();
    }

    if out.regular.is_none() {
        out.regular = out
            .files
            .iter()
            .find(|p| {
                let name = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                name.contains("regular")
            })
            .cloned()
            .or_else(|| {
                out.files
                    .iter()
                    .find(|p| {
                        let name = p
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        !name.contains("bold")
                            && !name.contains("heavy")
                            && !name.contains("black")
                            && !name.contains("semibold")
                            && !name.contains("italic")
                            && !name.contains("oblique")
                            && !name.contains("light")
                            && !name.contains("thin")
                            && !name.contains("medium")
                    })
                    .cloned()
            })
            .or_else(|| {
                out.files
                    .iter()
                    .find(|p| out.bold.as_ref() != Some(*p))
                    .cloned()
            })
            .or_else(|| out.files.first().cloned());
    }

    if let Some(reg_path) = out.regular.as_deref() {
        let meta = parse_sfnt_file(reg_path);
        out.family_name = cfg.fonts_family.clone().or(meta.family).or_else(|| {
            reg_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        });
        out.regular_ps_name = meta.postscript.or_else(|| {
            reg_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        });
    } else if cfg.fonts_family.is_some() {
        out.family_name = cfg.fonts_family.clone();
    }

    if let Some(bold_path) = out.bold.as_deref() {
        let meta = parse_sfnt_file(bold_path);
        out.bold_ps_name = meta.postscript.or_else(|| {
            bold_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        });
    }

    out
}

fn clean_and_copy_fonts(files: &[PathBuf], dst_dir: &Path) -> Result<(), String> {
    if dst_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(dst_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if is_font_file(&p) {
                    let _ = fs::remove_file(&p);
                }
            }
        }
    }
    if files.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(dst_dir).map_err(|e| e.to_string())?;
    for src in files {
        if let Some(name) = src.file_name() {
            fs::copy(src, dst_dir.join(name)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn sync_android_fonts(
    app_dir: &Path,
    android_out: &Path,
    cfg: &AppConfig,
) -> Result<AndroidFontAssets, String> {
    let fonts = discover_app_fonts(app_dir, cfg);
    let _ = write_web_fonts_css(app_dir, &fonts, cfg);
    let assets_fonts = android_out
        .join("app")
        .join("src")
        .join("main")
        .join("assets")
        .join("fonts");
    clean_and_copy_fonts(&fonts.files, &assets_fonts)?;

    let regular_asset = fonts
        .regular
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|n| format!("fonts/{n}"))
        .unwrap_or_default();
    let bold_asset = fonts
        .bold
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|n| format!("fonts/{n}"))
        .unwrap_or_default();

    Ok(AndroidFontAssets {
        family: fonts.family_name.unwrap_or_default(),
        regular_asset,
        bold_asset,
    })
}

pub fn sync_ios_fonts(
    app_dir: &Path,
    ios_out: &Path,
    cfg: &AppConfig,
) -> Result<IosFontAssets, String> {
    let fonts = discover_app_fonts(app_dir, cfg);
    let _ = write_web_fonts_css(app_dir, &fonts, cfg);
    let res_root = ios_out.join("Resources").join("Fonts");
    let kit_res = ios_out
        .join("Sources")
        .join("PingNativeKit")
        .join("Resources")
        .join("Fonts");
    clean_and_copy_fonts(&fonts.files, &res_root)?;
    clean_and_copy_fonts(&fonts.files, &kit_res)?;

    let files = fonts
        .files
        .iter()
        .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_string))
        .collect();

    Ok(IosFontAssets {
        files,
        regular_name: fonts.regular_ps_name.unwrap_or_default(),
        bold_name: fonts.bold_ps_name.unwrap_or_default(),
    })
}

pub fn sync_desktop_fonts(app_dir: &Path, cfg: &AppConfig) -> DiscoveredFonts {
    let fonts = discover_app_fonts(app_dir, cfg);
    let _ = write_web_fonts_css(app_dir, &fonts, cfg);
    #[cfg(target_os = "windows")]
    {
        let refs: Vec<&Path> = fonts.files.iter().map(PathBuf::as_path).collect();
        pingnative_renderer::win32_font::register_custom_font_files(
            &refs,
            fonts.family_name.as_deref(),
        );
    }
    #[cfg(target_os = "macos")]
    {
        let refs: Vec<&Path> = fonts.files.iter().map(PathBuf::as_path).collect();
        pingnative_renderer::macos_font::register_custom_font_files(
            &refs,
            fonts.family_name.as_deref(),
        );
    }
    #[cfg(target_os = "linux")]
    {
        let refs: Vec<&Path> = fonts.files.iter().map(PathBuf::as_path).collect();
        pingnative_renderer::linux_font::register_custom_font_files(
            &refs,
            fonts.family_name.as_deref(),
        );
    }
    fonts
}

fn infer_web_weight_style(path: &Path, fonts: &DiscoveredFonts) -> (u16, &'static str) {
    if fonts.bold.as_deref() == Some(path) {
        return (700, "normal");
    }
    if fonts.regular.as_deref() == Some(path) {
        return (400, "normal");
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let style = if stem.contains("italic") || stem.contains("oblique") {
        "italic"
    } else {
        "normal"
    };
    let weight = if stem.contains("thin") {
        100
    } else if stem.contains("extralight") || stem.contains("ultralight") {
        200
    } else if stem.contains("light") {
        300
    } else if stem.contains("medium") {
        500
    } else if stem.contains("semibold") || stem.contains("demibold") {
        600
    } else if stem.contains("extrabold") || stem.contains("ultrabold") {
        800
    } else if stem.contains("black") || stem.contains("heavy") {
        900
    } else if stem.contains("bold") {
        700
    } else {
        400
    };
    (weight, style)
}

fn write_web_fonts_css(
    app_dir: &Path,
    fonts: &DiscoveredFonts,
    _cfg: &AppConfig,
) -> Result<PathBuf, String> {
    let out_dir = app_dir.join(".pingnative");
    let css_path = out_dir.join("web-fonts.css");
    let mut css = String::from(
        "/* Auto-generated by PingNative from pingnative.config.ts & public/fonts */\n",
    );

    if !fonts.files.is_empty() {
        let family = fonts.family_name.as_deref().unwrap_or("sans-serif");
        let public_dir = app_dir.join("public");
        for file in &fonts.files {
            let ext = file
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("otf")
                .to_ascii_lowercase();
            let format = match ext.as_str() {
                "ttf" => "truetype",
                "woff2" => "woff2",
                "woff" => "woff",
                _ => "opentype",
            };
            let url = if let Ok(rel) = file.strip_prefix(&public_dir) {
                format!("/{}", rel.to_string_lossy().replace('\\', "/"))
            } else {
                let dst_dir = public_dir.join(".pingnative-fonts");
                fs::create_dir_all(&dst_dir).map_err(|e| e.to_string())?;
                let file_name = file
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("font.otf");
                fs::copy(file, dst_dir.join(file_name)).map_err(|e| e.to_string())?;
                format!("/.pingnative-fonts/{file_name}")
            };
            let (weight, style) = infer_web_weight_style(file, fonts);
            css.push_str(&format!(
                "\n@font-face {{\n  font-family: {family:?};\n  src: url({url:?}) format({format:?});\n  font-weight: {weight};\n  font-style: {style};\n  font-display: swap;\n}}\n"
            ));
        }
        let slug: String = family
            .split(|c: char| !c.is_ascii_alphanumeric())
            .find(|s| !s.is_empty())
            .unwrap_or("custom")
            .to_ascii_lowercase();
        css.push_str(&format!(
            "\nbody,\n.font-display,\n.font-custom,\n.font-{slug} {{\n  font-family: {family:?}, system-ui, -apple-system, sans-serif;\n}}\n"
        ));
    }

    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let prev = fs::read_to_string(&css_path).ok();
    if prev.as_deref() != Some(css.as_str()) {
        fs::write(&css_path, css).map_err(|e| e.to_string())?;
    }
    ensure_globals_css_font_import(app_dir);
    Ok(css_path)
}

fn ensure_globals_css_font_import(app_dir: &Path) {
    let candidates = [
        ("styles/globals.css", "../.pingnative/web-fonts.css"),
        ("app/globals.css", "../.pingnative/web-fonts.css"),
        ("src/styles/globals.css", "../../.pingnative/web-fonts.css"),
        ("src/app/globals.css", "../../.pingnative/web-fonts.css"),
    ];
    for (rel_path, import_target) in candidates {
        let globals_path = app_dir.join(rel_path);
        let Ok(content) = fs::read_to_string(&globals_path) else {
            continue;
        };
        if content.contains("web-fonts.css") {
            return;
        }
        let import_line = format!("@import \"{import_target}\";");
        let eol = if content.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut lines: Vec<String> = content.lines().map(str::to_string).collect();
        let insert_at = lines
            .iter()
            .position(|l| {
                let t = l.trim();
                t == "@import \"tailwindcss\";" || t == "@import 'tailwindcss';"
            })
            .map(|idx| idx + 1)
            .unwrap_or(0);
        lines.insert(insert_at, import_line);
        let mut updated = lines.join(eol);
        if content.ends_with('\n') || !updated.is_empty() {
            updated.push_str(eol);
        }
        let _ = fs::write(&globals_path, updated);
        return;
    }
}

fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    let bytes = data.get(off..off + 2)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    let bytes = data.get(off..off + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn decode_name_string(raw: &[u8], platform_id: u16) -> Option<String> {
    if platform_id == 0 || platform_id == 3 {
        if !raw.len().is_multiple_of(2) {
            return None;
        }
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        let s = String::from_utf16(&units).ok()?;
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    } else {
        let s = String::from_utf8_lossy(raw).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

fn parse_sfnt_file(path: &Path) -> SfntMeta {
    let Ok(data) = fs::read(path) else {
        return SfntMeta::default();
    };
    parse_sfnt_bytes(&data)
}

fn parse_sfnt_bytes(data: &[u8]) -> SfntMeta {
    let mut meta = SfntMeta::default();
    let Some(num_tables) = read_u16_be(data, 4) else {
        return meta;
    };

    let mut name_table_off = None;
    let mut name_table_len = None;
    for i in 0..usize::from(num_tables) {
        let rec = 12 + i * 16;
        let Some(tag) = data.get(rec..rec + 4) else {
            break;
        };
        if tag == b"name" {
            name_table_off = read_u32_be(data, rec + 8).map(|v| v as usize);
            name_table_len = read_u32_be(data, rec + 12).map(|v| v as usize);
            break;
        }
    }

    let (Some(table_off), Some(table_len)) = (name_table_off, name_table_len) else {
        return meta;
    };
    let Some(table) = data.get(table_off..table_off.saturating_add(table_len)) else {
        return meta;
    };

    let Some(count) = read_u16_be(table, 2) else {
        return meta;
    };
    let Some(str_storage_off) = read_u16_be(table, 4).map(usize::from) else {
        return meta;
    };

    let mut family_id1: Option<(u16, String)> = None;
    let mut family_id16: Option<(u16, String)> = None;
    let mut postscript_id6: Option<(u16, String)> = None;

    for i in 0..usize::from(count) {
        let rec = 6 + i * 12;
        let Some(platform_id) = read_u16_be(table, rec) else {
            break;
        };
        let Some(name_id) = read_u16_be(table, rec + 6) else {
            break;
        };
        let Some(length) = read_u16_be(table, rec + 8).map(usize::from) else {
            break;
        };
        let Some(offset) = read_u16_be(table, rec + 10).map(usize::from) else {
            break;
        };
        let start = str_storage_off + offset;
        let Some(raw) = table.get(start..start.saturating_add(length)) else {
            continue;
        };
        let Some(decoded) = decode_name_string(raw, platform_id) else {
            continue;
        };
        let prio = match platform_id {
            3 => 2,
            0 => 1,
            _ => 0,
        };
        match name_id {
            1 => {
                if family_id1.as_ref().is_none_or(|(p, _)| prio > *p) {
                    family_id1 = Some((prio, decoded));
                }
            }
            16 => {
                if family_id16.as_ref().is_none_or(|(p, _)| prio > *p) {
                    family_id16 = Some((prio, decoded));
                }
            }
            6 if postscript_id6.as_ref().is_none_or(|(p, _)| prio > *p) => {
                postscript_id6 = Some((prio, decoded));
            }
            _ => {}
        }
    }

    meta.family = family_id16.or(family_id1).map(|(_, s)| s);
    meta.postscript = postscript_id6.map(|(_, s)| s);
    meta
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_magettas_fonts_in_example_public_dir() {
        let app_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let cfg = AppConfig::default();
        let fonts = discover_app_fonts(&app_dir, &cfg);
        assert!(
            fonts.regular.is_some(),
            "expected MagettasDEMO.otf regular font in public/fonts"
        );
        assert!(
            fonts.bold.is_some(),
            "expected MagettasDEMO-Bold.otf bold font in public/fonts"
        );
        assert!(
            fonts
                .family_name
                .as_deref()
                .map(|s| !s.is_empty())
                .unwrap_or(false),
            "expected non-empty SFNT family name, got {:?}",
            fonts.family_name
        );
    }
}
