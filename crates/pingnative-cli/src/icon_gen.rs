use std::fs;
use std::path::{Path, PathBuf};

use crate::config::AppConfig;

pub fn parse_hex_rgba(hex: &str, fallback: [u8; 4]) -> [u8; 4] {
    let h = hex.trim().trim_start_matches('#');
    match h.len() {
        6 => {
            let r = u8::from_str_radix(&h[0..2], 16);
            let g = u8::from_str_radix(&h[2..4], 16);
            let b = u8::from_str_radix(&h[4..6], 16);
            if let (Ok(r), Ok(g), Ok(b)) = (r, g, b) {
                [r, g, b, 255]
            } else {
                fallback
            }
        }
        8 => {
            let r = u8::from_str_radix(&h[0..2], 16);
            let g = u8::from_str_radix(&h[2..4], 16);
            let b = u8::from_str_radix(&h[4..6], 16);
            let a = u8::from_str_radix(&h[6..8], 16);
            if let (Ok(r), Ok(g), Ok(b), Ok(a)) = (r, g, b, a) {
                [r, g, b, a]
            } else {
                fallback
            }
        }
        _ => fallback,
    }
}

fn default_monogram(cfg: &AppConfig) -> String {
    if let Some(custom) = &cfg.icon_text {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return trimmed.chars().take(2).collect::<String>().to_uppercase();
        }
    }
    if cfg.app_name.eq_ignore_ascii_case("PingNative") {
        return "PN".to_string();
    }
    let words: Vec<&str> = cfg.app_name.split_whitespace().collect();
    if words.len() >= 2 {
        let a = words[0].chars().next().unwrap_or('P');
        let b = words[1].chars().next().unwrap_or('N');
        return format!("{a}{b}").to_uppercase();
    }
    cfg.app_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase()
        .chars()
        .chain(std::iter::repeat(' '))
        .take(2)
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn sync_android_icons(
    app_dir: &Path,
    android_out: &Path,
    cfg: &AppConfig,
) -> Result<(), String> {
    let res_dir = android_out.join("app").join("src").join("main").join("res");
    let bg_hex = normalize_hex_rgb(&cfg.icon_bg_color, "#2563EB");

    let values_dir = res_dir.join("values");
    fs::create_dir_all(&values_dir).map_err(|e| e.to_string())?;
    let colors_xml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<resources>
    <color name="ic_launcher_background">{bg_hex}</color>
</resources>
"#
    );
    fs::write(values_dir.join("ic_launcher_colors.xml"), colors_xml).map_err(|e| e.to_string())?;

    let anydpi_dir = res_dir.join("mipmap-anydpi-v26");
    if cfg.icon_adaptive {
        fs::create_dir_all(&anydpi_dir).map_err(|e| e.to_string())?;
    } else if anydpi_dir.is_dir() {
        let _ = fs::remove_dir_all(&anydpi_dir);
    }

    if let Some(src_rel) = cfg.icon_src.as_deref() {
        let src_path = app_dir.join(src_rel);
        if !src_path.is_file() {
            return Err(format!(
                "`icon` in pingnative.config.ts points to `{}`, which was not found",
                src_path.display()
            ));
        }
        let ext = src_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_else(|| "png".to_string());
        if !matches!(ext.as_str(), "png" | "webp" | "jpg" | "jpeg" | "xml") {
            return Err(format!(
                "Unsupported Android icon extension `.{ext}` for `{}` (use .png, .webp, .jpg, or .xml)",
                src_path.display()
            ));
        }
        clear_android_mipmap_icons(&res_dir);

        let xxx_dir = res_dir.join("mipmap-xxxhdpi");
        fs::create_dir_all(&xxx_dir).map_err(|e| e.to_string())?;
        fs::copy(&src_path, xxx_dir.join(format!("ic_launcher.{ext}")))
            .map_err(|e| e.to_string())?;
        fs::copy(&src_path, xxx_dir.join(format!("ic_launcher_round.{ext}")))
            .map_err(|e| e.to_string())?;
        fs::copy(
            &src_path,
            xxx_dir.join(format!("ic_launcher_foreground.{ext}")),
        )
        .map_err(|e| e.to_string())?;

        if cfg.icon_adaptive {
            let adaptive_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@color/ic_launcher_background" />
    <foreground>
        <inset
            android:drawable="@mipmap/ic_launcher_foreground"
            android:inset="16%" />
    </foreground>
</adaptive-icon>
"#;
            fs::write(anydpi_dir.join("ic_launcher.xml"), adaptive_xml)
                .map_err(|e| e.to_string())?;
            fs::write(anydpi_dir.join("ic_launcher_round.xml"), adaptive_xml)
                .map_err(|e| e.to_string())?;
        }
        println!("Applied custom Android icon <- {}", src_path.display());
        return Ok(());
    }

    // Default generated PingNative launcher icons across all Android densities + adaptive v26.
    clear_android_mipmap_icons(&res_dir);
    let label = default_monogram(cfg);
    let bg = parse_hex_rgba(&cfg.icon_bg_color, [0x25, 0x63, 0xEB, 0xFF]);
    let fg = parse_hex_rgba(&cfg.icon_fg_color, [0xFF, 0xFF, 0xFF, 0xFF]);

    let densities = [
        ("mipmap-mdpi", 48u32, 108u32),
        ("mipmap-hdpi", 72, 162),
        ("mipmap-xhdpi", 96, 216),
        ("mipmap-xxhdpi", 144, 324),
        ("mipmap-xxxhdpi", 192, 432),
    ];
    for (folder, legacy_px, fg_px) in densities {
        let dir = res_dir.join(folder);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

        let legacy_rgba = render_pingnative_icon(legacy_px, bg, fg, &label, IconShape::Squircle);
        let legacy_png = encode_png_rgba(legacy_px, legacy_px, &legacy_rgba);
        fs::write(dir.join("ic_launcher.png"), legacy_png).map_err(|e| e.to_string())?;

        let round_rgba = render_pingnative_icon(legacy_px, bg, fg, &label, IconShape::Circle);
        let round_png = encode_png_rgba(legacy_px, legacy_px, &round_rgba);
        fs::write(dir.join("ic_launcher_round.png"), round_png).map_err(|e| e.to_string())?;

        if cfg.icon_adaptive {
            let fg_rgba = render_pingnative_icon(fg_px, bg, fg, &label, IconShape::ForegroundOnly);
            let fg_png = encode_png_rgba(fg_px, fg_px, &fg_rgba);
            fs::write(dir.join("ic_launcher_foreground.png"), fg_png).map_err(|e| e.to_string())?;
        }
    }

    if cfg.icon_adaptive {
        let adaptive_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@color/ic_launcher_background" />
    <foreground android:drawable="@mipmap/ic_launcher_foreground" />
</adaptive-icon>
"#;
        fs::write(anydpi_dir.join("ic_launcher.xml"), adaptive_xml).map_err(|e| e.to_string())?;
        fs::write(anydpi_dir.join("ic_launcher_round.xml"), adaptive_xml)
            .map_err(|e| e.to_string())?;
    }

    Ok(())
}

pub fn sync_ios_icons(app_dir: &Path, ios_out: &Path, cfg: &AppConfig) -> Result<(), String> {
    let iconset_dir = ios_out.join("Assets.xcassets").join("AppIcon.appiconset");
    fs::create_dir_all(&iconset_dir).map_err(|e| e.to_string())?;

    let target_png = iconset_dir.join("AppIcon-1024.png");
    if let Some(src_rel) = cfg.icon_src.as_deref() {
        let src_path = app_dir.join(src_rel);
        if !src_path.is_file() {
            return Err(format!(
                "`icon` in pingnative.config.ts points to `{}`, which was not found",
                src_path.display()
            ));
        }
        fs::copy(&src_path, &target_png).map_err(|e| e.to_string())?;
    } else {
        let label = default_monogram(cfg);
        let bg = parse_hex_rgba(&cfg.icon_bg_color, [0x25, 0x63, 0xEB, 0xFF]);
        let fg = parse_hex_rgba(&cfg.icon_fg_color, [0xFF, 0xFF, 0xFF, 0xFF]);
        let rgba = render_pingnative_icon(1024, bg, fg, &label, IconShape::Square);
        let png = encode_png_rgba(1024, 1024, &rgba);
        fs::write(&target_png, png).map_err(|e| e.to_string())?;
    }

    let contents_json = r#"{
  "images": [
    {
      "filename": "AppIcon-1024.png",
      "idiom": "universal",
      "platform": "ios",
      "size": "1024x1024"
    }
  ],
  "info": {
    "author": "pingnative",
    "version": 1
  }
}
"#;
    fs::write(iconset_dir.join("Contents.json"), contents_json).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn sync_macos_icns(
    app_dir: &Path,
    resources_dir: &Path,
    cfg: &AppConfig,
) -> Result<bool, String> {
    fs::create_dir_all(resources_dir).map_err(|e| e.to_string())?;
    let icns_dst = resources_dir.join("AppIcon.icns");

    let staging = resources_dir.join(".icon_build");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let base_png = staging.join("base_1024.png");

    if let Some(src_rel) = cfg.icon_src.as_deref() {
        let src_path = app_dir.join(src_rel);
        if !src_path.is_file() {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!(
                "`icon` in pingnative.config.ts points to `{}`, which was not found",
                src_path.display()
            ));
        }
        if src_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("icns"))
            .unwrap_or(false)
        {
            fs::copy(&src_path, &icns_dst).map_err(|e| e.to_string())?;
            let _ = fs::remove_dir_all(&staging);
            return Ok(true);
        }
        fs::copy(&src_path, &base_png).map_err(|e| e.to_string())?;
    } else {
        let label = default_monogram(cfg);
        let bg = parse_hex_rgba(&cfg.icon_bg_color, [0x25, 0x63, 0xEB, 0xFF]);
        let fg = parse_hex_rgba(&cfg.icon_fg_color, [0xFF, 0xFF, 0xFF, 0xFF]);
        let rgba = render_pingnative_icon(512, bg, fg, &label, IconShape::Squircle);
        let png = encode_png_rgba(512, 512, &rgba);
        fs::write(&base_png, png).map_err(|e| e.to_string())?;
    }

    let iconset_dir = staging.join("AppIcon.iconset");
    fs::create_dir_all(&iconset_dir).map_err(|e| e.to_string())?;

    let sizes: &[(&str, u32)] = &[
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ];

    let mut generated_ok = cfg!(target_os = "macos");
    if generated_ok {
        for (filename, px) in sizes {
            let out_png = iconset_dir.join(filename);
            let status = std::process::Command::new("sips")
                .args(["-z", &px.to_string(), &px.to_string()])
                .arg(&base_png)
                .arg("--out")
                .arg(&out_png)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            if !status.map(|s| s.success()).unwrap_or(false) {
                generated_ok = false;
                break;
            }
        }
        if generated_ok {
            let iconutil_ok = std::process::Command::new("iconutil")
                .args(["-c", "icns"])
                .arg(&iconset_dir)
                .arg("-o")
                .arg(&icns_dst)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            generated_ok = iconutil_ok && icns_dst.is_file();
        }
    }
    let _ = fs::remove_dir_all(&staging);
    Ok(generated_ok)
}

/// Renders a 512x512 PNG icon byte buffer for Linux `.desktop`, `.deb`, and AppImage bundles.
pub fn render_linux_icon_png(app_dir: &Path, cfg: &AppConfig) -> Result<Vec<u8>, String> {
    if let Some(src_rel) = cfg.icon_src.as_deref() {
        let src_path = app_dir.join(src_rel);
        if src_path.is_file()
            && src_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            return fs::read(&src_path).map_err(|e| e.to_string());
        }
    }
    Ok(render_default_icon_png(512, cfg))
}

/// Renders a PNG byte buffer for the configured PingNative default icon at `size x size`.
pub fn render_default_icon_png(size: u32, cfg: &AppConfig) -> Vec<u8> {
    let label = default_monogram(cfg);
    let bg = parse_hex_rgba(&cfg.icon_bg_color, [0x25, 0x63, 0xEB, 0xFF]);
    let fg = parse_hex_rgba(&cfg.icon_fg_color, [0xFF, 0xFF, 0xFF, 0xFF]);
    let rgba = render_pingnative_icon(size, bg, fg, &label, IconShape::Squircle);
    encode_png_rgba(size, size, &rgba)
}

/// Writes `app-icon.png` into `target_dir` for runtime desktop window icons (`dev` & `build`).
pub fn sync_desktop_runtime_icon(
    app_dir: &Path,
    target_dir: &Path,
    cfg: &AppConfig,
) -> Result<PathBuf, String> {
    fs::create_dir_all(target_dir).map_err(|e| e.to_string())?;
    let dst = target_dir.join("app-icon.png");
    if let Some(src_rel) = cfg.icon_src.as_deref() {
        let src_path = app_dir.join(src_rel);
        if !src_path.is_file() {
            return Err(format!(
                "`icon` in pingnative.config.ts points to `{}`, which was not found",
                src_path.display()
            ));
        }
        if src_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            fs::copy(&src_path, &dst).map_err(|e| e.to_string())?;
            return Ok(dst);
        }
    }
    let png = render_default_icon_png(256, cfg);
    fs::write(&dst, png).map_err(|e| e.to_string())?;
    Ok(dst)
}

/// Encodes multi-resolution PNG frames into a Windows `.ico` container.
pub fn encode_ico_from_pngs(entries: &[(u32, &[u8])]) -> Vec<u8> {
    let count = entries.len().min(u16::MAX as usize);
    let mut out = Vec::with_capacity(6 + count * 16);
    out.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // Type 1 = ICO
    out.extend_from_slice(&(count as u16).to_le_bytes());

    let mut offset = (6 + count * 16) as u32;
    for &(size, png) in &entries[..count] {
        let dim = if size >= 256 { 0u8 } else { size as u8 };
        out.push(dim); // bWidth
        out.push(dim); // bHeight
        out.push(0); // bColorCount
        out.push(0); // bReserved
        out.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        out.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset = offset.saturating_add(png.len() as u32);
    }
    for &(_, png) in &entries[..count] {
        out.extend_from_slice(png);
    }
    out
}

fn rgba_to_win32_icon_dib(size: u32, rgba: &[u8]) -> Vec<u8> {
    let w = size as usize;
    let and_stride = w.div_ceil(32) * 4;
    let mask_bytes = and_stride * w;
    let xor_bytes = w * w * 4;
    let mut out = Vec::with_capacity(40 + xor_bytes + mask_bytes);

    // BITMAPINFOHEADER (biHeight is doubled to cover XOR + 1bpp AND mask)
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&((xor_bytes + mask_bytes) as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    // Bottom-up 32bpp BGRA XOR mask
    for y in (0..w).rev() {
        for x in 0..w {
            let idx = (y * w + x) * 4;
            out.push(rgba[idx + 2]);
            out.push(rgba[idx + 1]);
            out.push(rgba[idx]);
            out.push(rgba[idx + 3]);
        }
    }
    // Transparent AND mask bits for opaque/alpha pixels (32bpp alpha handles partial alpha)
    for y in (0..w).rev() {
        let mut row = vec![0u8; and_stride];
        for x in 0..w {
            if rgba[(y * w + x) * 4 + 3] == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

fn push_win32_res_entry(out: &mut Vec<u8>, res_type: u16, res_name: u16, payload: &[u8]) {
    let header_size: u32 = 32;
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes()); // DataSize
    out.extend_from_slice(&header_size.to_le_bytes()); // HeaderSize
    out.extend_from_slice(&0xFFFFu16.to_le_bytes()); // Numeric TYPE marker
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes()); // Numeric NAME marker
    out.extend_from_slice(&res_name.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&0x1030u16.to_le_bytes()); // MemoryFlags (MOVEABLE | PURE | DISCARDABLE)
    out.extend_from_slice(&0x0409u16.to_le_bytes()); // LanguageId (en-US)
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(payload);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// Encodes a standard Win32 binary `.res` file containing `RT_ICON` (#1..N) + `RT_GROUP_ICON` (#1).
pub fn encode_win32_res_from_icons(icons: &[(u32, &[u8])]) -> Vec<u8> {
    let count = icons.len().min(u16::MAX as usize);
    let mut out = Vec::with_capacity(4096);
    // Standard 32-byte Win32 .res file header (empty version entry)
    out.extend_from_slice(&[
        0, 0, 0, 0, // DataSize = 0
        0x20, 0, 0, 0, // HeaderSize = 32
        0xFF, 0xFF, 0, 0, // Type = 0
        0xFF, 0xFF, 0, 0, // Name = 0
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);

    let mut group = Vec::with_capacity(6 + count * 14);
    group.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    group.extend_from_slice(&1u16.to_le_bytes()); // Type 1 = Icon
    group.extend_from_slice(&(count as u16).to_le_bytes());

    for (idx, &(size, data)) in icons[..count].iter().enumerate() {
        let icon_id = (idx + 1) as u16;
        push_win32_res_entry(&mut out, 3 /* RT_ICON */, icon_id, data);

        let dim = if size >= 256 { 0u8 } else { size as u8 };
        group.push(dim); // bWidth
        group.push(dim); // bHeight
        group.push(0); // bColorCount
        group.push(0); // bReserved
        group.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        out_u16(&mut group, 32); // wBitCount
        group.extend_from_slice(&(data.len() as u32).to_le_bytes()); // dwBytesInRes
        group.extend_from_slice(&icon_id.to_le_bytes()); // nId
    }

    push_win32_res_entry(&mut out, 14 /* RT_GROUP_ICON */, 1, &group);
    out
}

fn out_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

/// Generates Windows `app.ico`, `app-icon.png`, and `windows_app.res` (for PE `.exe` embedding).
pub fn sync_windows_icon(
    app_dir: &Path,
    win_dir: &Path,
    crate_out_dir: &Path,
    cfg: &AppConfig,
) -> Result<(), String> {
    fs::create_dir_all(win_dir).map_err(|e| e.to_string())?;
    let _ = sync_desktop_runtime_icon(app_dir, win_dir, cfg)?;

    if let Some(src_rel) = cfg.icon_src.as_deref() {
        let src_path = app_dir.join(src_rel);
        if src_path.is_file()
            && src_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("ico"))
        {
            let ico_bytes = fs::read(&src_path).map_err(|e| e.to_string())?;
            fs::write(win_dir.join("app.ico"), &ico_bytes).map_err(|e| e.to_string())?;
            if let Some(res_bytes) = ico_bytes_to_win32_res(&ico_bytes) {
                fs::write(crate_out_dir.join("windows_app.res"), res_bytes)
                    .map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
    }

    let label = default_monogram(cfg);
    let bg = parse_hex_rgba(&cfg.icon_bg_color, [0x25, 0x63, 0xEB, 0xFF]);
    let fg = parse_hex_rgba(&cfg.icon_fg_color, [0xFF, 0xFF, 0xFF, 0xFF]);

    let mut ico_pngs = Vec::new();
    let mut res_payloads = Vec::new();
    for &sz in &[16u32, 32u32, 48u32] {
        let rgba = render_pingnative_icon(sz, bg, fg, &label, IconShape::Squircle);
        ico_pngs.push((sz, encode_png_rgba(sz, sz, &rgba)));
        res_payloads.push((sz, rgba_to_win32_icon_dib(sz, &rgba)));
    }
    let rgba_256 = render_pingnative_icon(256, bg, fg, &label, IconShape::Squircle);
    let png_256 = encode_png_rgba(256, 256, &rgba_256);
    ico_pngs.push((256, png_256.clone()));
    res_payloads.push((256, png_256));

    let ico_refs: Vec<(u32, &[u8])> = ico_pngs.iter().map(|(s, p)| (*s, p.as_slice())).collect();
    let res_refs: Vec<(u32, &[u8])> = res_payloads
        .iter()
        .map(|(s, p)| (*s, p.as_slice()))
        .collect();

    fs::write(win_dir.join("app.ico"), encode_ico_from_pngs(&ico_refs))
        .map_err(|e| e.to_string())?;
    fs::write(
        crate_out_dir.join("windows_app.res"),
        encode_win32_res_from_icons(&res_refs),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn ico_bytes_to_win32_res(ico: &[u8]) -> Option<Vec<u8>> {
    if ico.len() < 6
        || u16::from_le_bytes([ico[0], ico[1]]) != 0
        || u16::from_le_bytes([ico[2], ico[3]]) != 1
    {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if count == 0 || ico.len() < 6 + count * 16 {
        return None;
    }
    let mut slices: Vec<(u32, &[u8])> = Vec::with_capacity(count);
    for i in 0..count {
        let e = &ico[6 + i * 16..6 + (i + 1) * 16];
        let w = if e[0] == 0 { 256 } else { e[0] as u32 };
        let sz = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let off = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
        let end = off.checked_add(sz)?;
        if end > ico.len() {
            return None;
        }
        slices.push((w, &ico[off..end]));
    }
    Some(encode_win32_res_from_icons(&slices))
}

fn clear_android_mipmap_icons(res_dir: &Path) {
    for folder in [
        "mipmap-mdpi",
        "mipmap-hdpi",
        "mipmap-xhdpi",
        "mipmap-xxhdpi",
        "mipmap-xxxhdpi",
    ] {
        let dir = res_dir.join(folder);
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if matches!(
                        stem,
                        "ic_launcher" | "ic_launcher_round" | "ic_launcher_foreground"
                    ) {
                        let _ = fs::remove_file(p);
                    }
                }
            }
        }
    }
}

fn normalize_hex_rgb(hex: &str, fallback: &str) -> String {
    let trimmed = hex.trim();
    if trimmed.starts_with('#') && (trimmed.len() == 7 || trimmed.len() == 9) {
        trimmed.to_uppercase()
    } else {
        fallback.to_string()
    }
}

#[derive(Clone, Copy)]
enum IconShape {
    Square,
    Squircle,
    Circle,
    ForegroundOnly,
}

fn render_pingnative_icon(
    size: u32,
    bg: [u8; 4],
    fg: [u8; 4],
    label: &str,
    shape: IconShape,
) -> Vec<u8> {
    let s = size as usize;
    let mut pixels = vec![0u8; s * s * 4];
    let sf = size as f32;
    let cx = sf * 0.5;
    let cy = sf * 0.5;
    let glyph_scale = match shape {
        IconShape::ForegroundOnly => 0.54,
        _ => 0.78,
    };

    for py in 0..size {
        for px in 0..size {
            let x = px as f32 + 0.5;
            let y = py as f32 + 0.5;
            let t = ((x + y) / (2.0 * sf)).clamp(0.0, 1.0);

            // Base shape alpha & subtle PingNative diagonal gradient
            let bg_alpha = match shape {
                IconShape::ForegroundOnly => 0.0,
                IconShape::Square => 1.0,
                IconShape::Circle => {
                    let dx = x - cx;
                    let dy = y - cy;
                    let d = (dx * dx + dy * dy).sqrt() - sf * 0.46;
                    (1.0 - d).clamp(0.0, 1.0)
                }
                IconShape::Squircle => {
                    let margin = sf * 0.05;
                    let rad = sf * 0.22;
                    let half = sf * 0.5 - margin - rad;
                    let dx = (x - cx).abs() - half;
                    let dy = (y - cy).abs() - half;
                    let ox = dx.max(0.0);
                    let oy = dy.max(0.0);
                    let d = (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - rad;
                    (1.0 - d).clamp(0.0, 1.0)
                }
            };

            let mut out = if bg_alpha > 0.0 {
                // Brighter top-left, deeper bottom-right gradient
                let top_boost = 1.08 - t * 0.20;
                [
                    ((bg[0] as f32 * top_boost).clamp(0.0, 255.0)) as u8,
                    ((bg[1] as f32 * top_boost).clamp(0.0, 255.0)) as u8,
                    ((bg[2] as f32 * top_boost).clamp(0.0, 255.0)) as u8,
                    (bg_alpha * 255.0) as u8,
                ]
            } else {
                [0, 0, 0, 0]
            };

            // Normalize coordinates into [-0.5, 0.5] scaled by `glyph_scale`
            let nx = (x - cx) / (sf * glyph_scale);
            let ny = (y - cy) / (sf * glyph_scale);

            // Ping wave accent arcs in upper-right corner
            let wave_cov = ping_arcs_coverage(nx, ny, sf * glyph_scale);
            if wave_cov > 0.0 {
                out = blend_rgba(out, [fg[0], fg[1], fg[2], (wave_cov * 175.0) as u8]);
            }

            // Crisp monogram glyphs centered slightly left/below ping waves
            let text_cov = monogram_coverage(nx + 0.02, ny + 0.03, label, sf * glyph_scale);
            if text_cov > 0.0 {
                out = blend_rgba(out, [fg[0], fg[1], fg[2], (text_cov * fg[3] as f32) as u8]);
            }

            let idx = ((py as usize) * s + (px as usize)) * 4;
            pixels[idx..idx + 4].copy_from_slice(&out);
        }
    }
    pixels
}

fn blend_rgba(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let sa = src[3] as f32 / 255.0;
    let da = dst[3] as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    if oa <= 0.0001 {
        return [0, 0, 0, 0];
    }
    let mix = |c_s: u8, c_d: u8| -> u8 {
        let v = ((c_s as f32 * sa + c_d as f32 * da * (1.0 - sa)) / oa).clamp(0.0, 255.0);
        v.round() as u8
    };
    [
        mix(src[0], dst[0]),
        mix(src[1], dst[1]),
        mix(src[2], dst[2]),
        (oa * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn ping_arcs_coverage(nx: f32, ny: f32, px_scale: f32) -> f32 {
    // Center of ping ripples near top-right `(0.26, -0.26)`
    let dx = nx - 0.24;
    let dy = ny + 0.24;
    if dx < -0.02 || dy > 0.02 {
        return 0.0;
    }
    let dist = (dx * dx + dy * dy).sqrt();
    let thickness = 0.024;
    let aa = (1.1 / px_scale).max(0.008);
    let d1 = (dist - 0.075).abs() - thickness * 0.5;
    let d2 = (dist - 0.145).abs() - thickness * 0.5;
    let c1 = (1.0 - d1 / aa).clamp(0.0, 1.0);
    let c2 = (1.0 - d2 / aa).clamp(0.0, 1.0) * 0.65;
    c1.max(c2)
}

fn seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 {
        ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = px - (ax + t * vx);
    let dy = py - (ay + t * vy);
    (dx * dx + dy * dy).sqrt()
}

fn monogram_coverage(nx: f32, ny: f32, label: &str, px_scale: f32) -> f32 {
    let chars: Vec<char> = label.chars().take(2).collect();
    if chars.is_empty() {
        return 0.0;
    }
    let aa = (1.15 / px_scale).max(0.009);
    let r = 0.036;
    let mut best = 0.0f32;
    let count = chars.len();
    for (idx, ch) in chars.into_iter().enumerate() {
        let cx_off = if count == 1 {
            0.0
        } else if idx == 0 {
            -0.155
        } else {
            0.145
        };
        let gx = (nx - cx_off) / 0.105;
        let gy = ny / 0.175;
        let cov = glyph_bitmap_or_sdf(ch, gx, gy, r / 0.105, aa / 0.105);
        best = best.max(cov);
    }
    best
}

fn glyph_bitmap_or_sdf(ch: char, gx: f32, gy: f32, stroke: f32, aa: f32) -> f32 {
    let mut d = match ch.to_ascii_uppercase() {
        'P' => {
            let s1 = seg_dist(gx, gy, -0.8, -1.0, -0.8, 1.0);
            let s2 = seg_dist(gx, gy, -0.8, -1.0, 0.25, -1.0);
            let s3 = seg_dist(gx, gy, -0.8, 0.05, 0.25, 0.05);
            let arc = if gx >= 0.25 {
                let dx = gx - 0.25;
                let dy = gy + 0.475;
                ((dx * dx + dy * dy).sqrt() - 0.525).abs()
            } else {
                9.0
            };
            s1.min(s2).min(s3).min(arc)
        }
        'N' => {
            let s1 = seg_dist(gx, gy, -0.8, -1.0, -0.8, 1.0);
            let s2 = seg_dist(gx, gy, -0.8, -1.0, 0.8, 1.0);
            let s3 = seg_dist(gx, gy, 0.8, -1.0, 0.8, 1.0);
            s1.min(s2).min(s3)
        }
        other => bitmap_5x7_sdf(other, gx, gy),
    };
    d -= stroke;
    (1.0 - d / aa).clamp(0.0, 1.0)
}

fn bitmap_5x7_sdf(ch: char, gx: f32, gy: f32) -> f32 {
    let rows: [u8; 7] = match ch {
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
        'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        _ => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
    };
    let mut best = 9.0f32;
    for (r_idx, bits) in rows.iter().enumerate() {
        for c_idx in 0..5 {
            if (bits >> (4 - c_idx)) & 1 == 1 {
                let cx = -0.8 + (c_idx as f32) * 0.4;
                let cy = -0.9 + (r_idx as f32) * 0.3;
                let d = ((gx - cx).powi(2) + (gy - cy).powi(2)).sqrt() + 0.12;
                best = best.min(d);
            }
        }
    }
    best
}

pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row_bytes = (width as usize) * 4 + 1;
    let mut raw = Vec::with_capacity(row_bytes * (height as usize));
    for y in 0..height as usize {
        raw.push(0); // PNG filter type 0 (None)
        let start = y * (width as usize) * 4;
        raw.extend_from_slice(&rgba[start..start + (width as usize) * 4]);
    }

    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0usize;
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65535);
        let bfinal = u8::from(offset + chunk_len >= raw.len());
        zlib.push(bfinal);
        let len_le = (chunk_len as u16).to_le_bytes();
        let nlen_le = (!(chunk_len as u16)).to_le_bytes();
        zlib.extend_from_slice(&len_le);
        zlib.extend_from_slice(&nlen_le);
        zlib.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // 8-bit
    ihdr[9] = 6; // RGBA
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &zlib);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn write_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xFFFF_FFFF, kind);
    crc = crc32_update(crc, data) ^ 0xFFFF_FFFF;
    out.extend_from_slice(&crc.to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + u32::from(byte)) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_default_pingnative_png_icons() {
        let cfg = AppConfig::default();
        let bg = parse_hex_rgba(&cfg.icon_bg_color, [0x25, 0x63, 0xEB, 0xFF]);
        let fg = parse_hex_rgba(&cfg.icon_fg_color, [0xFF, 0xFF, 0xFF, 0xFF]);
        let rgba = render_pingnative_icon(96, bg, fg, &default_monogram(&cfg), IconShape::Squircle);
        assert_eq!(rgba.len(), 96 * 96 * 4);
        let png = encode_png_rgba(96, 96, &rgba);
        assert!(png.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));
        assert!(png.ends_with(b"IEND\xaeB`\x82"));
    }

    #[test]
    fn syncs_default_android_and_ios_icons_cleanly() {
        let tmp = std::env::temp_dir().join(format!("pingnative_icon_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let android_out = tmp.join("android");
        let ios_out = tmp.join("ios");
        let cfg = AppConfig::default();

        sync_android_icons(&tmp, &android_out, &cfg).expect("sync default android icons");
        assert!(android_out
            .join("app/src/main/res/mipmap-xxxhdpi/ic_launcher.png")
            .is_file());
        assert!(android_out
            .join("app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml")
            .is_file());

        sync_ios_icons(&tmp, &ios_out, &cfg).expect("sync default ios icons");
        assert!(ios_out
            .join("Assets.xcassets/AppIcon.appiconset/AppIcon-1024.png")
            .is_file());

        let win_out = tmp.join("windows");
        let crate_out = tmp.join("crate");
        fs::create_dir_all(&crate_out).unwrap();
        sync_windows_icon(&tmp, &win_out, &crate_out, &cfg).expect("sync default windows icon");
        let ico = fs::read(win_out.join("app.ico")).unwrap();
        assert!(ico.len() > 22 && u16::from_le_bytes([ico[2], ico[3]]) == 1);
        assert!(win_out.join("app-icon.png").is_file());
        let res = fs::read(crate_out.join("windows_app.res")).unwrap();
        assert!(res.len() > 64 && res[4..8] == [0x20, 0, 0, 0]);
        let _ = fs::remove_dir_all(&tmp);
    }
}
