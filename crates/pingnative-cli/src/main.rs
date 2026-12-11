use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, SystemTime};

mod android_dev_server;
mod config;
mod conformance_cmd;
mod deps_cmd;
mod desktop_shell;
mod font_sync;
mod icon_gen;
mod ios_proj;
mod linux_pkg;
mod scanner;
mod term_log;
mod test_cmd;

use android_dev_server::{start_android_live_server, ANDROID_DEV_PORT};
use config::{load_app_config, AppConfig};
use desktop_shell::DesktopShellApp;
use font_sync::{sync_android_fonts, sync_desktop_fonts, sync_ios_fonts};
use icon_gen::{
    render_linux_icon_png, sync_android_icons, sync_desktop_runtime_icon, sync_ios_icons,
    sync_macos_icns, sync_windows_icon,
};
use pingnative_compiler::{
    compile_tsx_file_for_target_with_semantics, emit_full_app_crate, extract_safe_area_from_tsx,
    AppRouteCodegen, JsSemanticsMode,
};
use pingnative_router::scan_app_dir;
use pingnative_runtime::{get_module_capabilities, is_method_implemented, CompileTarget};

fn main() -> ExitCode {
    term_log::init_console_colors();
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return ExitCode::SUCCESS;
    }

    let handle = thread::Builder::new()
        .name("pingnative-main".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(move || run(args))
        .expect("spawn 16 MiB CLI thread");
    match handle.join() {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(err)) => {
            term_log::log_error(&format!("pingnative error: {err}"));
            ExitCode::FAILURE
        }
        Err(_) => {
            term_log::log_error("pingnative internal worker panicked");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    let cmd = args[0].as_str();
    let app_dir = find_flag(&args, "--app")?
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let out_dir = find_flag(&args, "--out")?
        .map(PathBuf::from)
        .unwrap_or_else(|| app_dir.join(".pingnative").join("aot"));

    let device_flag = find_flag(&args, "--device")?.or(find_flag(&args, "-d")?);
    let abi_flag = find_flag(&args, "--abi")?;
    let arch_flag = find_flag(&args, "--arch")?;
    let sign_flag = find_flag(&args, "--sign")?;
    let aab_flag = args.iter().any(|a| a == "--aab");
    let dmg_flag = args.iter().any(|a| a == "--dmg");
    let ipa_flag = args.iter().any(|a| a == "--ipa");
    let appimage_flag = args.iter().any(|a| a == "--appimage");
    let deb_flag = args.iter().any(|a| a == "--deb");
    let rpm_flag = args.iter().any(|a| a == "--rpm");
    let notarize_flag = args.iter().any(|a| a == "--notarize");
    let release_flag = args.iter().any(|a| a == "--release");
    let json_flag = args.iter().any(|a| a == "--json");
    let skip_tc_flag = args.iter().any(|a| a == "--skip-typecheck");
    if skip_tc_flag {
        env::set_var("PINGNATIVE_SKIP_TYPECHECK", "1");
    }
    if let Some(mode) = parse_js_semantics_flag(&args)? {
        match mode.as_str() {
            "legacy" | "heap" => env::set_var("PINGNATIVE_JS_SEMANTICS", &mode),
            other => {
                return Err(format!(
                    "Unknown `--js-semantics` mode `{other}` (expected `legacy` or `heap`)."
                ));
            }
        }
    }

    match cmd {
        "devices" => {
            list_devices();
            Ok(())
        }
        "docs-matrix" => {
            println!("{}", generate_capability_matrix_markdown());
            Ok(())
        }
        "doctor" => scanner::run_doctor(),
        "test" => test_cmd::run_test_command(&args[1..]),
        "info" => {
            println!("PingNative CLI & Engine v0.1.0-alpha.5");
            println!(
                "  Host OS / Arch : {} / {}",
                env::consts::OS,
                env::consts::ARCH
            );
            println!("  Targets        : web, android, ios, windows, macos, linux");
            println!("  Compiler IR    : TypeScript/TSX -> Rust/LLVM AOT (Zero JS Engine)");
            println!("  Renderer       : PingEngine Flexbox/Grid + Vector DrawCommand");
            Ok(())
        }
        "check" => {
            scanner::run_ts_semantic_precheck(&app_dir, skip_tc_flag)?;
            let rep = scanner::scan_nextjs_app_compatibility(&app_dir);
            if json_flag {
                println!("{}", rep.format_json());
            } else {
                println!("{}", rep.format_human());
            }
            let unsupported = rep.count_by(scanner::CompatCategory::Unsupported);
            if unsupported > 0 {
                return Err(format!(
                    "Found {unsupported} unsupported construct(s) for Native AOT in `{}`.",
                    app_dir.display()
                ));
            }
            Ok(())
        }
        "inspect" => {
            let rep = scanner::scan_nextjs_app_compatibility(&app_dir);
            if json_flag {
                println!("{}", rep.format_json());
            } else {
                println!("{}", rep.format_human());
            }
            Ok(())
        }
        "deps" => {
            let sub_args: Vec<String> = args
                .iter()
                .skip(1)
                .filter(|a| *a != "--json" && *a != "--skip-typecheck")
                .cloned()
                .collect();
            let filtered = strip_flag_pair(&sub_args, "--app");
            deps_cmd::run_deps_command(&app_dir, &filtered, json_flag)
        }
        "clean" => {
            let dot_pn = app_dir.join(".pingnative");
            if dot_pn.is_dir() {
                fs::remove_dir_all(&dot_pn).map_err(|e| e.to_string())?;
                println!("Cleaned PingNative build artifacts -> {}", dot_pn.display());
            } else {
                println!("Nothing to clean under `{}`.", app_dir.display());
            }
            Ok(())
        }
        "bench" => {
            let with_aot = std::env::args().any(|a| a == "--with-aot-build");
            let sustained = std::env::args().any(|a| a == "--sustained");
            let sustained_secs = std::env::args()
                .collect::<Vec<_>>()
                .windows(2)
                .find_map(|w| {
                    (w[0] == "--sustained-secs")
                        .then(|| w[1].parse::<u64>().ok())
                        .flatten()
                })
                .unwrap_or(60);
            if sustained {
                scanner::run_sustained_benchmark(&app_dir, sustained_secs, json_flag)
            } else {
                scanner::run_benchmark(&app_dir, json_flag, with_aot)
            }
        }
        "migrate" => {
            let apply = std::env::args().any(|a| a == "--apply");
            let yes = std::env::args().any(|a| a == "--yes");
            let revert = std::env::args().any(|a| a == "--revert");
            let force = std::env::args().any(|a| a == "--force");
            scanner::run_migration_assistant(&app_dir, apply, yes, revert, force, json_flag)
        }
        "routes" => {
            let manifest = scan_app_dir(&app_dir.join("app")).map_err(|e| e.to_string())?;
            println!("PingNative Routes ({}):", app_dir.display());
            for entry in manifest.routes {
                println!(
                    "  {:<16} -> {} (layouts: {})",
                    entry.route_path,
                    entry.page_file.display(),
                    entry.layout_files.len()
                );
            }
            Ok(())
        }
        "compile" => {
            let count = emit_app_from_dir(&app_dir, &out_dir, CompileTarget::current_host())?;
            println!("Compiled {count} route(s) -> {}", out_dir.display());
            Ok(())
        }
        "dev" => {
            let requested = args.get(1).map(String::as_str).unwrap_or("desktop");
            let target = if requested == "desktop" {
                match CompileTarget::current_host() {
                    CompileTarget::Windows => "windows",
                    CompileTarget::MacOS => "macos",
                    _ => "linux",
                }
            } else {
                requested
            };
            match target {
                "windows" => {
                    #[cfg(target_os = "windows")]
                    {
                        let cfg = load_app_config(&app_dir);
                        term_log::set_terminal_title(&format!("{} • Windows", cfg.app_name));
                        prepare_desktop_dev_env(&app_dir, &out_dir, &cfg);
                        let loaded_fonts = sync_desktop_fonts(&app_dir, &cfg);
                        if let Some(fam) = loaded_fonts.family_name.as_deref() {
                            println!(
                                "Loaded custom native font `{fam}` ({} file(s))",
                                loaded_fonts.files.len()
                            );
                        }
                        let manifest =
                            scan_app_dir(&app_dir.join("app")).map_err(|e| e.to_string())?;
                        let _api_server = ensure_local_api_server_for_desktop_preview(&app_dir);
                        let shell = DesktopShellApp::from_app_dir(app_dir.clone(), &manifest)?;
                        let title = format!("{} (Desktop)", cfg.app_name);
                        println!(
                            "Launching native Win32 preview ({} routes discovered)...",
                            manifest.routes.len()
                        );
                        pingnative_renderer::win32_preview::run_window(&title, shell, 960, 680);
                        Ok(())
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        Err("Windows native preview requires a Windows host.".into())
                    }
                }
                "macos" => {
                    #[cfg(target_os = "macos")]
                    {
                        let cfg = load_app_config(&app_dir);
                        term_log::set_terminal_title(&format!("{} • macOS", cfg.app_name));
                        prepare_desktop_dev_env(&app_dir, &out_dir, &cfg);
                        let loaded_fonts = sync_desktop_fonts(&app_dir, &cfg);
                        if let Some(fam) = loaded_fonts.family_name.as_deref() {
                            println!(
                                "Loaded custom native font `{fam}` ({} file(s))",
                                loaded_fonts.files.len()
                            );
                        }
                        let manifest =
                            scan_app_dir(&app_dir.join("app")).map_err(|e| e.to_string())?;
                        let _api_server = ensure_local_api_server_for_desktop_preview(&app_dir);
                        let shell = DesktopShellApp::from_app_dir(app_dir.clone(), &manifest)?;
                        let title = format!("{} (macOS)", cfg.app_name);
                        println!(
                            "Launching native macOS AppKit preview ({} routes discovered)...",
                            manifest.routes.len()
                        );
                        pingnative_renderer::macos_preview::run_window(&title, shell, 960, 680);
                        Ok(())
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        Err("macOS native preview requires a macOS host with Xcode Command Line Tools.".into())
                    }
                }
                "linux" => {
                    #[cfg(target_os = "linux")]
                    {
                        let cfg = load_app_config(&app_dir);
                        term_log::set_terminal_title(&format!("{} • Linux", cfg.app_name));
                        prepare_desktop_dev_env(&app_dir, &out_dir, &cfg);
                        let loaded_fonts = sync_desktop_fonts(&app_dir, &cfg);
                        if let Some(fam) = loaded_fonts.family_name.as_deref() {
                            println!(
                                "Loaded custom native font `{fam}` ({} file(s))",
                                loaded_fonts.files.len()
                            );
                        }
                        let manifest =
                            scan_app_dir(&app_dir.join("app")).map_err(|e| e.to_string())?;
                        let _api_server = ensure_local_api_server_for_desktop_preview(&app_dir);
                        let shell = DesktopShellApp::from_app_dir_for_target(
                            app_dir.clone(),
                            &manifest,
                            CompileTarget::Linux,
                        )?;
                        let title = format!("{} (Linux)", cfg.app_name);
                        println!(
                            "Launching native Linux X11/Wayland/Cairo preview ({} routes discovered)...",
                            manifest.routes.len()
                        );
                        pingnative_renderer::linux_preview::run_window(&title, shell, 960, 680);
                        Ok(())
                    }
                    #[cfg(not(target_os = "linux"))]
                    {
                        Err("Linux native preview requires a Linux host or Ubuntu CI runner with X11/Wayland/Cairo.".into())
                    }
                }
                "android" => {
                    let cfg = load_app_config(&app_dir);
                    term_log::set_terminal_title(&format!("{} • Android", cfg.app_name));
                    let _api_server = ensure_local_api_server_for_desktop_preview(&app_dir);
                    let apk = build_android_apk(
                        &app_dir,
                        &out_dir,
                        &cfg,
                        abi_flag.as_deref(),
                        false,
                        false,
                    )?;
                    println!("Starting live UI server...");
                    let _ = io::stdout().flush();
                    let live_port = start_android_live_server(app_dir.clone())?;
                    println!("Live UI server listening on 127.0.0.1:{live_port}");
                    let _ = io::stdout().flush();
                    install_and_launch_android_apk(
                        &apk,
                        device_flag.as_deref(),
                        &cfg.app_name,
                        &cfg.package_name,
                        Some(live_port),
                    )?;
                    Ok(())
                }
                "ios" => {
                    let cfg = load_app_config(&app_dir);
                    term_log::set_terminal_title(&format!("{} • iOS", cfg.app_name));
                    let _ = emit_app_from_dir(&app_dir, &out_dir, CompileTarget::Ios)?;
                    sync_ios_config(&app_dir, &cfg)?;
                    run_ios_dev_watcher(&app_dir, &out_dir)?;
                    Ok(())
                }
                other => Err(format!(
                    "Use `@pingnative/cli` for `{other}` or pass `desktop` / `android` / `ios` to the native Rust binary"
                )),
            }
        }
        "build" => {
            let requested = args.get(1).map(String::as_str).unwrap_or("desktop");
            let target = if requested == "desktop" {
                match CompileTarget::current_host() {
                    CompileTarget::Windows => "windows",
                    CompileTarget::MacOS => "macos",
                    _ => "linux",
                }
            } else {
                requested
            };
            let cfg = load_app_config(&app_dir);
            let target_label = match target {
                "android" => "Android",
                "ios" => "iOS",
                "macos" => "macOS",
                "windows" => "Windows",
                "linux" => "Linux",
                other => other,
            };
            term_log::set_terminal_title(&format!("{} • Build ({target_label})", cfg.app_name));
            match target {
                "android" => {
                    let _ = build_android_apk(
                        &app_dir,
                        &out_dir,
                        &cfg,
                        abi_flag.as_deref(),
                        aab_flag,
                        release_flag,
                    )?;
                    Ok(())
                }
                "windows" => {
                    if !cfg!(target_os = "windows") {
                        return Err(
                            "Building standalone Windows `.exe` bundles currently requires a Windows host."
                                .into(),
                        );
                    }
                    let _ = emit_app_from_dir(&app_dir, &out_dir, CompileTarget::Windows)?;
                    let windows_dir = app_dir.join(".pingnative").join("windows");
                    sync_windows_icon(&app_dir, &windows_dir, &out_dir, &cfg)?;
                    let mut cargo = Command::new("cargo");
                    cargo
                        .arg("build")
                        .arg("--release")
                        .arg("--bin")
                        .arg("pingnative_desktop")
                        .current_dir(&out_dir)
                        .env("PINGNATIVE_APP_NAME", &cfg.app_name)
                        .env("PINGNATIVE_PACKAGE_NAME", &cfg.package_name)
                        .env("PINGNATIVE_BUNDLE_ID", &cfg.bundle_id);
                    if let Some(fam) = cfg
                        .fonts_family
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        cargo.env("PINGNATIVE_FONT_FAMILY", fam);
                    }
                    println!(
                        "Building native crate `{}` for `windows`...",
                        out_dir.display()
                    );
                    let status = cargo.status().map_err(|e| e.to_string())?;
                    if !status.success() {
                        return Err(format!(
                            "cargo build exited with status {status} (ensure MSVC toolchain is installed)"
                        ));
                    }
                    let bin_src = out_dir
                        .join("target")
                        .join("release")
                        .join("pingnative_desktop.exe");
                    if bin_src.is_file() {
                        let base_name = sanitize_slug(&cfg.app_name, "pingnative");
                        fs::create_dir_all(&windows_dir).map_err(|e| e.to_string())?;
                        let exe_dst = windows_dir.join(format!("{base_name}.exe"));
                        fs::copy(&bin_src, &exe_dst).map_err(|e| e.to_string())?;
                        bundle_desktop_assets(&app_dir, &windows_dir, &cfg)?;

                        // Mirror to `.pingnative/desktop/` for backward compatibility with older scripts.
                        let desktop_dir = app_dir.join(".pingnative").join("desktop");
                        fs::create_dir_all(&desktop_dir).map_err(|e| e.to_string())?;
                        let desktop_exe = desktop_dir.join(format!("{base_name}.exe"));
                        fs::copy(&bin_src, &desktop_exe).map_err(|e| e.to_string())?;
                        let _ = fs::copy(windows_dir.join("app.ico"), desktop_dir.join("app.ico"));
                        let _ = fs::copy(
                            windows_dir.join("app-icon.png"),
                            desktop_dir.join("app-icon.png"),
                        );
                        bundle_desktop_assets(&app_dir, &desktop_dir, &cfg)?;

                        let size = fs::metadata(&exe_dst).map(|m| m.len()).unwrap_or(0);
                        println!(
                            "Built standalone Windows EXE -> {} ({size} bytes)",
                            exe_dst.display()
                        );
                    }
                    Ok(())
                }
                "macos" => {
                    build_macos_app(
                        &app_dir,
                        &out_dir,
                        &cfg,
                        arch_flag.as_deref(),
                        dmg_flag,
                        sign_flag.as_deref(),
                        notarize_flag,
                    )?;
                    Ok(())
                }
                "linux" => {
                    build_linux_app(
                        &app_dir,
                        &out_dir,
                        &cfg,
                        arch_flag.as_deref(),
                        release_flag,
                        deb_flag,
                        appimage_flag,
                        rpm_flag,
                    )?;
                    Ok(())
                }
                "ios" => {
                    build_ios_app(
                        &app_dir,
                        &out_dir,
                        &cfg,
                        arch_flag.as_deref(),
                        release_flag,
                        ipa_flag,
                    )?;
                    Ok(())
                }
                other => Err(format!("Unknown native build target `{other}`")),
            }
        }
        other => Err(format!("Unknown command `{other}`")),
    }
}

fn android_target_spec(abi: &str) -> Result<(&'static str, &'static str, &'static str), String> {
    match abi {
        "arm64-v8a" => Ok((
            "aarch64-linux-android",
            "arm64-v8a",
            "aarch64-linux-android24-clang",
        )),
        "x86_64" => Ok((
            "x86_64-linux-android",
            "x86_64",
            "x86_64-linux-android24-clang",
        )),
        "armeabi-v7a" => Ok((
            "armv7-linux-androideabi",
            "armeabi-v7a",
            "armv7a-linux-androideabi24-clang",
        )),
        other => Err(format!(
            "Unsupported Android ABI `{other}` (supported: arm64-v8a, x86_64, armeabi-v7a)"
        )),
    }
}

fn build_android_apk(
    app_dir: &Path,
    out_dir: &Path,
    cfg: &AppConfig,
    abi_override: Option<&str>,
    build_aab: bool,
    release: bool,
) -> Result<Option<PathBuf>, String> {
    let _ = emit_app_from_dir(app_dir, out_dir, CompileTarget::Android)?;

    let android_out = app_dir.join(".pingnative").join("android");
    let template_dir = resolve_template_dir(app_dir, "android");
    if template_dir.is_dir() {
        copy_dir_recursive(&template_dir, &android_out).map_err(|e| e.to_string())?;
        println!("Synced Android host project -> {}", android_out.display());
    }

    let installed_targets = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let is_target_installed = |triple: &str| installed_targets.lines().any(|l| l.trim() == triple);

    let explicit_abis = abi_override.is_some() || cfg.android_abis_configured;
    let requested_abis: Vec<String> = if let Some(raw) = abi_override {
        raw.split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect()
    } else {
        cfg.android_abis.clone()
    };
    if requested_abis.is_empty() {
        return Err("No Android ABIs specified (pass `--abi arm64-v8a,x86_64`).".into());
    }

    let mut targets_to_build = Vec::new();
    for abi in &requested_abis {
        let spec = android_target_spec(abi)?;
        if is_target_installed(spec.0) {
            targets_to_build.push(spec);
        } else if explicit_abis {
            return Err(format!(
                "Android Rust target `{}` for ABI `{abi}` is not installed (run `rustup target add {}`).",
                spec.0, spec.0
            ));
        }
    }
    if targets_to_build.is_empty() {
        return Err(
            "No installed Android Rust targets found (run `rustup target add aarch64-linux-android x86_64-linux-android`)."
                .into(),
        );
    }

    let selected_abis: Vec<String> = targets_to_build
        .iter()
        .map(|(_, abi, _)| (*abi).to_string())
        .collect();
    apply_android_config(app_dir, &android_out, cfg, &selected_abis)?;
    let public_src = app_dir.join("public");
    if public_src.is_dir() {
        let assets_public = android_out
            .join("app")
            .join("src")
            .join("main")
            .join("assets")
            .join("public");
        copy_dir_recursive(&public_src, &assets_public).map_err(|e| e.to_string())?;
    }

    let jni_root = android_out
        .join("app")
        .join("src")
        .join("main")
        .join("jniLibs");
    for known_abi in ["arm64-v8a", "x86_64", "armeabi-v7a"] {
        if !selected_abis.iter().any(|a| a == known_abi) {
            let stale_dir = jni_root.join(known_abi);
            if stale_dir.is_dir() {
                let _ = fs::remove_dir_all(stale_dir);
            }
        }
    }

    for (rust_triple, jni_abi, clang_prefix) in targets_to_build {
        let mut cargo = Command::new("cargo");
        cargo
            .arg("build")
            .arg("--lib")
            .arg("--release")
            .arg("--target")
            .arg(rust_triple)
            .current_dir(out_dir);
        if let Some(clang_linker) = find_android_ndk_clang_for(clang_prefix) {
            println!(
                "Using Android NDK linker ({jni_abi}): {}",
                clang_linker.display()
            );
            let env_upper = rust_triple.replace('-', "_").to_ascii_uppercase();
            cargo.env(format!("CARGO_TARGET_{env_upper}_LINKER"), &clang_linker);
            cargo.env(
                format!("CC_{}", rust_triple.replace('-', "_")),
                &clang_linker,
            );
        } else if rust_triple == "aarch64-linux-android" {
            term_log::log_warn(
                "Warning: Android NDK not detected (set ANDROID_NDK_HOME or install NDK via Android Studio).",
            );
        }
        let env_upper = rust_triple.replace('-', "_").to_ascii_uppercase();
        cargo.env(
            format!("CARGO_TARGET_{env_upper}_RUSTFLAGS"),
            "-C link-arg=-Wl,-soname,libpingnative_app_aot.so",
        );
        println!(
            "Building native crate `{}` for `{rust_triple}` ({jni_abi})...",
            out_dir.display()
        );
        let status = cargo.status().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!(
                "cargo build exited with status {status} (ensure `rustup target add {rust_triple}` and NDK are installed)"
            ));
        }

        let so_src = out_dir
            .join("target")
            .join(rust_triple)
            .join("release")
            .join("libpingnative_app_aot.so");
        let jni_dir = android_out
            .join("app")
            .join("src")
            .join("main")
            .join("jniLibs")
            .join(jni_abi);
        fs::create_dir_all(&jni_dir).map_err(|e| e.to_string())?;
        let so_dst = jni_dir.join("libpingnative_app_aot.so");
        fs::copy(&so_src, &so_dst).map_err(|e| e.to_string())?;
        println!("Copied native library -> {}", so_dst.display());
    }

    if let Some(sdk_dir) = find_android_sdk() {
        let escaped = sdk_dir
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace(':', "\\:");
        let _ = fs::write(
            android_out.join("local.properties"),
            format!("sdk.dir={escaped}\n"),
        );
    }

    if let Some(gradle_bin) = find_gradle_bin(&android_out) {
        println!("Running Gradle via {}...", gradle_bin.display());
        let _ = io::stdout().flush();
        let variant = if release { "Release" } else { "Debug" };
        let apk_task = format!("assemble{variant}");
        let mut gradle_args = vec![apk_task.as_str()];
        let bundle_task = format!("bundle{variant}");
        if build_aab {
            gradle_args.push(bundle_task.as_str());
        }
        gradle_args.push("--console=plain");

        let mut cmd = Command::new(&gradle_bin);
        cmd.args(&gradle_args)
            .stdin(Stdio::null())
            .current_dir(&android_out);
        if env::var_os("JAVA_HOME").is_none() {
            if let Some(java_home) = find_java_home() {
                println!("Using Android Studio JBR: {}", java_home.display());
                cmd.env("JAVA_HOME", java_home);
            }
        }
        if env::var_os("ANDROID_HOME").is_none() {
            if let Some(sdk_dir) = find_android_sdk() {
                cmd.env("ANDROID_HOME", sdk_dir);
            }
        }
        let g_status = cmd.status().map_err(|e| e.to_string())?;
        if !g_status.success() {
            return Err(format!(
                "gradle {} exited with status {g_status}",
                gradle_args.join(" ")
            ));
        }
        let variant_dir = if release { "release" } else { "debug" };
        let apk_name = if release {
            "app-release-unsigned.apk"
        } else {
            "app-debug.apk"
        };
        let apk_dir = android_out
            .join("app")
            .join("build")
            .join("outputs")
            .join("apk")
            .join(variant_dir);
        let apk = if release && apk_dir.join("app-release.apk").is_file() {
            apk_dir.join("app-release.apk")
        } else {
            apk_dir.join(apk_name)
        };
        println!(
            "Built Android APK ({}) -> {}",
            selected_abis.join(", "),
            apk.display()
        );
        if build_aab {
            let aab = android_out
                .join("app")
                .join("build")
                .join("outputs")
                .join("bundle")
                .join(variant_dir)
                .join(format!("app-{variant_dir}.aab"));
            println!("Built Android AAB -> {}", aab.display());
        }
        Ok(Some(apk))
    } else {
        println!(
            "Android Gradle project is ready at `{}`.\nGradle CLI was not found on PATH or in `~/.gradle/wrapper/dists`.\nOpen `{}` in Android Studio (Build -> Build APK(s)) and click Run.",
            android_out.display(),
            android_out.display()
        );
        Ok(None)
    }
}

#[derive(Debug, Clone)]
struct AndroidDeviceInfo {
    serial: String,
    state: String,
    model: String,
    android_version: String,
    abi: String,
}

fn adb_command(adb: &Path, adb_port: Option<u16>) -> Command {
    let mut cmd = Command::new(adb);
    if let Some(p) = adb_port {
        cmd.arg("-P").arg(p.to_string());
    }
    cmd
}

struct AdbDaemonGuard(Option<std::process::Child>);

impl Drop for AdbDaemonGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn run_cmd_with_timeout(mut cmd: Command, timeout: Duration) -> Option<std::process::ExitStatus> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                thread::sleep(Duration::from_millis(100));
            }
            Err(_) => return None,
        }
    }
}

fn run_cmd_output_with_timeout(
    mut cmd: Command,
    timeout: Duration,
) -> Option<std::process::Output> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().ok(),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                thread::sleep(Duration::from_millis(80));
            }
            Err(_) => return None,
        }
    }
}

fn adb_daemon_responds(adb: &Path, port: Option<u16>) -> bool {
    let mut cmd = adb_command(adb, port);
    cmd.arg("devices");
    run_cmd_output_with_timeout(cmd, Duration::from_secs(3))
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn pick_free_port() -> Option<u16> {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
}

fn ensure_adb_port(adb: &Path) -> Result<(Option<u16>, AdbDaemonGuard), String> {
    let env_port = env::var("ANDROID_ADB_SERVER_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok());
    if let Some(p) = env_port {
        if let Ok(addr) = format!("127.0.0.1:{p}").parse() {
            if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
                && adb_daemon_responds(adb, Some(p))
            {
                return Ok((Some(p), AdbDaemonGuard(None)));
            }
        }
    }

    if let Ok(addr_5037) = "127.0.0.1:5037".parse() {
        if std::net::TcpStream::connect_timeout(&addr_5037, Duration::from_millis(300)).is_ok()
            && adb_daemon_responds(adb, None)
        {
            return Ok((None, AdbDaemonGuard(None)));
        }
    }

    let ok_5037 = run_cmd_with_timeout(
        {
            let mut c = adb_command(adb, None);
            c.arg("start-server");
            c
        },
        Duration::from_secs(7),
    )
    .map(|s| s.success())
    .unwrap_or(false);
    if ok_5037 && adb_daemon_responds(adb, None) {
        return Ok((None, AdbDaemonGuard(None)));
    }

    // Port 5037 may be blocked by Hyper-V/WinNAT or a wedged adb daemon; try clean fallback ports.
    for port in [5038u16, 5039u16].into_iter().chain(pick_free_port()) {
        if let Ok(addr) = format!("127.0.0.1:{port}").parse() {
            if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
                && adb_daemon_responds(adb, Some(port))
            {
                return Ok((Some(port), AdbDaemonGuard(None)));
            }
        }

        term_log::log_warn(&format!(
            "Default ADB daemon (tcp:5037) unavailable via `{}`; trying ADB port {port}...",
            adb.display()
        ));
        let _ = io::stderr().flush();
        let ok_port = run_cmd_with_timeout(
            {
                let mut c = adb_command(adb, Some(port));
                c.arg("start-server");
                c
            },
            Duration::from_secs(6),
        )
        .map(|s| s.success())
        .unwrap_or(false);
        if ok_port && adb_daemon_responds(adb, Some(port)) {
            return Ok((Some(port), AdbDaemonGuard(None)));
        }

        eprintln!("Trying direct `adb -P {port} nodaemon server`...");
        let _ = io::stderr().flush();
        if let Ok(child) = adb_command(adb, Some(port))
            .args(["nodaemon", "server"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            let mut guard = AdbDaemonGuard(Some(child));
            for _ in 0..15 {
                thread::sleep(Duration::from_millis(200));
                if let Ok(addr) = format!("127.0.0.1:{port}").parse() {
                    if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200))
                        .is_ok()
                        && adb_daemon_responds(adb, Some(port))
                    {
                        return Ok((Some(port), guard));
                    }
                }
                if let Some(ch) = guard.0.as_mut() {
                    if ch.try_wait().ok().flatten().is_some() {
                        break;
                    }
                }
            }
        }
    }

    Err(format!(
        "ADB daemon could not start via `{}`. Run `taskkill /F /IM adb.exe` and restart your Android emulator, then try again.",
        adb.display()
    ))
}

fn query_adb_devices(adb: &Path, adb_port: Option<u16>) -> Vec<AndroidDeviceInfo> {
    let mut cmd = adb_command(adb, adb_port);
    cmd.args(["devices", "-l"]);
    let Some(out) = run_cmd_output_with_timeout(cmd, Duration::from_secs(5)) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut devices = Vec::new();
    for line in text.lines().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let Some(state) = parts.next() else {
            continue;
        };
        let mut model = String::new();
        for tok in parts {
            if let Some(m) = tok.strip_prefix("model:") {
                model = m.replace('_', " ");
            }
        }
        let (android_version, abi) = if state == "device" {
            let ver = adb_prop(adb, adb_port, serial, "ro.build.version.release");
            let abi = adb_prop(adb, adb_port, serial, "ro.product.cpu.abi");
            if model.is_empty() {
                model = adb_prop(adb, adb_port, serial, "ro.product.model");
            }
            (ver, abi)
        } else {
            (String::new(), String::new())
        };
        devices.push(AndroidDeviceInfo {
            serial: serial.to_string(),
            state: state.to_string(),
            model: if model.is_empty() {
                "Android Device".to_string()
            } else {
                model
            },
            android_version,
            abi,
        });
    }
    devices
}

fn adb_prop(adb: &Path, adb_port: Option<u16>, serial: &str, prop: &str) -> String {
    adb_command(adb, adb_port)
        .args(["-s", serial, "shell", "getprop", prop])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn list_avds() -> Vec<String> {
    let Some(sdk) = find_android_sdk() else {
        return Vec::new();
    };
    let emu = sdk.join("emulator").join(if cfg!(target_os = "windows") {
        "emulator.exe"
    } else {
        "emulator"
    });
    if !emu.is_file() {
        return Vec::new();
    }
    Command::new(emu)
        .arg("-list-avds")
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn sanitize_slug(raw: &str, fallback: &str) -> String {
    let slug: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = slug.trim_matches('-').to_ascii_lowercase();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed
    }
}

fn macos_bundle_base_name(app_name: &str) -> String {
    let cleaned: String = app_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if cleaned.is_empty() {
        "PingNative".to_string()
    } else {
        cleaned
    }
}

fn prepare_desktop_dev_env(app_dir: &Path, out_dir: &Path, cfg: &AppConfig) {
    env::set_var("PINGNATIVE_ASSET_ROOT", app_dir);
    env::set_var("PINGNATIVE_BUNDLE_ID", &cfg.bundle_id);
    if let Some(dir) = pingnative_runtime::default_app_storage_dir(&cfg.package_name) {
        env::set_var("PINGNATIVE_STORAGE_DIR", dir);
    }
    if let Ok(icon_path) = sync_desktop_runtime_icon(app_dir, out_dir, cfg) {
        env::set_var("PINGNATIVE_APP_ICON", icon_path);
    }
}

fn bundle_desktop_assets(app_dir: &Path, target_dir: &Path, cfg: &AppConfig) -> Result<(), String> {
    let public_src = app_dir.join("public");
    if public_src.is_dir() {
        copy_dir_recursive(&public_src, &target_dir.join("public")).map_err(|e| e.to_string())?;
    }
    let loaded_fonts = sync_desktop_fonts(app_dir, cfg);
    if !loaded_fonts.files.is_empty() {
        let fonts_dst = target_dir.join("fonts");
        fs::create_dir_all(&fonts_dst).map_err(|e| e.to_string())?;
        for fp in &loaded_fonts.files {
            if let Some(fname) = fp.file_name() {
                let _ = fs::copy(fp, fonts_dst.join(fname));
            }
        }
    }
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn build_macos_info_plist(cfg: &AppConfig, exe_name: &str) -> String {
    let mut keys: Vec<(&'static str, &'static str)> = vec![
        ("NSCameraUsageDescription", "Allow camera access"),
        ("NSMicrophoneUsageDescription", "Allow microphone access"),
        (
            "NSLocationUsageDescription",
            "Allow location access for nearby services",
        ),
        (
            "NSLocationWhenInUseUsageDescription",
            "Allow location access for nearby services",
        ),
        (
            "NSBluetoothAlwaysUsageDescription",
            "Allow Bluetooth device connections",
        ),
        ("NSContactsUsageDescription", "Allow contacts access"),
        (
            "NSPhotoLibraryUsageDescription",
            "Allow photo library access",
        ),
    ];
    for p in &cfg.native_permissions {
        let entry = match p.as_str() {
            "calendar" => ("NSCalendarsUsageDescription", "Allow calendar access"),
            _ => continue,
        };
        if !keys.iter().any(|(k, _)| *k == entry.0) {
            keys.push(entry);
        }
    }
    let mut extra_plist = String::new();
    for (key, desc) in keys {
        extra_plist.push_str(&format!(
            "    <key>{key}</key>\n    <string>{desc}</string>\n"
        ));
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>{display_name}</string>
    <key>CFBundleExecutable</key>
    <string>{exe_name}</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>{bundle_id}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>{display_name}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>{short_ver}</string>
    <key>CFBundleVersion</key>
    <string>{build_ver}</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
{extra_plist}</dict>
</plist>
"#,
        display_name = xml_escape(&cfg.app_name),
        exe_name = xml_escape(exe_name),
        bundle_id = xml_escape(&cfg.bundle_id),
        short_ver = xml_escape(&cfg.version),
        build_ver = cfg.version_code,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_macos_app(
    app_dir: &Path,
    out_dir: &Path,
    cfg: &AppConfig,
    arch_flag: Option<&str>,
    build_dmg: bool,
    sign_identity: Option<&str>,
    notarize: bool,
) -> Result<PathBuf, String> {
    if !cfg!(target_os = "macos") {
        return Err(
            "Building macOS `.app` and `.dmg` bundles requires a macOS host with Xcode Command Line Tools."
                .into(),
        );
    }
    let clang_ok = Command::new("xcrun")
        .args(["--find", "clang"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !clang_ok {
        return Err(
            "Xcode Command Line Tools (`xcrun clang`) not found. Install via `xcode-select --install`."
                .into(),
        );
    }

    let host_triple = if cfg!(target_arch = "aarch64") {
        "aarch64-apple-darwin"
    } else {
        "x86_64-apple-darwin"
    };
    let triples: Vec<&str> = match arch_flag {
        None => vec![host_triple],
        Some("arm64" | "aarch64") => vec!["aarch64-apple-darwin"],
        Some("x86_64" | "intel") => vec!["x86_64-apple-darwin"],
        Some("universal") => vec!["aarch64-apple-darwin", "x86_64-apple-darwin"],
        Some(other) => {
            return Err(format!(
                "Unsupported macOS arch `{other}` (use `arm64`, `x86_64`, or `universal`)"
            ))
        }
    };

    let _ = emit_app_from_dir(app_dir, out_dir, CompileTarget::MacOS)?;

    let mut built_bins = Vec::new();
    for triple in &triples {
        let mut cargo = Command::new("cargo");
        cargo
            .arg("build")
            .arg("--release")
            .arg("--bin")
            .arg("pingnative_desktop")
            .arg("--target")
            .arg(triple)
            .current_dir(out_dir)
            .env("PINGNATIVE_APP_NAME", &cfg.app_name)
            .env("PINGNATIVE_PACKAGE_NAME", &cfg.package_name)
            .env("PINGNATIVE_BUNDLE_ID", &cfg.bundle_id);
        if let Some(fam) = cfg
            .fonts_family
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            cargo.env("PINGNATIVE_FONT_FAMILY", fam);
        }
        println!(
            "Building native macOS binary `{}` ({triple})...",
            out_dir.display()
        );
        let status = cargo.status().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!(
                "cargo build failed for `{triple}` (status {status}). If target is missing, run `rustup target add {triple}`."
            ));
        }
        let bin_path = out_dir
            .join("target")
            .join(triple)
            .join("release")
            .join("pingnative_desktop");
        if !bin_path.is_file() {
            return Err(format!(
                "Expected compiled macOS binary at `{}`",
                bin_path.display()
            ));
        }
        built_bins.push(bin_path);
    }

    let bundle_base = macos_bundle_base_name(&cfg.app_name);
    let macos_out_root = app_dir.join(".pingnative").join("macos");
    let app_bundle = macos_out_root.join(format!("{bundle_base}.app"));
    let _ = fs::remove_dir_all(&app_bundle);
    let contents_dir = app_bundle.join("Contents");
    let macos_bin_dir = contents_dir.join("MacOS");
    let resources_dir = contents_dir.join("Resources");
    fs::create_dir_all(&macos_bin_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&resources_dir).map_err(|e| e.to_string())?;

    let exe_dst = macos_bin_dir.join(&bundle_base);
    if built_bins.len() == 1 {
        fs::copy(&built_bins[0], &exe_dst).map_err(|e| e.to_string())?;
    } else {
        let mut lipo = Command::new("lipo");
        lipo.arg("-create");
        for bin in &built_bins {
            lipo.arg(bin);
        }
        lipo.arg("-output").arg(&exe_dst);
        let lipo_status = lipo.status().map_err(|e| e.to_string())?;
        if !lipo_status.success() {
            return Err(format!(
                "lipo failed combining universal binary ({lipo_status})"
            ));
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&exe_dst)
            .map_err(|e| e.to_string())?
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&exe_dst, perms).map_err(|e| e.to_string())?;
    }

    let plist = build_macos_info_plist(cfg, &bundle_base);
    fs::write(contents_dir.join("Info.plist"), plist).map_err(|e| e.to_string())?;

    bundle_desktop_assets(app_dir, &resources_dir, cfg)?;
    let _ = sync_macos_icns(app_dir, &resources_dir, cfg)?;
    let _ = sync_desktop_runtime_icon(app_dir, &resources_dir, cfg)?;

    let resolved_sign = sign_identity
        .map(str::to_string)
        .or_else(|| env::var("PINGNATIVE_MACOS_SIGN_IDENTITY").ok())
        .filter(|s| !s.trim().is_empty());

    if let Some(identity) = resolved_sign.as_deref() {
        let sign_status = Command::new("codesign")
            .args([
                "--force",
                "--deep",
                "--options",
                "runtime",
                "--sign",
                identity,
            ])
            .arg(&app_bundle)
            .status()
            .map_err(|e| e.to_string())?;
        if !sign_status.success() {
            return Err(format!(
                "codesign failed with status {sign_status} for identity `{identity}`"
            ));
        }
        println!("Code-signed macOS bundle with `{identity}`.");
    } else {
        println!(
            "Bundled unsigned macOS .app (pass `--sign <identity>` or set `PINGNATIVE_MACOS_SIGN_IDENTITY` for Developer ID signing)."
        );
    }

    let bin_size = fs::metadata(&exe_dst).map(|m| m.len()).unwrap_or(0);
    println!(
        "Built standalone macOS .app -> {} (executable: {bin_size} bytes)",
        app_bundle.display()
    );

    let mut artifact_for_notary = app_bundle.clone();
    if build_dmg {
        let dmg_path = macos_out_root.join(format!("{bundle_base}.dmg"));
        let _ = fs::remove_file(&dmg_path);
        let dmg_staging = macos_out_root.join(".dmg_staging");
        let _ = fs::remove_dir_all(&dmg_staging);
        fs::create_dir_all(&dmg_staging).map_err(|e| e.to_string())?;
        copy_dir_recursive(&app_bundle, &dmg_staging.join(format!("{bundle_base}.app")))
            .map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink("/Applications", dmg_staging.join("Applications"));
        }
        let hdi_status = Command::new("hdiutil")
            .args(["create", "-volname", &cfg.app_name, "-srcfolder"])
            .arg(&dmg_staging)
            .args(["-ov", "-format", "UDZO"])
            .arg(&dmg_path)
            .status()
            .map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(&dmg_staging);
        if !hdi_status.success() {
            return Err(format!("hdiutil failed creating DMG (status {hdi_status})"));
        }
        let dmg_size = fs::metadata(&dmg_path).map(|m| m.len()).unwrap_or(0);
        println!(
            "Built macOS DMG installer -> {} ({dmg_size} bytes)",
            dmg_path.display()
        );
        artifact_for_notary = dmg_path;
    }

    if notarize {
        if resolved_sign.is_none() {
            return Err(
                "Notarization requires Developer ID code signing (`--sign <identity>` or `PINGNATIVE_MACOS_SIGN_IDENTITY`)."
                    .into(),
            );
        }
        if let Some(profile) = env::var("PINGNATIVE_NOTARY_PROFILE")
            .ok()
            .filter(|s| !s.trim().is_empty())
        {
            let status = Command::new("xcrun")
                .args(["notarytool", "submit"])
                .arg(&artifact_for_notary)
                .args(["--keychain-profile", &profile, "--wait"])
                .status()
                .map_err(|e| e.to_string())?;
            if !status.success() {
                return Err(format!("xcrun notarytool failed with status {status}"));
            }
            println!("Notarized artifact -> {}", artifact_for_notary.display());
        } else {
            return Err(
                "Notarization requires `PINGNATIVE_NOTARY_PROFILE` (configured via `xcrun notarytool store-credentials`)."
                    .into(),
            );
        }
    }

    Ok(app_bundle)
}

#[allow(clippy::too_many_arguments)]
fn build_linux_app(
    app_dir: &Path,
    out_dir: &Path,
    cfg: &AppConfig,
    arch_flag: Option<&str>,
    release: bool,
    build_deb: bool,
    build_appimage: bool,
    build_rpm: bool,
) -> Result<PathBuf, String> {
    let host_triple = if cfg!(target_arch = "aarch64") {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    let (rust_triple, deb_arch, rpm_arch) = match arch_flag {
        None => {
            if cfg!(target_arch = "aarch64") {
                (host_triple, "arm64", "aarch64")
            } else {
                (host_triple, "amd64", "x86_64")
            }
        }
        Some("x86_64" | "amd64") => ("x86_64-unknown-linux-gnu", "amd64", "x86_64"),
        Some("arm64" | "aarch64") => ("aarch64-unknown-linux-gnu", "arm64", "aarch64"),
        Some(other) => {
            return Err(format!(
                "Unsupported Linux arch `{other}` (use `x86_64` or `arm64`)"
            ))
        }
    };

    if !cfg!(target_os = "linux") {
        return Err(format!(
            "Building native Linux ELF binaries (`{rust_triple}`) currently requires a Linux host (or CI runner) with GCC/libc and `rustup target add {rust_triple}`."
        ));
    }

    let _ = emit_app_from_dir(app_dir, out_dir, CompileTarget::Linux)?;
    let mut cargo = Command::new("cargo");
    cargo.arg("build");
    if release {
        cargo.arg("--release");
    }
    cargo
        .arg("--bin")
        .arg("pingnative_desktop")
        .current_dir(out_dir)
        .env("PINGNATIVE_APP_NAME", &cfg.app_name)
        .env("PINGNATIVE_PACKAGE_NAME", &cfg.package_name)
        .env("PINGNATIVE_BUNDLE_ID", &cfg.bundle_id);
    if arch_flag.is_some() {
        cargo.arg("--target").arg(rust_triple);
    }
    if let Some(fam) = cfg
        .fonts_family
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cargo.env("PINGNATIVE_FONT_FAMILY", fam);
    }
    println!(
        "Building native Linux binary `{}` ({rust_triple})...",
        out_dir.display()
    );
    let status = cargo.status().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!(
            "cargo build exited with status {status} for `{rust_triple}`"
        ));
    }

    let profile = if release { "release" } else { "debug" };
    let bin_src = if arch_flag.is_some() {
        out_dir
            .join("target")
            .join(rust_triple)
            .join(profile)
            .join("pingnative_desktop")
    } else {
        out_dir
            .join("target")
            .join(profile)
            .join("pingnative_desktop")
    };
    if !bin_src.is_file() {
        return Err(format!(
            "Expected compiled Linux binary at `{}`",
            bin_src.display()
        ));
    }

    let linux_dir = app_dir.join(".pingnative").join("linux");
    fs::create_dir_all(&linux_dir).map_err(|e| e.to_string())?;
    let slug = sanitize_slug(&cfg.app_name, "pingnative");
    let exe_dst = linux_dir.join(&slug);
    fs::copy(&bin_src, &exe_dst).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&exe_dst)
            .map_err(|e| e.to_string())?
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&exe_dst, perms).map_err(|e| e.to_string())?;
    }

    bundle_desktop_assets(app_dir, &linux_dir, cfg)?;
    let _ = sync_desktop_runtime_icon(app_dir, &linux_dir, cfg)?;
    let icon_png = render_linux_icon_png(app_dir, cfg)?;
    fs::write(linux_dir.join(format!("{slug}.png")), &icon_png).map_err(|e| e.to_string())?;
    let desktop_entry = linux_pkg::linux_desktop_entry(cfg, &slug, &slug);
    fs::write(linux_dir.join(format!("{slug}.desktop")), &desktop_entry)
        .map_err(|e| e.to_string())?;

    let bin_size = fs::metadata(&exe_dst).map(|m| m.len()).unwrap_or(0);
    println!(
        "Built standalone Linux binary -> {} ({bin_size} bytes)",
        exe_dst.display()
    );

    if build_deb {
        let deb_path = linux_dir.join(format!("{slug}_{}_{deb_arch}.deb", cfg.version));
        let bin_bytes = fs::read(&exe_dst).map_err(|e| e.to_string())?;
        linux_pkg::build_deb_package(
            &deb_path,
            cfg,
            &slug,
            deb_arch,
            &bin_bytes,
            &linux_dir,
            Some(&icon_png),
        )?;
        let sz = fs::metadata(&deb_path).map(|m| m.len()).unwrap_or(0);
        println!(
            "Built Debian package -> {} ({sz} bytes)",
            deb_path.display()
        );
    }

    if build_appimage {
        let appdir = linux_dir.join(format!("{slug}.AppDir"));
        let appimage_path = linux_dir.join(format!("{slug}-{}-{rpm_arch}.AppImage", cfg.version));
        let packed = linux_pkg::stage_appdir_and_maybe_pack(
            &appdir,
            &appimage_path,
            cfg,
            &slug,
            &exe_dst,
            &linux_dir,
            Some(&icon_png),
        )?;
        if packed {
            let sz = fs::metadata(&appimage_path).map(|m| m.len()).unwrap_or(0);
            println!(
                "Built Linux AppImage -> {} ({sz} bytes)",
                appimage_path.display()
            );
        } else {
            println!(
                "Staged Linux AppDir -> {} (install `appimagetool` to pack `.AppImage`)",
                appdir.display()
            );
        }
    }

    if build_rpm {
        let rpm_staging = linux_dir.join(".rpm_staging");
        let rpm_path = linux_dir.join(format!("{slug}-{}-1.{rpm_arch}.rpm", cfg.version));
        linux_pkg::build_rpm_with_rpmbuild(
            &rpm_staging,
            &rpm_path,
            cfg,
            &slug,
            rpm_arch,
            &exe_dst,
            &linux_dir,
        )?;
        let sz = fs::metadata(&rpm_path).map(|m| m.len()).unwrap_or(0);
        println!("Built RPM package -> {} ({sz} bytes)", rpm_path.display());
    }

    Ok(exe_dst)
}

fn query_ios_simulators() -> Vec<String> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    Command::new("xcrun")
        .args(["simctl", "list", "devices", "available"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(str::trim)
                .filter(|l| l.contains('(') && l.contains(')') && !l.starts_with("--"))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn list_devices() {
    let android_devices = find_adb_bin()
        .map(|adb| query_adb_devices(&adb, None))
        .unwrap_or_default();
    let avds = list_avds();
    let ios_sims = query_ios_simulators();

    let host_label = if cfg!(target_os = "macos") {
        ("macOS (macos)", "macos", "AppKit / CoreGraphics")
    } else if cfg!(target_os = "windows") {
        ("Windows (windows)", "windows", "Win32 PingEngine")
    } else {
        ("Linux (linux)", "linux", "X11 / Wayland / Cairo")
    };

    let total = 2 + android_devices.len() + ios_sims.len();
    println!(
        "Host Platform: {} ({})",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!("Found {total} available target device(s)/runtimes:");
    println!(
        "  {:<28} • {:<18} • {} • {}",
        host_label.0,
        host_label.1,
        std::env::consts::ARCH,
        host_label.2
    );
    println!(
        "  {:<28} • {:<18} • Next.js SSR • React DOM",
        "Web Browser (web)", "web"
    );
    for sim in &ios_sims {
        println!("  {:<28} • {:<18} • iOS Simulator", sim, "ios");
    }
    for dev in &android_devices {
        if dev.state == "device" {
            let os = if dev.android_version.is_empty() {
                "Android".to_string()
            } else {
                format!("Android {}", dev.android_version)
            };
            let abi = if dev.abi.is_empty() {
                "arm64-v8a".to_string()
            } else {
                dev.abi.clone()
            };
            println!(
                "  {:<28} • {:<18} • {} • {}",
                dev.model, dev.serial, os, abi
            );
        } else {
            println!(
                "  {:<28} • {:<18} • status: {}",
                dev.model, dev.serial, dev.state
            );
        }
    }

    if !avds.is_empty() {
        println!("\nAvailable Android Emulators (AVDs):");
        for avd in avds {
            println!("  {avd}");
        }
    }

    println!("\nSupported Build Targets on This Host:");
    println!("  web      • Next.js SSR / React DOM (always available)");
    println!("  android  • Multi-ABI APK/AAB (requires Android SDK/NDK + JDK)");
    if cfg!(target_os = "macos") {
        println!("  macos    • Native AppKit .app / .dmg (arm64, x86_64, universal)");
        println!("  ios      • Native UIKit staticlib / Xcode (requires iOS Rust targets + Xcode)");
    } else if cfg!(target_os = "windows") {
        println!("  windows  • Native Win32 .exe");
    }
    println!("  linux    • Planned (Wayland/X11 native host pending)");
}

fn install_and_launch_android_apk(
    apk: &Option<PathBuf>,
    requested_serial: Option<&str>,
    app_name: &str,
    package_name: &str,
    live_dev_port: Option<u16>,
) -> Result<(), String> {
    let Some(apk_path) = apk else {
        return Ok(());
    };
    let Some(adb) = find_adb_bin() else {
        println!(
            "APK ready at `{}` (adb not found to auto-install).",
            apk_path.display()
        );
        return Ok(());
    };

    println!("Connecting to ADB ({})...", adb.display());
    let _ = io::stdout().flush();
    let (adb_port, _adb_guard) = ensure_adb_port(&adb)?;

    println!(
        "Checking connected Android devices via {}...",
        adb.display()
    );
    let _ = io::stdout().flush();
    let mut all_devices = query_adb_devices(&adb, adb_port);
    if all_devices.is_empty() {
        // Freshly started ADB daemons may take ~1-2s to finish enumerating USB/emulator ports.
        for _ in 0..8 {
            thread::sleep(Duration::from_millis(300));
            all_devices = query_adb_devices(&adb, adb_port);
            if !all_devices.is_empty() {
                break;
            }
        }
    }
    if all_devices.is_empty() {
        // Probe active local Android Studio emulator ADB ports (emulator-5554 -> 5555, etc.).
        let mut connected_any = false;
        for emu_port in [5555u16, 5557, 5559, 5561] {
            if let Ok(addr) = format!("127.0.0.1:{emu_port}").parse() {
                if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok() {
                    let mut cmd = adb_command(&adb, adb_port);
                    cmd.args(["connect", &format!("127.0.0.1:{emu_port}")]);
                    let _ = run_cmd_output_with_timeout(cmd, Duration::from_secs(3));
                    connected_any = true;
                }
            }
        }
        if connected_any {
            for _ in 0..5 {
                thread::sleep(Duration::from_millis(300));
                all_devices = query_adb_devices(&adb, adb_port);
                if !all_devices.is_empty() {
                    break;
                }
            }
        }
    }
    if all_devices.iter().all(|d| d.state != "device")
        && all_devices
            .iter()
            .any(|d| matches!(d.state.as_str(), "authorizing" | "connecting" | "offline"))
    {
        println!("Waiting for Android device/emulator authorization...");
        let _ = io::stdout().flush();
        let mut tried_reconnect = false;
        for step in 0..50 {
            if !tried_reconnect && step == 4 && all_devices.iter().any(|d| d.state == "offline") {
                tried_reconnect = true;
                let _ = adb_command(&adb, adb_port)
                    .args(["reconnect", "offline"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            thread::sleep(Duration::from_millis(400));
            all_devices = query_adb_devices(&adb, adb_port);
            if all_devices.iter().any(|d| d.state == "device")
                || all_devices.iter().all(|d| d.state == "unauthorized")
            {
                break;
            }
        }
    }
    let online: Vec<&AndroidDeviceInfo> =
        all_devices.iter().filter(|d| d.state == "device").collect();

    if online.is_empty() {
        let details = if all_devices.is_empty() {
            "No devices or emulators reported by adb (start an Android emulator or enable USB debugging).".to_string()
        } else {
            let list: Vec<String> = all_devices
                .iter()
                .map(|d| format!("{} ({})", d.serial, d.state))
                .collect();
            format!("Detected devices not ready: {}", list.join(", "))
        };
        return Err(format!(
            "APK built at `{}`, but could not install: {details}",
            apk_path.display()
        ));
    }

    let selected = if let Some(req) = requested_serial {
        online
            .iter()
            .copied()
            .find(|d| d.serial == req)
            .ok_or_else(|| format!("Requested device `{req}` not found among online devices"))?
    } else if online.len() == 1 {
        online[0]
    } else {
        prompt_device_choice(&online)?
    };
    let serial = selected.serial.clone();

    println!(
        "Target device: {} ({}) • Android {} • {}",
        selected.model, serial, selected.android_version, selected.abi
    );

    // Stop any existing running instance cleanly before reinstalling the updated APK.
    let _ = run_cmd_output_with_timeout(
        {
            let mut c = adb_command(&adb, adb_port);
            c.args(["-s", &serial, "shell", "am", "force-stop", package_name]);
            c
        },
        Duration::from_secs(3),
    );

    println!("Reinstalling APK via {}...", adb.display());
    let _ = io::stdout().flush();
    let install_out = adb_command(&adb, adb_port)
        .args(["-s", &serial, "install", "--no-streaming", "-r", "-d", "-t"])
        .arg(apk_path)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let install_stdout = String::from_utf8_lossy(&install_out.stdout);
    let install_stderr = String::from_utf8_lossy(&install_out.stderr);
    if !install_stdout.trim().is_empty() {
        println!("{}", install_stdout.trim());
    }
    if !install_out.status.success() {
        if install_stderr.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE")
            || install_stdout.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE")
        {
            println!(
                "Signature mismatch detected; uninstalling `{package_name}` and reinstalling..."
            );
            let _ = io::stdout().flush();
            let _ = adb_command(&adb, adb_port)
                .args(["-s", &serial, "uninstall", package_name])
                .stdin(Stdio::null())
                .status();
            let retry_status = adb_command(&adb, adb_port)
                .args(["-s", &serial, "install", "--no-streaming", "-r", "-d", "-t"])
                .arg(apk_path)
                .stdin(Stdio::null())
                .status()
                .map_err(|e| e.to_string())?;
            if !retry_status.success() {
                return Err(format!("adb install exited with status {retry_status}"));
            }
        } else {
            if !install_stderr.trim().is_empty() {
                term_log::log_error(install_stderr.trim());
            }
            return Err(format!(
                "adb install exited with status {}",
                install_out.status
            ));
        }
    }

    if let Some(host_port) = live_dev_port {
        let rev_status = adb_command(&adb, adb_port)
            .args([
                "-s",
                &serial,
                "reverse",
                &format!("tcp:{ANDROID_DEV_PORT}"),
                &format!("tcp:{host_port}"),
            ])
            .status()
            .map_err(|e| e.to_string())?;
        if rev_status.success() {
            term_log::log_success(&format!(
                "Live UI Fast Refresh ready (device tcp:{ANDROID_DEV_PORT} -> host tcp:{host_port})"
            ));
        } else {
            term_log::log_warn(&format!(
                "Warning: `adb reverse` exited with {rev_status}; live UI updates unavailable."
            ));
        }
        if is_local_port_open(3000) {
            let api_rev = adb_command(&adb, adb_port)
                .args(["-s", &serial, "reverse", "tcp:3000", "tcp:3000"])
                .status();
            if api_rev.is_ok_and(|s| s.success()) {
                term_log::log_success(
                    "Forwarded device localhost:3000 -> host localhost:3000 for Next.js API routes",
                );
            }
        }
    }

    let _ = adb_command(&adb, adb_port)
        .args(["-s", &serial, "logcat", "-c"])
        .status();

    println!("Launching PingNative on Android ({package_name})...");
    let component = format!("{package_name}/dev.pingnative.MainActivity");
    let launch_status = adb_command(&adb, adb_port)
        .args([
            "-s", &serial, "shell", "am", "start", "-S", "-n", &component,
        ])
        .status()
        .map_err(|e| e.to_string())?;
    if !launch_status.success() {
        return Err(format!("adb am start exited with status {launch_status}"));
    }

    println!(
        "{}",
        term_log::info_text(
            "Watching `app/`, `components/`, and `pingnative.config.ts` for in-place UI updates + streaming logs (Ctrl+C to stop)..."
        )
    );
    term_log::set_terminal_title(&format!("{app_name} • Android"));
    stream_android_logcat(&adb, adb_port, &serial);
    Ok(())
}

fn stream_android_logcat(adb: &Path, adb_port: Option<u16>, serial: &str) {
    let mut cmd = adb_command(adb, adb_port);
    cmd.args([
        "-s",
        serial,
        "logcat",
        "-v",
        "time",
        "PingNative:V",
        "AndroidRuntime:E",
        "System.err:W",
        "*:S",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let Ok(mut child) = cmd.spawn() else {
        term_log::log_warn("Warning: failed to start `adb logcat` stream.");
        return;
    };

    let stderr_thread = child.stderr.take().map(|err_pipe| {
        thread::spawn(move || {
            let reader = BufReader::new(err_pipe);
            for line in reader.lines().map_while(Result::ok) {
                if !line.trim().is_empty() {
                    term_log::log_warn(&line);
                }
            }
        })
    });

    if let Some(out_pipe) = child.stdout.take() {
        let reader = BufReader::new(out_pipe);
        for line in reader.lines().map_while(Result::ok) {
            println!("{}", term_log::format_logcat_line(&line));
        }
    }

    let _ = child.wait();
    if let Some(handle) = stderr_thread {
        let _ = handle.join();
    }
}

fn build_ios_static_libs(
    out_dir: &Path,
    ios_out: &Path,
    arch_flag: Option<&str>,
) -> Result<(bool, bool), String> {
    let build_device = !matches!(arch_flag, Some("sim" | "simulator" | "sim-x86_64"));
    let build_sim = !matches!(arch_flag, Some("device" | "arm64"));

    let run_cargo = |triple: &str| -> Result<PathBuf, String> {
        println!(
            "Building native crate `{}` for `ios` ({triple})...",
            out_dir.display()
        );
        let status = Command::new("cargo")
            .args(["build", "--release", "--lib", "--target", triple])
            .current_dir(out_dir)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!(
                "cargo build failed for `{triple}` (status {status}; install via `rustup target add {triple}`)"
            ));
        }
        let lib_src = out_dir
            .join("target")
            .join(triple)
            .join("release")
            .join("libpingnative_app_aot.a");
        if !lib_src.is_file() {
            return Err(format!(
                "Expected iOS static library at `{}`",
                lib_src.display()
            ));
        }
        Ok(lib_src)
    };

    if build_device {
        let dev_lib = run_cargo("aarch64-apple-ios")?;
        let dev_dir = ios_out.join("Libs").join("iphoneos");
        fs::create_dir_all(&dev_dir).map_err(|e| e.to_string())?;
        fs::copy(&dev_lib, dev_dir.join("libpingnative_app_aot.a")).map_err(|e| e.to_string())?;
    }

    if build_sim {
        let sim_dir = ios_out.join("Libs").join("iphonesimulator");
        fs::create_dir_all(&sim_dir).map_err(|e| e.to_string())?;
        let sim_dst = sim_dir.join("libpingnative_app_aot.a");
        match arch_flag {
            Some("sim-x86_64") => {
                let x86_lib = run_cargo("x86_64-apple-ios")?;
                fs::copy(&x86_lib, &sim_dst).map_err(|e| e.to_string())?;
            }
            Some("sim" | "simulator") => {
                let triple = if cfg!(target_arch = "aarch64") {
                    "aarch64-apple-ios-sim"
                } else {
                    "x86_64-apple-ios"
                };
                let lib = run_cargo(triple)?;
                fs::copy(&lib, &sim_dst).map_err(|e| e.to_string())?;
            }
            _ => {
                let arm_sim = run_cargo("aarch64-apple-ios-sim")?;
                let x86_sim = run_cargo("x86_64-apple-ios")?;
                let lipo_status = Command::new("lipo")
                    .arg("-create")
                    .arg(&arm_sim)
                    .arg(&x86_sim)
                    .arg("-output")
                    .arg(&sim_dst)
                    .status()
                    .map_err(|e| e.to_string())?;
                if !lipo_status.success() {
                    return Err(format!(
                        "lipo failed creating fat iOS Simulator staticlib ({lipo_status})"
                    ));
                }
            }
        }
    }

    Ok((build_device, build_sim))
}

fn build_ios_app(
    app_dir: &Path,
    out_dir: &Path,
    cfg: &AppConfig,
    arch_flag: Option<&str>,
    release: bool,
    build_ipa: bool,
) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err(
            "Building iOS native static libraries and Xcode apps requires macOS with Xcode.".into(),
        );
    }
    let _ = emit_app_from_dir(app_dir, out_dir, CompileTarget::Ios)?;
    sync_ios_config(app_dir, cfg)?;
    let ios_out = app_dir.join(".pingnative").join("ios");
    let (build_device, build_sim) = build_ios_static_libs(out_dir, &ios_out, arch_flag)?;

    let xcode_ok = Command::new("xcodebuild")
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !xcode_ok {
        return Err("Xcode (`xcodebuild`) is required to compile the iOS app bundle.".into());
    }

    let config_name = if release { "Release" } else { "Debug" };
    let proj_path = ios_out.join("PingNative.xcodeproj");

    if build_sim {
        println!("Building iOS Simulator .app via Xcode ({config_name})...");
        let status = Command::new("xcodebuild")
            .arg("-project")
            .arg(&proj_path)
            .args([
                "-scheme",
                "PingNative",
                "-sdk",
                "iphonesimulator",
                "-configuration",
                config_name,
                "-derivedDataPath",
            ])
            .arg(ios_out.join("build").join("sim"))
            .arg("build")
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("xcodebuild iphonesimulator failed ({status})"));
        }
    }

    if build_device {
        println!("Building iOS Device (arm64) .app via Xcode ({config_name})...");
        let mut cmd = Command::new("xcodebuild");
        cmd.arg("-project")
            .arg(&proj_path)
            .args([
                "-scheme",
                "PingNative",
                "-sdk",
                "iphoneos",
                "-configuration",
                config_name,
                "-derivedDataPath",
            ])
            .arg(ios_out.join("build").join("device"));
        if env::var("PINGNATIVE_IOS_TEAM_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .is_none()
        {
            cmd.args([
                "CODE_SIGNING_ALLOWED=NO",
                "CODE_SIGNING_REQUIRED=NO",
                "CODE_SIGN_IDENTITY=",
            ]);
        }
        cmd.arg("build");
        let status = cmd.status().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("xcodebuild iphoneos failed ({status})"));
        }
    }

    if build_ipa {
        let team_id = env::var("PINGNATIVE_IOS_TEAM_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                "IPA export requires `PINGNATIVE_IOS_TEAM_ID` (and valid Apple signing certificates/provisioning profile)."
                    .to_string()
            })?;
        let archive_path = ios_out.join("build").join("PingNative.xcarchive");
        let export_dir = ios_out.join("build").join("ipa");
        let archive_status = Command::new("xcodebuild")
            .arg("-project")
            .arg(&proj_path)
            .args([
                "-scheme",
                "PingNative",
                "-sdk",
                "iphoneos",
                "-configuration",
                "Release",
                "-archivePath",
            ])
            .arg(&archive_path)
            .arg("archive")
            .status()
            .map_err(|e| e.to_string())?;
        if !archive_status.success() {
            return Err(format!("xcodebuild archive failed ({archive_status})"));
        }
        let export_plist = ios_out.join("build").join("ExportOptions.plist");
        let export_plist_body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>method</key>
    <string>development</string>
    <key>teamID</key>
    <string>{team_id}</string>
</dict>
</plist>
"#
        );
        fs::write(&export_plist, export_plist_body).map_err(|e| e.to_string())?;
        let export_status = Command::new("xcodebuild")
            .arg("-exportArchive")
            .arg("-archivePath")
            .arg(&archive_path)
            .arg("-exportPath")
            .arg(&export_dir)
            .arg("-exportOptionsPlist")
            .arg(&export_plist)
            .status()
            .map_err(|e| e.to_string())?;
        if !export_status.success() {
            return Err(format!(
                "xcodebuild -exportArchive failed ({export_status})"
            ));
        }
        println!("Exported iOS IPA -> {}", export_dir.display());
    }

    Ok(())
}

fn run_ios_dev_watcher(app_dir: &Path, out_dir: &Path) -> Result<(), String> {
    let try_ios_build_and_launch = |cfg: &AppConfig| {
        #[cfg(target_os = "macos")]
        {
            let ios_out = app_dir.join(".pingnative").join("ios");
            if let Err(err) = build_ios_static_libs(out_dir, &ios_out, Some("sim")) {
                term_log::log_warn(&format!("[PingNative] {err}"));
                return;
            }
            let proj_path = ios_out.join("PingNative.xcodeproj");
            let sim_build = ios_out.join("build").join("sim");
            let xcode_status = Command::new("xcodebuild")
                .arg("-project")
                .arg(&proj_path)
                .args([
                    "-scheme",
                    "PingNative",
                    "-sdk",
                    "iphonesimulator",
                    "-configuration",
                    "Debug",
                    "-derivedDataPath",
                ])
                .arg(&sim_build)
                .arg("build")
                .status();
            if !xcode_status.map(|s| s.success()).unwrap_or(false) {
                term_log::log_warn(
                    "[PingNative] xcodebuild iphonesimulator failed (continuing watch).",
                );
                return;
            }
            let sim_app = sim_build
                .join("Build")
                .join("Products")
                .join("Debug-iphonesimulator")
                .join("PingNative.app");
            if sim_app.is_dir() {
                let _ = Command::new("xcrun")
                    .args(["simctl", "install", "booted"])
                    .arg(&sim_app)
                    .status();
            }
            let _ = Command::new("xcrun")
                .args(["simctl", "launch", "booted", &cfg.bundle_id])
                .status();
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = cfg;
        }
    };

    let initial_cfg = load_app_config(app_dir);
    try_ios_build_and_launch(&initial_cfg);

    if cfg!(target_os = "macos") {
        println!("Watching `app/`, `components/`, and `pingnative.config.ts` for iOS live reload (Ctrl+C to stop)...");
    } else {
        println!(
            "Note: iOS Simulator/Xcode compilation requires macOS. Watching `app/`, `components/`, and `pingnative.config.ts` to live-sync `.pingnative/app_crate` & `.pingnative/ios` (Ctrl+C to stop)..."
        );
    }

    let mut last_stamp = latest_app_source_mtime(app_dir);
    loop {
        thread::sleep(Duration::from_millis(500));
        let now_stamp = latest_app_source_mtime(app_dir);
        if now_stamp <= last_stamp {
            continue;
        }
        last_stamp = now_stamp;
        println!("\n[PingNative] Detected file change — updating iOS AOT crate & config...");
        let cfg = load_app_config(app_dir);
        term_log::set_terminal_title(&format!("{} • iOS", cfg.app_name));
        if let Err(err) = emit_app_from_dir(app_dir, out_dir, CompileTarget::Ios) {
            term_log::log_error(&format!(
                "[PingNative] iOS AOT compile error (waiting for next edit): {err}"
            ));
            continue;
        }
        if let Err(err) = sync_ios_config(app_dir, &cfg) {
            term_log::log_error(&format!("[PingNative] iOS config sync error: {err}"));
            continue;
        }
        try_ios_build_and_launch(&cfg);
    }
}

fn latest_app_source_mtime(app_dir: &Path) -> SystemTime {
    let mut latest = SystemTime::UNIX_EPOCH;
    let mut stack = vec![
        app_dir.join("app"),
        app_dir.join("components"),
        app_dir.join("pingnative.config.ts"),
    ];
    while let Some(path) = stack.pop() {
        if let Ok(meta) = fs::metadata(&path) {
            if let Ok(modified) = meta.modified() {
                if modified > latest {
                    latest = modified;
                }
            }
            if meta.is_dir() {
                if let Ok(entries) = fs::read_dir(&path) {
                    for entry in entries.flatten() {
                        stack.push(entry.path());
                    }
                }
            }
        }
    }
    latest
}

fn apply_android_config(
    app_dir: &Path,
    android_out: &Path,
    cfg: &AppConfig,
    selected_abis: &[String],
) -> Result<(), String> {
    let font_assets = sync_android_fonts(app_dir, android_out, cfg)?;
    let kt_config = format!(
        r#"package dev.pingnative

object PingNativeAppConfig {{
    const val APP_NAME: String = {:?}
    const val PACKAGE_NAME: String = {:?}
    const val SAFE_AREA_TOP: Boolean = {}
    const val SAFE_AREA_BOTTOM: Boolean = {}
    const val SAFE_AREA_BG_COLOR: String = {:?}
    const val SAFE_AREA_BOTTOM_BG_COLOR: String = {:?}
    const val SAFE_AREA_ICON_STYLE: String = {:?}
    const val FONT_FAMILY: String = {:?}
    const val FONT_REGULAR_ASSET: String = {:?}
    const val FONT_BOLD_ASSET: String = {:?}
}}
"#,
        cfg.app_name,
        cfg.package_name,
        cfg.safe_area_top,
        cfg.safe_area_bottom,
        cfg.safe_area_bg_color,
        cfg.safe_area_bottom_bg_color,
        cfg.safe_area_icon_style,
        font_assets.family,
        font_assets.regular_asset,
        font_assets.bold_asset
    );
    let kt_path = android_out
        .join("app")
        .join("src")
        .join("main")
        .join("kotlin")
        .join("dev")
        .join("pingnative")
        .join("PingNativeAppConfig.kt");
    fs::write(kt_path, kt_config).map_err(|e| e.to_string())?;

    let escaped_label = cfg
        .app_name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;");
    let mut android_perms = vec![
        "android.permission.INTERNET",
        "android.permission.ACCESS_NETWORK_STATE",
        "android.permission.VIBRATE",
    ];
    for p in &cfg.native_permissions {
        match p.as_str() {
            "camera" => android_perms.push("android.permission.CAMERA"),
            "microphone" => android_perms.push("android.permission.RECORD_AUDIO"),
            "bluetooth" => {
                android_perms.push("android.permission.BLUETOOTH");
                android_perms.push("android.permission.BLUETOOTH_ADMIN");
                android_perms.push("android.permission.BLUETOOTH_SCAN");
                android_perms.push("android.permission.BLUETOOTH_CONNECT");
            }
            "location" => {
                android_perms.push("android.permission.ACCESS_FINE_LOCATION");
                android_perms.push("android.permission.ACCESS_COARSE_LOCATION");
            }
            "backgroundLocation" => {
                android_perms.push("android.permission.ACCESS_FINE_LOCATION");
                android_perms.push("android.permission.ACCESS_BACKGROUND_LOCATION");
            }
            "notifications" => android_perms.push("android.permission.POST_NOTIFICATIONS"),
            "biometrics" => android_perms.push("android.permission.USE_BIOMETRIC"),
            "nfc" => android_perms.push("android.permission.NFC"),
            "contacts" => android_perms.push("android.permission.READ_CONTACTS"),
            "calendar" => {
                android_perms.push("android.permission.READ_CALENDAR");
                android_perms.push("android.permission.WRITE_CALENDAR");
            }
            "photos" | "storage" => {
                android_perms.push("android.permission.READ_MEDIA_IMAGES");
                android_perms.push("android.permission.READ_MEDIA_VIDEO");
            }
            "phone" => android_perms.push("android.permission.CALL_PHONE"),
            "sms" => android_perms.push("android.permission.SEND_SMS"),
            _ => {}
        }
    }
    android_perms.sort_unstable();
    android_perms.dedup();
    let perm_lines: String = android_perms
        .iter()
        .map(|perm| format!("    <uses-permission android:name=\"{perm}\" />\n"))
        .collect();
    let manifest_xml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">

{perm_lines}
    <uses-feature android:name="android.hardware.camera" android:required="false" />
    <uses-feature android:name="android.hardware.bluetooth_le" android:required="false" />
    <uses-feature android:name="android.hardware.location" android:required="false" />
    <application
        android:allowBackup="true"
        android:hardwareAccelerated="true"
        android:usesCleartextTraffic="true"
        android:icon="@mipmap/ic_launcher"
        android:roundIcon="@mipmap/ic_launcher_round"
        android:label="{escaped_label}"
        android:theme="@android:style/Theme.DeviceDefault.Light.NoActionBar">
        <activity
            android:name="dev.pingnative.MainActivity"
            android:exported="true"
            android:configChanges="orientation|screenSize|keyboardHidden">
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>

</manifest>
"#
    );
    fs::write(
        android_out
            .join("app")
            .join("src")
            .join("main")
            .join("AndroidManifest.xml"),
        manifest_xml,
    )
    .map_err(|e| e.to_string())?;

    let root_gms = if cfg.firebase_enabled {
        "\n    id(\"com.google.gms.google-services\") version \"4.4.2\" apply false"
    } else {
        ""
    };
    let root_gradle = format!(
        r#"plugins {{
    id("com.android.application") version "8.7.3" apply false
    id("org.jetbrains.kotlin.android") version "2.0.21" apply false{root_gms}
}}
"#
    );
    fs::write(android_out.join("build.gradle.kts"), root_gradle).map_err(|e| e.to_string())?;

    let app_gms_plugin = if cfg.firebase_enabled {
        "\n    id(\"com.google.gms.google-services\")"
    } else {
        ""
    };
    let app_firebase_deps = if cfg.firebase_enabled {
        "\n    implementation(platform(\"com.google.firebase:firebase-bom:33.7.0\"))\n    implementation(\"com.google.firebase:firebase-analytics\")"
    } else {
        ""
    };
    let abi_filters = selected_abis
        .iter()
        .map(|a| format!("{a:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    let app_gradle = format!(
        r#"plugins {{
    id("com.android.application")
    id("org.jetbrains.kotlin.android"){app_gms_plugin}
}}

android {{
    namespace = "dev.pingnative"
    compileSdk = {compile_sdk}

    defaultConfig {{
        applicationId = {pkg:?}
        minSdk = {min_sdk}
        targetSdk = {target_sdk}
        versionCode = {ver_code}
        versionName = {ver_name:?}
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"

        ndk {{
            abiFilters += listOf({abi_filters})
        }}
    }}

    val releaseStorePath = System.getenv("PINGNATIVE_ANDROID_KEYSTORE")
    val releaseStorePass = System.getenv("PINGNATIVE_ANDROID_KEYSTORE_PASSWORD")
    val releaseKeyAlias = System.getenv("PINGNATIVE_ANDROID_KEY_ALIAS")
    val releaseKeyPass = System.getenv("PINGNATIVE_ANDROID_KEY_PASSWORD") ?: releaseStorePass
    val hasReleaseSigning = !releaseStorePath.isNullOrBlank() &&
        !releaseStorePass.isNullOrBlank() &&
        !releaseKeyAlias.isNullOrBlank() &&
        !releaseKeyPass.isNullOrBlank() &&
        file(releaseStorePath).isFile

    signingConfigs {{
        if (hasReleaseSigning) {{
            create("release") {{
                storeFile = file(releaseStorePath!!)
                storePassword = releaseStorePass
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPass
            }}
        }}
    }}

    buildTypes {{
        release {{
            isMinifyEnabled = false
            if (hasReleaseSigning) {{
                signingConfig = signingConfigs.getByName("release")
            }}
        }}
    }}

    compileOptions {{
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }}

    kotlinOptions {{
        jvmTarget = "17"
    }}

    externalNativeBuild {{
        cmake {{
            path = file("src/main/cpp/CMakeLists.txt")
        }}
    }}
}}

dependencies {{
    implementation("androidx.core:core-ktx:1.15.0"){app_firebase_deps}
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test:rules:1.6.1")
}}
"#,
        compile_sdk = cfg.android_compile_sdk,
        pkg = cfg.package_name,
        min_sdk = cfg.android_min_sdk,
        target_sdk = cfg.android_target_sdk,
        ver_code = cfg.version_code,
        ver_name = cfg.version,
    );
    fs::write(android_out.join("app").join("build.gradle.kts"), app_gradle)
        .map_err(|e| e.to_string())?;

    sync_android_icons(app_dir, android_out, cfg)?;

    if !font_assets.regular_asset.is_empty() || !font_assets.bold_asset.is_empty() {
        println!(
            "Bundled Android fonts: family={:?}, regular={:?}, bold={:?}",
            font_assets.family, font_assets.regular_asset, font_assets.bold_asset
        );
    }

    if cfg.firebase_enabled {
        let gs_src = app_dir.join(&cfg.google_services_json);
        if !gs_src.is_file() {
            return Err(format!(
                "firebase.enabled is true in pingnative.config.ts, but `{}` was not found",
                gs_src.display()
            ));
        }
        let gs_dst = android_out.join("app").join("google-services.json");
        fs::copy(&gs_src, &gs_dst).map_err(|e| e.to_string())?;
        println!("Applied Firebase config -> {}", gs_dst.display());
    }

    println!(
        "Applied config: appName={:?}, packageName={:?}, safeArea=(top:{}, bottom:{}), firebase={}",
        cfg.app_name,
        cfg.package_name,
        cfg.safe_area_top,
        cfg.safe_area_bottom,
        cfg.firebase_enabled
    );
    Ok(())
}

fn sync_ios_config(app_dir: &Path, cfg: &AppConfig) -> Result<(), String> {
    let ios_out = app_dir.join(".pingnative").join("ios");
    let template_dir = resolve_template_dir(app_dir, "ios");
    if template_dir.is_dir() {
        copy_dir_recursive(&template_dir, &ios_out).map_err(|e| e.to_string())?;
    }
    let ios_fonts = sync_ios_fonts(app_dir, &ios_out, cfg)?;
    let font_list_literal = ios_fonts
        .files
        .iter()
        .map(|f| format!("{f:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    let swift_cfg = format!(
        r#"public enum PingNativeAppConfig {{
    public static let appName = {:?}
    public static let bundleId = {:?}
    public static let safeAreaTop = {}
    public static let safeAreaBottom = {}
    public static let safeAreaBackgroundColor = {:?}
    public static let safeAreaBottomBackgroundColor = {:?}
    public static let safeAreaIconStyle = {:?}
    public static let customFontFiles: [String] = [{}]
    public static let fontRegularName = {:?}
    public static let fontBoldName = {:?}
}}
"#,
        cfg.app_name,
        cfg.bundle_id,
        cfg.safe_area_top,
        cfg.safe_area_bottom,
        cfg.safe_area_bg_color,
        cfg.safe_area_bottom_bg_color,
        cfg.safe_area_icon_style,
        font_list_literal,
        ios_fonts.regular_name,
        ios_fonts.bold_name
    );
    let swift_path = ios_out
        .join("Sources")
        .join("PingNativeKit")
        .join("PingNativeAppConfig.swift");
    if let Some(parent) = swift_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(swift_path, swift_cfg).map_err(|e| e.to_string())?;

    let public_src = app_dir.join("public");
    if public_src.is_dir() {
        copy_dir_recursive(&public_src, &ios_out.join("Resources").join("public"))
            .map_err(|e| e.to_string())?;
    } else {
        fs::create_dir_all(ios_out.join("Resources").join("public")).map_err(|e| e.to_string())?;
    }

    sync_ios_icons(app_dir, &ios_out, cfg)?;

    let mut ios_keys: Vec<(&'static str, &'static str)> = vec![
        ("NSCameraUsageDescription", "Allow camera access"),
        ("NSMicrophoneUsageDescription", "Allow microphone access"),
        (
            "NSPhotoLibraryUsageDescription",
            "Allow photo library access",
        ),
        (
            "NSBluetoothAlwaysUsageDescription",
            "Allow Bluetooth device connections",
        ),
        (
            "NSLocationWhenInUseUsageDescription",
            "Allow location access",
        ),
        ("NSFaceIDUsageDescription", "Allow Face ID authentication"),
        ("NSContactsUsageDescription", "Allow contacts access"),
    ];
    for p in &cfg.native_permissions {
        let entry = match p.as_str() {
            "calendar" => ("NSCalendarsUsageDescription", "Allow calendar access"),
            "nfc" => ("NFCReaderUsageDescription", "Allow NFC scanning"),
            _ => continue,
        };
        if !ios_keys.iter().any(|(k, _)| *k == entry.0) {
            ios_keys.push(entry);
        }
    }
    let mut plist_entries = String::new();
    for (key, desc) in ios_keys {
        plist_entries.push_str(&format!(
            "    <key>{key}</key>\n    <string>{desc}</string>\n"
        ));
    }
    let escaped_ios_name = xml_escape(&cfg.app_name);
    let escaped_ios_bundle = xml_escape(&cfg.bundle_id);
    let escaped_ios_ver = xml_escape(&cfg.version);
    let info_plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>{}</string>
    <key>CFBundleExecutable</key>
    <string>$(EXECUTABLE_NAME)</string>
    <key>CFBundleIdentifier</key>
    <string>{}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>$(PRODUCT_NAME)</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>{}</string>
    <key>CFBundleVersion</key>
    <string>{}</string>
    <key>LSRequiresIPhoneOS</key>
    <true/>
    <key>UILaunchScreen</key>
    <dict/>
    <key>UIApplicationSceneManifest</key>
    <dict>
        <key>UIApplicationSupportsMultipleScenes</key>
        <false/>
        <key>UISceneConfigurations</key>
        <dict>
            <key>UIWindowSceneSessionRoleApplication</key>
            <array>
                <dict>
                    <key>UISceneConfigurationName</key>
                    <string>Default Configuration</string>
                    <key>UISceneDelegateClassName</key>
                    <string>$(PRODUCT_MODULE_NAME).PingNativeSceneDelegate</string>
                </dict>
            </array>
        </dict>
    </dict>
    <key>UISupportedInterfaceOrientations</key>
    <array>
        <string>UIInterfaceOrientationPortrait</string>
        <string>UIInterfaceOrientationLandscapeLeft</string>
        <string>UIInterfaceOrientationLandscapeRight</string>
    </array>
{}
</dict>
</plist>
"#,
        escaped_ios_name, escaped_ios_bundle, escaped_ios_ver, cfg.version_code, plist_entries
    );
    fs::write(ios_out.join("Info.plist"), info_plist).map_err(|e| e.to_string())?;
    ios_proj::write_ios_xcodeproj(&ios_out, cfg)?;

    if cfg.firebase_enabled {
        let plist_src = app_dir.join(&cfg.google_service_info_plist);
        if plist_src.is_file() {
            let plist_dst = ios_out.join("GoogleService-Info.plist");
            fs::copy(&plist_src, &plist_dst).map_err(|e| e.to_string())?;
        }
    }
    println!("Synced iOS host project & config -> {}", ios_out.display());
    Ok(())
}

fn prompt_device_choice<'a>(
    online: &[&'a AndroidDeviceInfo],
) -> Result<&'a AndroidDeviceInfo, String> {
    println!("More than one Android device connected:");
    for (idx, d) in online.iter().enumerate() {
        println!(
            "[{}]: {} ({}) • Android {} • {}",
            idx + 1,
            d.model,
            d.serial,
            d.android_version,
            d.abi
        );
    }
    loop {
        print!("Please choose one (1-{}, or 'q' to quit): ", online.len());
        io::stdout().flush().map_err(|e| e.to_string())?;
        let mut input = String::new();
        io::stdin()
            .read_line(&mut input)
            .map_err(|e| e.to_string())?;
        let trimmed = input.trim();
        if trimmed.eq_ignore_ascii_case("q") {
            return Err("Cancelled by user".into());
        }
        if let Ok(choice) = trimmed.parse::<usize>() {
            if (1..=online.len()).contains(&choice) {
                return Ok(online[choice - 1]);
            }
        }
        println!("Invalid choice `{trimmed}`.");
    }
}

fn emit_app_from_dir(
    app_dir: &Path,
    out_dir: &Path,
    target: CompileTarget,
) -> Result<usize, String> {
    let skip_tc = env::var("PINGNATIVE_SKIP_TYPECHECK").as_deref() == Ok("1");
    scanner::run_ts_semantic_precheck(app_dir, skip_tc)?;
    let manifest = scan_app_dir(&app_dir.join("app")).map_err(|e| e.to_string())?;
    if manifest.routes.is_empty() {
        let hint = if app_dir == Path::new(".") && Path::new("examples/my-app/app").is_dir() {
            "\nHint: run with `--app examples/my-app` from the monorepo root."
        } else {
            ""
        };
        return Err(format!(
            "No `app/**/page.tsx` found under `{}`.{hint}",
            app_dir.display()
        ));
    }

    let js_semantics = match env::var("PINGNATIVE_JS_SEMANTICS").as_deref() {
        Ok("heap") => JsSemanticsMode::Heap,
        _ => JsSemanticsMode::Legacy,
    };
    let mut routes = Vec::new();
    for entry in &manifest.routes {
        let src = fs::read_to_string(&entry.page_file).map_err(|e| e.to_string())?;
        let aot_ir = match compile_tsx_file_for_target_with_semantics(
            &entry.page_file,
            target,
            js_semantics,
        ) {
            Ok(ir) => Some(ir),
            Err(err) => {
                if js_semantics == JsSemanticsMode::Heap {
                    return Err(format!(
                        "Failed compiling `{}` with --js-semantics=heap: {err}",
                        entry.page_file.display()
                    ));
                }
                term_log::log_warn(&format!(
                    "[PingNative] Warning compiling `{}`: {err}",
                    entry.page_file.display()
                ));
                None
            }
        };
        let system_bar = aot_ir
            .as_ref()
            .and_then(|ir| ir.root.system_bar.clone())
            .or_else(|| extract_safe_area_from_tsx(&src));
        let label = match entry.route_path.as_str() {
            "/" => "Home".to_string(),
            other => {
                let trimmed = other.trim_start_matches('/');
                let mut chars = trimmed.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => "Page".to_string(),
                }
            }
        };
        routes.push(AppRouteCodegen {
            route_path: entry.route_path.clone(),
            label,
            aot_ir,
            system_bar,
        });
    }

    routes.sort_by_key(|r| match r.route_path.as_str() {
        "/" => 0,
        "/dashboard" => 1,
        "/login" => 2,
        _ => 3,
    });

    let layout_file = app_dir.join("app").join("layout.tsx");
    let body_classes = fs::read_to_string(layout_file)
        .ok()
        .and_then(|src| {
            let body_idx = src.find("<body")?;
            let rest = &src[body_idx..];
            let tag_end = rest.find('>')?;
            let opening = &rest[..tag_end];
            let cls_idx = opening.find("className=\"")?;
            let after = &opening[cls_idx + "className=\"".len()..];
            let end_quote = after.find('"')?;
            Some(after[..end_quote].to_string())
        })
        .unwrap_or_else(|| "bg-slate-100 text-slate-900".to_string());

    let navbar_file = app_dir.join("components").join("Navbar.tsx");
    let navbar_ir = if navbar_file.is_file() {
        compile_tsx_file_for_target_with_semantics(&navbar_file, target, js_semantics).ok()
    } else {
        None
    };

    let crates_root = resolve_crates_root_for_app(app_dir);
    emit_full_app_crate(
        &routes,
        &body_classes,
        navbar_ir.as_ref(),
        out_dir,
        &crates_root,
    )
    .map_err(|e| e.to_string())?;
    Ok(routes.len())
}

fn find_adb_bin() -> Option<PathBuf> {
    let bin = if cfg!(target_os = "windows") {
        "adb.exe"
    } else {
        "adb"
    };
    let on_path_ok = Command::new(bin)
        .arg("version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if on_path_ok {
        return Some(PathBuf::from(bin));
    }
    find_android_sdk()
        .map(|sdk| sdk.join("platform-tools").join(bin))
        .filter(|p| p.is_file())
}

fn resolve_crates_root() -> PathBuf {
    if let Some(env_dir) = env::var_os("PINGNATIVE_CRATES_DIR") {
        let p = PathBuf::from(env_dir);
        if p.join("pingnative-runtime").join("Cargo.toml").is_file() {
            return p;
        }
    }
    if let Ok(exe) = env::current_exe() {
        for cand in [
            exe.parent().map(|d| d.join("sdk").join("crates")),
            exe.parent()
                .and_then(Path::parent)
                .map(|d| d.join("sdk").join("crates")),
        ]
        .into_iter()
        .flatten()
        {
            if cand.join("pingnative-runtime").join("Cargo.toml").is_file() {
                return cand;
            }
        }
    }
    if env::var("PINGNATIVE_IGNORE_REPO_CARGO_DIR").as_deref() != Ok("1") {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if let Some(parent) = manifest_dir.parent() {
            if parent
                .join("pingnative-runtime")
                .join("Cargo.toml")
                .is_file()
            {
                return parent.to_path_buf();
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn resolve_crates_root_for_app(app_dir: &Path) -> PathBuf {
    let staged = app_dir.join(".pingnative").join("sdk-crates");
    if staged
        .join("pingnative-runtime")
        .join("Cargo.toml")
        .is_file()
    {
        return staged;
    }
    resolve_crates_root()
}

fn resolve_template_dir(app_dir: &Path, platform: &str) -> PathBuf {
    let env_key = match platform {
        "android" => "PINGNATIVE_ANDROID_TEMPLATE",
        "ios" => "PINGNATIVE_IOS_TEMPLATE",
        _ => "",
    };
    if !env_key.is_empty() {
        if let Some(val) = env::var_os(env_key) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                return p;
            }
        }
    }
    let nm = app_dir
        .join("node_modules")
        .join("@pingnative")
        .join(platform)
        .join("template");
    if nm.is_dir() {
        return nm;
    }
    resolve_workspace_root()
        .join("packages")
        .join(platform)
        .join("template")
}

fn resolve_workspace_root() -> PathBuf {
    let crates_root = resolve_crates_root();
    crates_root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or(crates_root)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

fn find_android_ndk_clang_for(clang_prefix: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for var in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "NDK_HOME"] {
        if let Ok(val) = env::var(var) {
            candidates.push(PathBuf::from(val));
        }
    }
    if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
        let ndk_parent = PathBuf::from(local_app_data)
            .join("Android")
            .join("Sdk")
            .join("ndk");
        if let Ok(entries) = fs::read_dir(&ndk_parent) {
            let mut versions: Vec<PathBuf> =
                entries.filter_map(|e| e.ok().map(|v| v.path())).collect();
            versions.sort();
            versions.reverse();
            candidates.extend(versions);
        }
    }

    let host_tag = if cfg!(target_os = "windows") {
        "windows-x86_64"
    } else if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else {
        "linux-x86_64"
    };
    let clang_name = if cfg!(target_os = "windows") {
        format!("{clang_prefix}.cmd")
    } else {
        clang_prefix.to_string()
    };

    for ndk in candidates {
        let bin = ndk
            .join("toolchains")
            .join("llvm")
            .join("prebuilt")
            .join(host_tag)
            .join("bin")
            .join(&clang_name);
        if bin.is_file() {
            return Some(bin);
        }
    }
    None
}

fn find_android_sdk() -> Option<PathBuf> {
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(val) = env::var(var) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local_app_data).join("Android").join("Sdk");
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

fn find_java_home() -> Option<PathBuf> {
    for candidate in [
        r"C:\Program Files\Android\Android Studio\jbr",
        r"C:\Program Files\Android\Android Studio\jre",
    ] {
        let p = PathBuf::from(candidate);
        if p.join("bin").join("java.exe").is_file() {
            return Some(p);
        }
    }
    None
}

fn find_gradle_bin(android_dir: &Path) -> Option<PathBuf> {
    let wrapper = android_dir.join(if cfg!(target_os = "windows") {
        "gradlew.bat"
    } else {
        "gradlew"
    });
    if wrapper.is_file() {
        return Some(wrapper);
    }

    let bin_name = if cfg!(target_os = "windows") {
        "gradle.bat"
    } else {
        "gradle"
    };
    if Command::new(bin_name).arg("--version").output().is_ok() {
        return Some(PathBuf::from(bin_name));
    }

    // Search cached Gradle distributions downloaded by Android Studio (`~/.gradle/wrapper/dists`).
    if let Ok(home) = env::var("USERPROFILE").or_else(|_| env::var("HOME")) {
        let dists = PathBuf::from(home)
            .join(".gradle")
            .join("wrapper")
            .join("dists");
        if let Ok(entries) = fs::read_dir(dists) {
            let mut dirs: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|v| v.path())).collect();
            dirs.sort();
            dirs.reverse();
            for ver_dir in dirs {
                if let Some(found) = find_file_named(&ver_dir, bin_name, 4) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn find_file_named(dir: &Path, target_name: &str, depth: usize) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() && p.file_name().and_then(|n| n.to_str()) == Some(target_name) {
            return Some(p);
        }
        if p.is_dir() {
            if let Some(found) = find_file_named(&p, target_name, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

pub fn find_file_named_with_ext(dir: &Path, ext: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        {
            return Some(p);
        }
        if p.is_dir() {
            if let Some(found) = find_file_named_with_ext(&p, ext) {
                return Some(found);
            }
        }
    }
    None
}

fn parse_js_semantics_flag(args: &[String]) -> Result<Option<String>, String> {
    for (i, a) in args.iter().enumerate() {
        if let Some(val) = a.strip_prefix("--js-semantics=") {
            return Ok(Some(val.to_string()));
        }
        if a == "--js-semantics" {
            let val = args.get(i + 1).ok_or_else(|| {
                "Missing value after `--js-semantics` (expected `legacy` or `heap`)".to_string()
            })?;
            return Ok(Some(val.clone()));
        }
    }
    Ok(None)
}

fn find_flag(args: &[String], name: &str) -> Result<Option<String>, String> {
    if let Some(pos) = args.iter().position(|a| a == name) {
        let val = args
            .get(pos + 1)
            .filter(|s| !s.starts_with("--"))
            .ok_or_else(|| {
                format!("Missing path after `{name}` (example: `{name} examples/my-app`)")
            })?;
        return Ok(Some(val.clone()));
    }
    Ok(None)
}

fn generate_capability_matrix_markdown() -> String {
    let modules = [
        ("device", "getInfo", "Device Hardware Info"),
        ("battery", "getInfo", "Battery Level & Charging"),
        ("network", "getStatus", "Network Reachability"),
        ("fetch", "request", "HTTP / TLS Networking"),
        (
            "filesystem",
            "readFile",
            "Sandboxed Filesystem (`readFile`, `writeFile`, `deleteFile`, `exists`, `listDir`)",
        ),
        ("secureStorage", "set", "Encrypted Key-Value Vault"),
        ("clipboard", "read", "System Clipboard"),
        ("dialog", "alert", "Native Modal Dialogs"),
        (
            "notifications",
            "schedule",
            "Local Desktop / Push Notifications",
        ),
        ("filePicker", "pickFile", "Native File Open / Save Picker"),
        ("haptics", "impact", "Haptic Feedback"),
        (
            "geolocation",
            "getCurrentPosition",
            "GPS / Location Coordinates",
        ),
        (
            "biometrics",
            "authenticate",
            "Biometric Auth (Fingerprint / Face)",
        ),
        ("camera", "capture", "Camera Capture"),
        ("videoRecorder", "start", "Video Capture Recorder"),
        ("microphone", "record", "Audio / Microphone Recording"),
        (
            "audioPlayer",
            "play",
            "Audio Playback (`play`, `pause`, `stop`, `seek`, `setVolume`)",
        ),
        ("bluetooth", "scan", "Classic Bluetooth / Radio"),
        (
            "bluetoothLE",
            "scan",
            "Bluetooth Low Energy (`isEnabled`, `scan`)",
        ),
        ("contacts", "getAll", "OS Contacts Reader"),
        ("share", "share", "Native Share Sheet / Intent"),
        ("backgroundTask", "register", "Background Task Lifecycle"),
        ("permissions", "check", "OS Runtime Permission Queries"),
        (
            "accelerometer",
            "getCurrent",
            "Accelerometer Hardware Sensor",
        ),
        ("gyroscope", "getCurrent", "Gyroscope Hardware Sensor"),
        ("magnetometer", "getCurrent", "Magnetometer Hardware Sensor"),
        ("orientation", "getCurrent", "Device Orientation Sensor"),
    ];
    let mut out = String::from(
        "| Module (`native.<mod>`) | Web (`support`) | Android (`impl`) | iOS (`impl`) | Windows (`impl`) | macOS (`impl`) | Linux (`impl`) |\n| :--- | :---: | :---: | :---: | :---: | :---: | :---: |\n",
    );
    let label = |t: CompileTarget, m: &str, meth: &str| -> &'static str {
        let cap = get_module_capabilities(t, m);
        if !cap.supported {
            "Unavailable"
        } else if cap.implemented && is_method_implemented(t, m, meth) {
            "Implemented"
        } else {
            "Pending"
        }
    };
    for (m, meth, desc) in modules {
        out.push_str(&format!(
            "| **`native.{m}`** ({desc}) | {} | {} | {} | {} | {} | {} |\n",
            get_module_capabilities(CompileTarget::Web, m)
                .support
                .as_str(),
            label(CompileTarget::Android, m, meth),
            label(CompileTarget::Ios, m, meth),
            label(CompileTarget::Windows, m, meth),
            label(CompileTarget::MacOS, m, meth),
            label(CompileTarget::Linux, m, meth),
        ));
    }
    out
}

fn strip_flag_pair(args: &[String], flag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if a == flag {
            skip_next = true;
            continue;
        }
        out.push(a.clone());
    }
    out
}

struct ManagedApiServer(Option<std::process::Child>);

impl Drop for ManagedApiServer {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            #[cfg(target_os = "windows")]
            {
                let pid = child.id().to_string();
                let _ = Command::new("taskkill")
                    .args(["/F", "/T", "/PID", &pid])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn is_local_port_open(port: u16) -> bool {
    let timeout = std::time::Duration::from_millis(80);
    for ip in ["127.0.0.1", "::1"] {
        let addr_str = if ip.contains(':') {
            format!("[{ip}]:{port}")
        } else {
            format!("{ip}:{port}")
        };
        if let Ok(addr) = addr_str.parse::<std::net::SocketAddr>() {
            if std::net::TcpStream::connect_timeout(&addr, timeout).is_ok() {
                return true;
            }
        }
    }
    false
}

fn has_next_api_routes(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !matches!(name, "node_modules" | ".next" | ".pingnative" | ".git")
                && has_next_api_routes(&p)
            {
                return true;
            }
        } else if matches!(
            p.file_name().and_then(|n| n.to_str()),
            Some("route.ts" | "route.tsx" | "route.js" | "route.mjs")
        ) {
            return true;
        }
    }
    false
}

/// Ensures Next.js API route handlers (`app/**/route.{ts,js}`) are reachable on `http://localhost:3000`
/// during `pingnative dev desktop` so client `fetch` calls work out-of-the-box without running
/// a separate server terminal.
fn ensure_local_api_server_for_desktop_preview(app_dir: &Path) -> Option<ManagedApiServer> {
    if std::env::var_os("PINGNATIVE_SMOKE_EXIT_MS").is_some()
        || std::env::var_os("PINGNATIVE_NO_AUTO_API_SERVER").is_some()
        || !has_next_api_routes(&app_dir.join("app"))
    {
        return None;
    }
    if is_local_port_open(3000) {
        return None;
    }
    let abs_app = if app_dir.is_absolute() {
        app_dir.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(app_dir))
            .unwrap_or_else(|_| app_dir.to_path_buf())
    };
    let next_bin = abs_app
        .join("node_modules")
        .join("next")
        .join("dist")
        .join("bin")
        .join("next");
    if !next_bin.is_file() || !abs_app.join("package.json").is_file() {
        return None;
    }
    let log_dir = abs_app.join(".pingnative");
    let _ = std::fs::create_dir_all(&log_dir);
    let log_path = log_dir.join("next-api.log");
    let stdout_cfg = std::fs::File::create(&log_path)
        .map(std::process::Stdio::from)
        .unwrap_or_else(|_| std::process::Stdio::null());
    let stderr_cfg = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map(std::process::Stdio::from)
        .unwrap_or_else(|_| std::process::Stdio::null());

    let mut child = match Command::new("node")
        .arg(&next_bin)
        .args(["dev", "-p", "3000"])
        .current_dir(&abs_app)
        .stdout(stdout_cfg)
        .stderr(stderr_cfg)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            crate::term_log::log_warn(&format!(
                "[PingNative] Could not auto-start local Next.js API server (`node`): {e}"
            ));
            return None;
        }
    };
    println!("[PingNative] Starting local Next.js API route server on http://localhost:3000...");
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(4000);
    while std::time::Instant::now() < deadline {
        if is_local_port_open(3000) {
            println!("[PingNative] Local Next.js API server ready at http://localhost:3000");
            return Some(ManagedApiServer(Some(child)));
        }
        if let Ok(Some(status)) = child.try_wait() {
            let err_msg = std::fs::read_to_string(&log_path).unwrap_or_default();
            crate::term_log::log_warn(&format!(
                "[PingNative] Local Next.js API server exited early ({status}): {}",
                err_msg.trim()
            ));
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Some(ManagedApiServer(Some(child)))
}

fn print_help() {
    println!(
        "PingNative Compiler & Engine CLI (Rust) v0.1.0-alpha.5
Usage:
  pingnative info
  pingnative doctor
  pingnative devices
  pingnative docs-matrix
  pingnative routes --app <path>
  pingnative check --app <path> [--json] [--skip-typecheck]
  pingnative inspect --app <path> [--json]
  pingnative deps <check|list|inspect|report> [pkg] --app <path> [--json]
  pingnative migrate --app <path> [--dry-run] [--apply --yes] [--revert [--force]] [--json]
  pingnative bench --app <path> [--json] [--with-aot-build]
  pingnative clean --app <path>
  pingnative compile --app <path> [--out <dir>] [--skip-typecheck]
  pingnative dev <desktop|macos|windows|linux|android|ios> --app <path> [-d <device-id>] [--abi arm64-v8a,x86_64]
  pingnative build <desktop|macos|windows|linux|android|ios> --app <path> [--out <dir>] [--abi arm64-v8a,x86_64,armeabi-v7a] [--aab] [--release] [--arch arm64|x86_64|universal|device|sim] [--dmg] [--ipa] [--deb] [--appimage] [--rpm] [--sign <identity>] [--notarize] [--skip-typecheck]"
    );
}

#[cfg(test)]
mod macos_packaging_tests {
    use super::*;

    #[test]
    fn generates_valid_macos_info_plist_with_escaped_fields() {
        let cfg = AppConfig {
            app_name: "Acme & Co".into(),
            bundle_id: "com.acme.app".into(),
            version: "1.2.3".into(),
            version_code: 42,
            native_permissions: vec!["camera".into(), "microphone".into()],
            ..Default::default()
        };
        let exe = macos_bundle_base_name(&cfg.app_name);
        assert_eq!(exe, "AcmeCo");
        let plist = build_macos_info_plist(&cfg, &exe);
        assert!(plist.contains("<string>Acme &amp; Co</string>"));
        assert!(plist.contains("<string>com.acme.app</string>"));
        assert!(plist.contains("<string>1.2.3</string>"));
        assert!(plist.contains("<string>42</string>"));
        assert!(plist.contains("NSCameraUsageDescription"));
        assert!(plist.contains("NSHighResolutionCapable"));
    }
}
