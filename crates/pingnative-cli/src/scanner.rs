use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use pingnative_compiler::compile_tsx_file_for_target;
use pingnative_router::scan_app_dir;
use pingnative_runtime::CompileTarget;

use crate::config::load_app_config;
use crate::font_sync::discover_app_fonts;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CompatCategory {
    Supported,
    RequiresAdapter,
    WebOnly,
    Unsupported,
}

impl CompatCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            CompatCategory::Supported => "supported",
            CompatCategory::RequiresAdapter => "requires-adapter",
            CompatCategory::WebOnly => "web-only",
            CompatCategory::Unsupported => "unsupported",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatFinding {
    pub category: CompatCategory,
    pub area: String,
    pub item: String,
    pub file: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct CompatibilityReport {
    pub app_name: String,
    pub bundle_id: String,
    pub version: String,
    pub routes_count: usize,
    pub api_routes: Vec<String>,
    pub layouts_count: usize,
    pub font_files_count: usize,
    pub native_modules_used: Vec<String>,
    pub third_party_imports: Vec<String>,
    pub findings: Vec<CompatFinding>,
}

impl CompatibilityReport {
    pub fn count_by(&self, cat: CompatCategory) -> usize {
        self.findings.iter().filter(|f| f.category == cat).count()
    }

    pub fn format_human(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "PingNative App Inspection & Compatibility Report\n  App: {} ({}) v{}\n  Routes: {} page(s), {} layout(s), {} API route(s)\n  Fonts discovered: {}\n  Native modules referenced: {}\n  Third-party NPM packages: {}\n",
            self.app_name,
            self.bundle_id,
            self.version,
            self.routes_count,
            self.layouts_count,
            self.api_routes.len(),
            self.font_files_count,
            if self.native_modules_used.is_empty() {
                "none".into()
            } else {
                self.native_modules_used.join(", ")
            },
            if self.third_party_imports.is_empty() {
                "none".into()
            } else {
                self.third_party_imports.join(", ")
            }
        ));
        out.push_str(&format!(
            "  Summary: supported={}, requires-adapter={}, web-only={}, unsupported={}\n",
            self.count_by(CompatCategory::Supported),
            self.count_by(CompatCategory::RequiresAdapter),
            self.count_by(CompatCategory::WebOnly),
            self.count_by(CompatCategory::Unsupported),
        ));
        if !self.findings.is_empty() {
            out.push_str("\nFindings:\n");
            for f in &self.findings {
                out.push_str(&format!(
                    "  [{}] {}: {} ({}) — {}\n",
                    f.category.as_str(),
                    f.area,
                    f.item,
                    f.file,
                    f.message
                ));
            }
        }
        out
    }

    pub fn format_json(&self) -> String {
        let esc = |s: &str| {
            format!(
                "\"{}\"",
                s.replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', "\\n")
            )
        };
        let list = |items: &[String]| -> String {
            let parts: Vec<String> = items
                .iter()
                .map(|s| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
                .collect();
            format!("[{}]", parts.join(","))
        };
        let findings_json: Vec<String> = self
            .findings
            .iter()
            .map(|f| {
                format!(
                    "{{\"category\":{},\"area\":{},\"item\":{},\"file\":{},\"message\":{}}}",
                    esc(f.category.as_str()),
                    esc(&f.area),
                    esc(&f.item),
                    esc(&f.file),
                    esc(&f.message)
                )
            })
            .collect();
        format!(
            "{{\"appName\":{},\"bundleId\":{},\"version\":{},\"routes\":{},\"layouts\":{},\"apiRoutes\":{},\"fontsCount\":{},\"nativeModules\":{},\"thirdPartyImports\":{},\"summary\":{{\"supported\":{},\"requiresAdapter\":{},\"webOnly\":{},\"unsupported\":{}}},\"findings\":[{}]}}",
            esc(&self.app_name),
            esc(&self.bundle_id),
            esc(&self.version),
            self.routes_count,
            self.layouts_count,
            list(&self.api_routes),
            self.font_files_count,
            list(&self.native_modules_used),
            list(&self.third_party_imports),
            self.count_by(CompatCategory::Supported),
            self.count_by(CompatCategory::RequiresAdapter),
            self.count_by(CompatCategory::WebOnly),
            self.count_by(CompatCategory::Unsupported),
            findings_json.join(",")
        )
    }
}

fn collect_source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut sorted: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    sorted.sort();
    for p in sorted {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if matches!(
            name,
            "node_modules" | ".next" | ".pingnative" | "dist" | "target"
        ) {
            continue;
        }
        if p.is_dir() {
            collect_source_files(&p, out);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e, "ts" | "tsx" | "js" | "jsx" | "css"))
        {
            out.push(p);
        }
    }
}

fn collect_api_routes(app_dir: &Path, out: &mut Vec<String>) {
    let api_root = app_dir.join("app").join("api");
    let mut files = Vec::new();
    collect_source_files(&api_root, &mut files);
    for f in files {
        if f.file_name().and_then(|n| n.to_str()) == Some("route.ts")
            || f.file_name().and_then(|n| n.to_str()) == Some("route.js")
        {
            if let Some(parent) = f.parent() {
                let rel = parent
                    .strip_prefix(app_dir.join("app"))
                    .map(|r| format!("/{}", r.to_string_lossy().replace('\\', "/")))
                    .unwrap_or_else(|_| "/api".into());
                out.push(rel);
            }
        }
    }
}

/// Scans an existing Next.js/React/PingNative app directory without mutating any source files.
pub fn scan_nextjs_app_compatibility(app_dir: &Path) -> CompatibilityReport {
    let cfg = load_app_config(app_dir);
    let fonts = discover_app_fonts(app_dir, &cfg);
    let manifest = scan_app_dir(&app_dir.join("app"))
        .unwrap_or_else(|_| pingnative_router::RouteManifest { routes: Vec::new() });
    let mut api_routes = Vec::new();
    collect_api_routes(app_dir, &mut api_routes);

    let layout_files: BTreeSet<PathBuf> = manifest
        .routes
        .iter()
        .flat_map(|r| r.layout_files.iter().cloned())
        .collect();

    let mut findings = Vec::new();
    let mut native_mods = BTreeSet::new();
    let mut third_party = BTreeSet::new();

    for api in &api_routes {
        findings.push(CompatFinding {
            category: CompatCategory::WebOnly,
            area: "app-router-api".into(),
            item: api.clone(),
            file: format!("app{api}/route.ts"),
            message: "Next.js Route Handler runs on Web server; native apps call endpoints via fetch/native networking.".into(),
        });
    }

    for entry in &manifest.routes {
        let rel = entry
            .page_file
            .strip_prefix(app_dir)
            .unwrap_or(&entry.page_file)
            .to_string_lossy()
            .into_owned();
        match compile_tsx_file_for_target(&entry.page_file, CompileTarget::Linux) {
            Ok(ir) => {
                findings.push(CompatFinding {
                    category: CompatCategory::Supported,
                    area: "aot-route".into(),
                    item: entry.route_path.clone(),
                    file: rel,
                    message: format!(
                        "Compiled cleanly to Rust AOT IR (component `{}` with {} state slot(s)).",
                        ir.name,
                        ir.states.len()
                    ),
                });
            }
            Err(err) => {
                findings.push(CompatFinding {
                    category: CompatCategory::Unsupported,
                    area: "aot-compiler".into(),
                    item: err.code.clone(),
                    file: format!("{rel}:{}", err.line),
                    message: err.message,
                });
            }
        }
    }

    let mut src_files = Vec::new();
    for folder in ["app", "components", "hooks", "models", "styles"] {
        collect_source_files(&app_dir.join(folder), &mut src_files);
    }

    for file in &src_files {
        let rel = file
            .strip_prefix(app_dir)
            .unwrap_or(file)
            .to_string_lossy()
            .into_owned();
        let Ok(text) = fs::read_to_string(file) else {
            continue;
        };

        if file.extension().and_then(|e| e.to_str()) == Some("css") {
            let has_tw = text.contains("tailwindcss");
            findings.push(CompatFinding {
                category: CompatCategory::Supported,
                area: "css".into(),
                item: rel.clone(),
                file: rel,
                message: if has_tw {
                    "CSS uses Tailwind directives compatible with PingCSS subset.".into()
                } else {
                    "Stylesheet scanned; custom CSS rules remain Web-only while utility classes map to PingCSS.".into()
                },
            });
            continue;
        }

        if text.contains("\"use server\"") || text.contains("'use server'") {
            findings.push(CompatFinding {
                category: CompatCategory::WebOnly,
                area: "server-actions".into(),
                item: "\"use server\"".into(),
                file: rel.clone(),
                message: "Server Actions run strictly on Web/Next.js server backends.".into(),
            });
        }

        for (needle, mod_label, cat, area, msg) in [
            (
                "document.",
                "document.*",
                CompatCategory::RequiresAdapter,
                "browser-api",
                "Direct browser DOM access requires `@pingnative/core` (`native`/`os`) or `os.isWeb` guard.",
            ),
            (
                "window.",
                "window.*",
                CompatCategory::RequiresAdapter,
                "browser-api",
                "Direct browser `window` access requires an `os.isWeb` guard or `@pingnative/core` adapter.",
            ),
            (
                "localStorage",
                "localStorage",
                CompatCategory::RequiresAdapter,
                "browser-api",
                "Replace browser `localStorage` with `stor` from `@pingnative/core` for cross-platform persistence.",
            ),
            (
                "eval(",
                "eval()",
                CompatCategory::Unsupported,
                "ts-construct",
                "Dynamic eval() cannot compile in Native AOT.",
            ),
            (
                ".Provider",
                "<Context.Provider>",
                CompatCategory::RequiresAdapter,
                "react-context",
                "Default `createContext` / `useContext` values compile AOT; dynamic `<Provider>` subtree overrides require adapter/prop passing.",
            ),
        ] {
            if text.contains(needle) {
                findings.push(CompatFinding {
                    category: cat,
                    area: area.into(),
                    item: mod_label.into(),
                    file: rel.clone(),
                    message: msg.into(),
                });
            }
        }

        // Extract `import ... from "..."` packages
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some(after_from) = trimmed.split("from ").nth(1) {
                let pkg = after_from
                    .trim()
                    .trim_end_matches(';')
                    .trim_matches('"')
                    .trim_matches('\'');
                if !pkg.is_empty() && !pkg.starts_with('.') {
                    let top_pkg = if pkg.starts_with('@') {
                        pkg.splitn(3, '/').take(2).collect::<Vec<_>>().join("/")
                    } else {
                        pkg.split('/').next().unwrap_or(pkg).to_string()
                    };
                    if !matches!(
                        top_pkg.as_str(),
                        "react"
                            | "react-dom"
                            | "next"
                            | "@pingnative/core"
                            | "@pingnative/next"
                            | "@pingnative/runtime"
                            | "@pingnative/renderer"
                            | "@pingnative/css"
                            | "@pingnative/router"
                    ) && third_party.insert(top_pkg.clone())
                    {
                        findings.push(CompatFinding {
                            category: CompatCategory::RequiresAdapter,
                            area: "third-party-npm".into(),
                            item: top_pkg,
                            file: rel.clone(),
                            message: "External NPM packages are not bundled as JS into native binaries; provide a native adapter or guard for Web.".into(),
                        });
                    }
                }
            }
            // Extract `native.<module>` references (word boundary before `native.`)
            let mut offset = 0usize;
            while let Some(rel) = trimmed[offset..].find("native.") {
                let pos = offset + rel;
                let boundary_ok = pos == 0
                    || !trimmed[..pos]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
                let rest = &trimmed[pos + "native.".len()..];
                if boundary_ok {
                    let mod_name: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    if !mod_name.is_empty() {
                        native_mods.insert(mod_name);
                    }
                }
                offset = pos + "native.".len();
            }
        }
    }

    // Read package.json dependencies too for complete migration inventory
    if let Ok(pkg_raw) = fs::read_to_string(app_dir.join("package.json")) {
        if let Ok(pingnative_runtime::StateValue::Object(obj)) =
            pingnative_runtime::json::parse_json(&pkg_raw)
        {
            if let Some(pingnative_runtime::StateValue::Object(deps)) = obj.get("dependencies") {
                for dep_name in deps.keys() {
                    if !matches!(
                        dep_name.as_str(),
                        "react"
                            | "react-dom"
                            | "next"
                            | "@pingnative/core"
                            | "@pingnative/next"
                            | "@pingnative/runtime"
                            | "@pingnative/renderer"
                            | "@pingnative/css"
                            | "@pingnative/router"
                    ) {
                        third_party.insert(dep_name.clone());
                    }
                }
            }
        }
    }

    CompatibilityReport {
        app_name: cfg.app_name,
        bundle_id: cfg.bundle_id,
        version: cfg.version,
        routes_count: manifest.routes.len(),
        api_routes,
        layouts_count: layout_files.len(),
        font_files_count: fonts.files.len(),
        native_modules_used: native_mods.into_iter().collect(),
        third_party_imports: third_party.into_iter().collect(),
        findings,
    }
}

/// Runs automatic TypeScript compiler semantic pre-check if `tsconfig.json` & TypeScript tools exist.
pub fn run_ts_semantic_precheck(app_dir: &Path, skip: bool) -> Result<(), String> {
    if skip || !app_dir.join("tsconfig.json").is_file() {
        return Ok(());
    }

    let workspace_root = crate::resolve_workspace_root();
    let compiler_dist = workspace_root
        .join("packages")
        .join("compiler")
        .join("dist")
        .join("index.js");

    if compiler_dist.is_file() {
        let script = r#"
import { pathToFileURL } from "node:url";
const mod = await import(pathToFileURL(process.argv[1]).href);
const rep = mod.validateAppTypeScriptSemantics(process.argv[2]);
const errs = rep.diagnostics.filter((d) => d.severity === "error");
if (errs.length > 0) {
  for (const e of errs) {
    console.error(`${e.code} ${e.file}:${e.line}:${e.column}: ${e.message}`);
  }
  process.exit(2);
}
"#;
        if let Ok(out) = Command::new("node")
            .arg("--input-type=module")
            .arg("-e")
            .arg(script)
            .arg(&compiler_dist)
            .arg(app_dir)
            .output()
        {
            if out.status.success() {
                return Ok(());
            }
            if out.status.code() == Some(2) {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(format!("TypeScript semantic validation failed:\n{stderr}"));
            }
        }
    }

    // Fallback to local node_modules/.bin/tsc --noEmit when present
    let local_tsc = app_dir.join("node_modules").join(".bin").join("tsc");
    if local_tsc.is_file() {
        let out = Command::new(local_tsc)
            .args(["--noEmit", "-p"])
            .arg(app_dir.join("tsconfig.json"))
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "TypeScript check (`tsc --noEmit`) failed:\n{}{}",
                stdout.trim(),
                stderr.trim()
            ));
        }
    }
    Ok(())
}

/// Diagnoses host toolchains, Rust targets, mobile SDKs, and Linux shared libraries.
pub fn run_doctor() -> Result<(), String> {
    println!(
        "PingNative Doctor (Host: {} / {})",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let check_cmd = |bin: &str, args: &[&str]| -> Option<String> {
        Command::new(bin)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string()
            })
    };

    println!("\nToolchains:");
    println!(
        "  rustc: {}",
        check_cmd("rustc", &["--version"]).unwrap_or_else(|| "NOT FOUND".into())
    );
    println!(
        "  cargo: {}",
        check_cmd("cargo", &["--version"]).unwrap_or_else(|| "NOT FOUND".into())
    );
    println!(
        "  node:  {}",
        check_cmd("node", &["--version"]).unwrap_or_else(|| "NOT FOUND".into())
    );
    println!(
        "  pnpm:  {}",
        check_cmd("pnpm", &["--version"]).unwrap_or_else(|| "not installed".into())
    );

    println!("\nRust Targets Installed:");
    if let Ok(out) = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
    {
        if out.status.success() {
            let list = String::from_utf8_lossy(&out.stdout);
            for target in [
                "aarch64-linux-android",
                "x86_64-linux-android",
                "aarch64-apple-ios",
                "aarch64-apple-ios-sim",
                "x86_64-apple-ios",
                "aarch64-apple-darwin",
                "x86_64-apple-darwin",
                "x86_64-unknown-linux-gnu",
                "aarch64-unknown-linux-gnu",
                "x86_64-pc-windows-msvc",
            ] {
                let present = list.lines().any(|l| l.trim() == target);
                println!(
                    "  {:<28} {}",
                    target,
                    if present { "installed" } else { "missing" }
                );
            }
        }
    } else {
        println!("  rustup not found");
    }

    println!("\nPlatform Tooling:");
    let adb_status = crate::find_adb_bin()
        .map(|p| format!("found ({})", p.display()))
        .unwrap_or_else(|| "missing".into());
    println!("  Android ADB:   {adb_status}");
    println!(
        "  Android SDK:   {}",
        crate::find_android_sdk()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "not set".into())
    );
    if cfg!(target_os = "macos") {
        println!(
            "  Xcode:         {}",
            check_cmd("xcodebuild", &["-version"]).unwrap_or_else(|| "missing".into())
        );
        let sims = crate::query_ios_simulators();
        println!("  iOS Simulator: {} available", sims.len());
    }
    if cfg!(target_os = "linux") {
        println!("\nLinux Runtime Shared Libraries & Packagers:");
        let ld_cache = Command::new("ldconfig")
            .arg("-p")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        for lib in [
            "libcairo.so.2",
            "libpangocairo-1.0.so.0",
            "libfontconfig.so.1",
            "libgdk_pixbuf-2.0.so.0",
            "libX11.so.6",
            "libwayland-client.so.0",
            "libxkbcommon.so.0",
            "libsecret-1.so.0",
            "libssl.so.3",
            "libdbus-1.so.3",
        ] {
            let found = ld_cache.contains(lib);
            println!(
                "  {:<26} {}",
                lib,
                if found { "present" } else { "MISSING" }
            );
        }
        for tool in ["xvfb-run", "gzip", "appimagetool", "rpmbuild"] {
            println!(
                "  {:<26} {}",
                tool,
                if check_cmd(tool, &["--version"]).is_some()
                    || Command::new("which")
                        .arg(tool)
                        .status()
                        .map(|s| s.success())
                        .unwrap_or(false)
                {
                    "present"
                } else {
                    "not installed"
                }
            );
        }
    }

    let _unused: BTreeMap<String, String> = BTreeMap::new();
    Ok(())
}

/// Measure deterministic AOT compile time, initial PingEngine frame time,
/// warm 100-iteration interaction/re-layout latency, and present artifact sizes.
pub fn run_benchmark(app_dir: &Path) -> Result<(), String> {
    use std::time::Instant;
    let abs_app = app_dir
        .canonicalize()
        .unwrap_or_else(|_| app_dir.to_path_buf());
    let target = CompileTarget::current_host();
    let app_subdir = abs_app.join("app");
    if !app_subdir.is_dir() {
        return Err(format!(
            "No app/ directory found under {}",
            abs_app.display()
        ));
    }

    let cfg = load_app_config(&abs_app);

    // 1. Route discovery + AOT TSX->IR compilation
    let t_compile_start = Instant::now();
    let manifest = scan_app_dir(&app_subdir).map_err(|e| e.to_string())?;
    let mut compiled_routes = 0usize;
    let mut total_bytes_ir_inputs = 0usize;
    for entry in &manifest.routes {
        total_bytes_ir_inputs += fs::read(&entry.page_file).map(|b| b.len()).unwrap_or(0);
        let _ = compile_tsx_file_for_target(&entry.page_file, target).map_err(|e| e.to_string())?;
        compiled_routes += 1;
    }
    let compile_ms = t_compile_start.elapsed().as_secs_f64() * 1000.0;

    // 2. Shell construction + initial PingEngine layout & draw list generation
    let t_boot_start = Instant::now();
    let shell = crate::desktop_shell::DesktopShellApp::from_app_dir_for_target(
        abs_app.clone(),
        &manifest,
        target,
    )?;
    let mut engine = pingnative_renderer::PingEngine::new(shell, 960.0, 680.0);
    let boot_and_first_frame_ms = t_boot_start.elapsed().as_secs_f64() * 1000.0;
    let initial_cmd_count = engine.commands().len();

    // 3. Warm 100-iteration state update + layout + draw list rebuild
    let click_target = engine.commands().iter().find_map(|c| match c {
        pingnative_renderer::DrawCommand::DrawText { text, box_rect, .. }
            if text.contains("Increment")
                || text.contains("Customers")
                || text.contains("Sign In") =>
        {
            Some((
                box_rect.x + box_rect.width / 2.0,
                box_rect.y + box_rect.height / 2.0,
            ))
        }
        _ => None,
    });

    let mut samples_us = Vec::with_capacity(100);
    for i in 0..100usize {
        let t_iter = Instant::now();
        if let Some((cx, cy)) = click_target {
            if i % 2 == 0 {
                let _ = engine.touch_down(cx, cy);
            } else {
                engine.resize(960.0 + ((i % 4) as f32), 680.0);
            }
        } else {
            engine.resize(960.0 + ((i % 4) as f32), 680.0);
        }
        samples_us.push(t_iter.elapsed().as_secs_f64() * 1_000_000.0);
    }
    samples_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let sum_us: f64 = samples_us.iter().sum();
    let mean_us = sum_us / (samples_us.len() as f64);
    let p50_us = samples_us[samples_us.len() / 2];
    let p95_us = samples_us[(samples_us.len() * 95) / 100];
    let min_us = samples_us[0];
    let max_us = *samples_us.last().unwrap_or(&0.0);

    println!("PingNative Benchmark Report");
    println!("  App        : {} ({})", cfg.app_name, abs_app.display());
    println!("  Host target: {:?}", target);
    println!(
        "  Routes     : {} routes ({} bytes TSX source)",
        compiled_routes, total_bytes_ir_inputs
    );
    println!("  AOT compile: {:.3} ms (route scan + TSX->IR)", compile_ms);
    println!(
        "  Engine boot: {:.3} ms (IR + CSS + initial PingEngine frame, {} draw commands)",
        boot_and_first_frame_ms, initial_cmd_count
    );
    println!(
        "  Warm frame (100x state/resize->layout->drawlist): min={:.1} us | mean={:.1} us | p50={:.1} us | p95={:.1} us | max={:.1} us",
        min_us, mean_us, p50_us, p95_us, max_us
    );

    println!("\nPresent Build Artifact Sizes:");
    let candidates = [
        (
            "macOS Binary",
            abs_app.join(".pingnative/macos/PingNative.app/Contents/MacOS/PingNative"),
        ),
        (
            "macOS DMG",
            abs_app.join(".pingnative/macos/PingNative.dmg"),
        ),
        ("Linux Binary", abs_app.join(".pingnative/linux/pingnative")),
        (
            "Windows EXE",
            abs_app.join(".pingnative/windows/pingnative-app.exe"),
        ),
        (
            "Android Release APK",
            abs_app.join(".pingnative/android/app/build/outputs/apk/release/app-release.apk"),
        ),
        (
            "Android Release AAB",
            abs_app.join(".pingnative/android/app/build/outputs/bundle/release/app-release.aab"),
        ),
    ];
    for (label, path) in candidates {
        match fs::metadata(&path) {
            Ok(meta) => {
                let bytes = meta.len();
                let mib = (bytes as f64) / (1024.0 * 1024.0);
                println!("  {:<22}: {:.2} MiB ({} bytes)", label, mib, bytes);
            }
            Err(_) => {
                println!("  {:<22}: not present at {}", label, path.display());
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_example_crm_compatibility_report_without_modifying_files() {
        let app_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let rep = scan_nextjs_app_compatibility(&app_dir);
        assert!(rep.routes_count >= 5);
        assert!(!rep.api_routes.is_empty());
        assert_eq!(rep.count_by(CompatCategory::Unsupported), 0);
        assert!(rep.native_modules_used.iter().any(|m| m == "secureStorage"));
        let json = rep.format_json();
        assert!(json.contains("\"routes\":"));
        assert!(json.contains("\"unsupported\":0"));
    }
}
