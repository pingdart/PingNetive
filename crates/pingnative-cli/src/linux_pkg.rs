use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::config::AppConfig;

pub fn linux_desktop_entry(cfg: &AppConfig, exec_name: &str, icon_name: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={}\nComment={} (PingNative native desktop app)\nExec={exec_name}\nIcon={icon_name}\nTerminal=false\nCategories=Utility;Development;\nStartupWMClass={}\n",
        cfg.app_name, cfg.app_name, cfg.bundle_id
    )
}

pub fn appstream_metainfo_xml(cfg: &AppConfig, exec_name: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>{}</id>
  <name>{}</name>
  <summary>{} desktop application built with PingNative</summary>
  <metadata_license>MIT</metadata_license>
  <project_license>MIT</project_license>
  <launchable type="desktop-id">{exec_name}.desktop</launchable>
  <provides>
    <binary>{exec_name}</binary>
  </provides>
  <releases>
    <release version="{}" date="2026-12-07"/>
  </releases>
</component>
"#,
        cfg.bundle_id, cfg.app_name, cfg.app_name, cfg.version
    )
}

fn push_tar_entry(tar: &mut Vec<u8>, path_in_tar: &str, mode: u32, is_dir: bool, data: &[u8]) {
    let clean_name = path_in_tar.trim_start_matches("./");
    let mut name_str = if clean_name.is_empty() {
        ".".to_string()
    } else {
        clean_name.to_string()
    };
    if is_dir && !name_str.ends_with('/') {
        name_str.push('/');
    }
    let mut header = [0u8; 512];
    let name_bytes = name_str.as_bytes();
    let copy_len = name_bytes.len().min(100);
    header[0..copy_len].copy_from_slice(&name_bytes[..copy_len]);

    write_octal(&mut header[100..108], mode as usize);
    write_octal(&mut header[108..116], 0);
    write_octal(&mut header[116..124], 0);
    write_octal(&mut header[124..136], if is_dir { 0 } else { data.len() });
    write_octal(&mut header[136..148], 1_733_500_000);
    header[148..156].fill(b' ');
    header[156] = if is_dir { b'5' } else { b'0' };
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let root = b"root";
    header[265..269].copy_from_slice(root);
    header[297..301].copy_from_slice(root);

    let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    let chk = format!("{sum:06o}\0 ");
    header[148..156].copy_from_slice(chk.as_bytes());

    tar.extend_from_slice(&header);
    if !is_dir && !data.is_empty() {
        tar.extend_from_slice(data);
        let rem = data.len() % 512;
        if rem != 0 {
            tar.resize(tar.len() + (512 - rem), 0);
        }
    }
}

fn write_octal(dst: &mut [u8], val: usize) {
    let width = dst.len() - 1;
    let formatted = format!("{val:0width$o}");
    let bytes = formatted.as_bytes();
    let take = bytes.len().min(width);
    dst[..width].fill(b'0');
    dst[width - take..width].copy_from_slice(&bytes[bytes.len() - take..]);
    dst[width] = 0;
}

fn finish_tar(mut tar: Vec<u8>) -> Vec<u8> {
    tar.resize(tar.len() + 1024, 0);
    tar
}

fn maybe_gzip(data: &[u8]) -> (Vec<u8>, &'static str) {
    let Ok(mut child) = Command::new("gzip")
        .arg("-n")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return (data.to_vec(), "");
    };
    let mut stdin = child.stdin.take();
    let out = std::thread::scope(|s| {
        if let Some(mut writer) = stdin.take() {
            s.spawn(move || {
                let _ = writer.write_all(data);
            });
        }
        child.wait_with_output()
    });
    if let Ok(out) = out {
        if out.status.success() && !out.stdout.is_empty() {
            return (out.stdout, ".gz");
        }
    }
    (data.to_vec(), "")
}

fn push_ar_member(ar: &mut Vec<u8>, name: &str, data: &[u8]) {
    let mut hdr = format!(
        "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
        name,
        1_733_500_000,
        0,
        0,
        "100644",
        data.len()
    );
    if hdr.len() > 60 {
        hdr.truncate(60);
    }
    ar.extend_from_slice(hdr.as_bytes());
    ar.extend_from_slice(data);
    if !data.len().is_multiple_of(2) {
        ar.push(b'\n');
    }
}

fn add_dir_to_tar(tar: &mut Vec<u8>, src_dir: &Path, tar_prefix: &str) -> Result<(), String> {
    if !src_dir.is_dir() {
        return Ok(());
    }
    push_tar_entry(tar, tar_prefix, 0o755, true, &[]);
    let mut entries: Vec<PathBuf> = fs::read_dir(src_dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|v| v.path()))
        .collect();
    entries.sort();
    for entry in entries {
        let name = entry
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let child_tar = format!("{tar_prefix}/{name}");
        if entry.is_dir() {
            add_dir_to_tar(tar, &entry, &child_tar)?;
        } else if entry.is_file() {
            let bytes = fs::read(&entry).map_err(|e| e.to_string())?;
            push_tar_entry(tar, &child_tar, 0o644, false, &bytes);
        }
    }
    Ok(())
}

/// Builds a Debian `.deb` package (`!<arch>\n` with `debian-binary`, `control.tar*`, `data.tar*`).
pub fn build_deb_package(
    out_deb: &Path,
    cfg: &AppConfig,
    slug: &str,
    deb_arch: &str,
    binary_bytes: &[u8],
    assets_root: &Path,
    icon_png_512: Option<&[u8]>,
) -> Result<(), String> {
    let pkg_name = slug.replace('_', "-");
    let installed_kb = (binary_bytes.len() / 1024).max(1);
    let control = format!(
        "Package: {pkg_name}\nVersion: {}\nSection: utils\nPriority: optional\nArchitecture: {deb_arch}\nInstalled-Size: {installed_kb}\nMaintainer: PingNative Contributors\nDescription: {} native Linux desktop app\n Built with PingNative AOT compiler and Cairo/GTK-free desktop runtime.\n",
        cfg.version, cfg.app_name
    );

    let mut ctrl_tar = Vec::new();
    push_tar_entry(&mut ctrl_tar, "./control", 0o644, false, control.as_bytes());
    let (ctrl_blob, ctrl_ext) = maybe_gzip(&finish_tar(ctrl_tar));

    let mut data_tar = Vec::new();
    push_tar_entry(&mut data_tar, "usr", 0o755, true, &[]);
    push_tar_entry(&mut data_tar, "usr/bin", 0o755, true, &[]);
    push_tar_entry(
        &mut data_tar,
        &format!("usr/bin/{slug}"),
        0o755,
        false,
        binary_bytes,
    );
    push_tar_entry(&mut data_tar, "usr/share", 0o755, true, &[]);
    push_tar_entry(&mut data_tar, "usr/share/applications", 0o755, true, &[]);
    let desktop = linux_desktop_entry(cfg, slug, slug);
    push_tar_entry(
        &mut data_tar,
        &format!("usr/share/applications/{slug}.desktop"),
        0o644,
        false,
        desktop.as_bytes(),
    );
    if let Some(png) = icon_png_512 {
        push_tar_entry(&mut data_tar, "usr/share/icons", 0o755, true, &[]);
        push_tar_entry(&mut data_tar, "usr/share/icons/hicolor", 0o755, true, &[]);
        push_tar_entry(
            &mut data_tar,
            "usr/share/icons/hicolor/512x512",
            0o755,
            true,
            &[],
        );
        push_tar_entry(
            &mut data_tar,
            "usr/share/icons/hicolor/512x512/apps",
            0o755,
            true,
            &[],
        );
        push_tar_entry(
            &mut data_tar,
            &format!("usr/share/icons/hicolor/512x512/apps/{slug}.png"),
            0o644,
            false,
            png,
        );
    }
    push_tar_entry(&mut data_tar, "usr/share/pingnative", 0o755, true, &[]);
    add_dir_to_tar(
        &mut data_tar,
        &assets_root.join("public"),
        "usr/share/pingnative/public",
    )?;
    add_dir_to_tar(
        &mut data_tar,
        &assets_root.join("fonts"),
        "usr/share/pingnative/fonts",
    )?;
    let (data_blob, data_ext) = maybe_gzip(&finish_tar(data_tar));

    let mut ar = b"!<arch>\n".to_vec();
    push_ar_member(&mut ar, "debian-binary", b"2.0\n");
    push_ar_member(&mut ar, &format!("control.tar{ctrl_ext}"), &ctrl_blob);
    push_ar_member(&mut ar, &format!("data.tar{data_ext}"), &data_blob);

    if let Some(parent) = out_deb.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(out_deb, ar).map_err(|e| e.to_string())?;
    Ok(())
}

/// Populates an AppDir layout and optionally packs it into `.AppImage` with `appimagetool`.
pub fn stage_appdir_and_maybe_pack(
    appdir: &Path,
    out_appimage: &Path,
    cfg: &AppConfig,
    slug: &str,
    binary_path: &Path,
    assets_root: &Path,
    icon_png_512: Option<&[u8]>,
) -> Result<bool, String> {
    let _ = fs::remove_dir_all(appdir);
    let usr_bin = appdir.join("usr").join("bin");
    let usr_share_pn = appdir.join("usr").join("share").join("pingnative");
    let usr_apps = appdir.join("usr").join("share").join("applications");
    let usr_meta = appdir.join("usr").join("share").join("metainfo");
    fs::create_dir_all(&usr_bin).map_err(|e| e.to_string())?;
    fs::create_dir_all(&usr_share_pn).map_err(|e| e.to_string())?;
    fs::create_dir_all(&usr_apps).map_err(|e| e.to_string())?;
    fs::create_dir_all(&usr_meta).map_err(|e| e.to_string())?;

    let bin_dst = usr_bin.join(slug);
    fs::copy(binary_path, &bin_dst).map_err(|e| e.to_string())?;
    let apprun = appdir.join("AppRun");
    let apprun_script = format!(
        "#!/bin/sh\nHERE=\"$(dirname \"$(readlink -f \"$0\")\")\"\nexport PINGNATIVE_ASSET_ROOT=\"$HERE/usr/share/pingnative\"\nexec \"$HERE/usr/bin/{slug}\" \"$@\"\n"
    );
    fs::write(&apprun, apprun_script).map_err(|e| e.to_string())?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for f in [&bin_dst, &apprun] {
            let mut perms = fs::metadata(f).map_err(|e| e.to_string())?.permissions();
            perms.set_mode(0o755);
            fs::set_permissions(f, perms).map_err(|e| e.to_string())?;
        }
    }

    let desktop = linux_desktop_entry(cfg, slug, slug);
    fs::write(appdir.join(format!("{slug}.desktop")), &desktop).map_err(|e| e.to_string())?;
    fs::write(usr_apps.join(format!("{slug}.desktop")), &desktop).map_err(|e| e.to_string())?;
    fs::write(
        usr_meta.join(format!("{}.appdata.xml", cfg.bundle_id)),
        appstream_metainfo_xml(cfg, slug),
    )
    .map_err(|e| e.to_string())?;

    if let Some(png) = icon_png_512 {
        fs::write(appdir.join(format!("{slug}.png")), png).map_err(|e| e.to_string())?;
        let hicolor = appdir
            .join("usr")
            .join("share")
            .join("icons")
            .join("hicolor")
            .join("512x512")
            .join("apps");
        fs::create_dir_all(&hicolor).map_err(|e| e.to_string())?;
        fs::write(hicolor.join(format!("{slug}.png")), png).map_err(|e| e.to_string())?;
    }

    if assets_root.join("public").is_dir() {
        crate::copy_dir_recursive(&assets_root.join("public"), &usr_share_pn.join("public"))
            .map_err(|e| e.to_string())?;
    }
    if assets_root.join("fonts").is_dir() {
        crate::copy_dir_recursive(&assets_root.join("fonts"), &usr_share_pn.join("fonts"))
            .map_err(|e| e.to_string())?;
    }

    if let Ok(status) = Command::new("appimagetool")
        .arg(appdir)
        .arg(out_appimage)
        .env("ARCH", std::env::consts::ARCH)
        .status()
    {
        if status.success() && out_appimage.is_file() {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn build_rpm_with_rpmbuild(
    rpm_staging: &Path,
    out_rpm: &Path,
    cfg: &AppConfig,
    slug: &str,
    rpm_arch: &str,
    binary_path: &Path,
    assets_root: &Path,
) -> Result<(), String> {
    let check = Command::new("rpmbuild")
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !check.map(|s| s.success()).unwrap_or(false) {
        return Err("RPM packaging requires `rpmbuild` on the host PATH.".into());
    }

    let _ = fs::remove_dir_all(rpm_staging);
    for sub in ["BUILD", "RPMS", "SOURCES", "SPECS", "SRPMS"] {
        fs::create_dir_all(rpm_staging.join(sub)).map_err(|e| e.to_string())?;
    }
    let abs_staging = fs::canonicalize(rpm_staging).unwrap_or_else(|_| rpm_staging.to_path_buf());
    let abs_bin = fs::canonicalize(binary_path).unwrap_or_else(|_| binary_path.to_path_buf());
    let abs_assets = fs::canonicalize(assets_root).unwrap_or_else(|_| assets_root.to_path_buf());
    let spec_path = abs_staging.join("SPECS").join(format!("{slug}.spec"));
    let src_bin = abs_bin.to_string_lossy().replace('\'', "");
    let src_pub = abs_assets.join("public");
    let src_fonts = abs_assets.join("fonts");
    let desktop = linux_desktop_entry(cfg, slug, slug);
    fs::write(
        abs_staging.join("SOURCES").join(format!("{slug}.desktop")),
        desktop,
    )
    .map_err(|e| e.to_string())?;

    let mut install_lines = format!(
        "mkdir -p %{{buildroot}}/usr/bin %{{buildroot}}/usr/share/applications %{{buildroot}}/usr/share/pingnative\ncp '{src_bin}' %{{buildroot}}/usr/bin/{slug}\nchmod 755 %{{buildroot}}/usr/bin/{slug}\ncp %{{_sourcedir}}/{slug}.desktop %{{buildroot}}/usr/share/applications/{slug}.desktop\n"
    );
    if src_pub.is_dir() {
        install_lines.push_str(&format!(
            "cp -r '{}' %{{buildroot}}/usr/share/pingnative/public\n",
            src_pub.to_string_lossy()
        ));
    }
    if src_fonts.is_dir() {
        install_lines.push_str(&format!(
            "cp -r '{}' %{{buildroot}}/usr/share/pingnative/fonts\n",
            src_fonts.to_string_lossy()
        ));
    }

    let spec = format!(
        r#"Name: {slug}
Version: {}
Release: 1
Summary: {} native Linux desktop application
License: MIT
BuildArch: {rpm_arch}

%description
PingNative AOT native Linux desktop application.

%install
{install_lines}

%files
/usr/bin/{slug}
/usr/share/applications/{slug}.desktop
/usr/share/pingnative
"#,
        cfg.version, cfg.app_name
    );
    fs::write(&spec_path, spec).map_err(|e| e.to_string())?;

    let status = Command::new("rpmbuild")
        .arg("-bb")
        .arg("--define")
        .arg(format!("_topdir {}", abs_staging.display()))
        .arg("--target")
        .arg(rpm_arch)
        .arg(&spec_path)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("rpmbuild failed with status {status}"));
    }

    if let Some(found) = crate::find_file_named_with_ext(&abs_staging.join("RPMS"), "rpm") {
        fs::copy(found, out_rpm).map_err(|e| e.to_string())?;
        Ok(())
    } else {
        Err("rpmbuild completed but no .rpm artifact was found under RPMS/".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_linux_desktop_entry_and_deb_archive() {
        let cfg = AppConfig {
            app_name: "PingNative CRM".into(),
            bundle_id: "dev.pingnative.crm".into(),
            version: "0.1.0".into(),
            ..Default::default()
        };
        let desktop = linux_desktop_entry(&cfg, "pingnativecrm", "pingnativecrm");
        assert!(desktop.contains("Name=PingNative CRM"));
        assert!(desktop.contains("Exec=pingnativecrm"));
        assert!(desktop.contains("StartupWMClass=dev.pingnative.crm"));

        let tmp = std::env::temp_dir().join(format!("pn_deb_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("public")).unwrap();
        fs::write(tmp.join("public").join("hello.txt"), b"ok").unwrap();
        let deb_path = tmp.join("pingnativecrm.deb");
        build_deb_package(
            &deb_path,
            &cfg,
            "pingnativecrm",
            "amd64",
            b"\x7fELFdummy-linux-binary",
            &tmp,
            Some(b"\x89PNGdummy"),
        )
        .unwrap();

        let bytes = fs::read(&deb_path).unwrap();
        assert!(bytes.starts_with(b"!<arch>\n"));
        assert!(bytes.windows(13).any(|w| w == b"debian-binary"));
        assert!(bytes.windows(11).any(|w| w == b"control.tar"));
        assert!(bytes.windows(8).any(|w| w == b"data.tar"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
