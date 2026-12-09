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

fn json_escape_str(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    )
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
        let esc = json_escape_str;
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
                        if let Some(spec) =
                            pingnative_compiler::adapters::lookup_native_adapter(&top_pkg)
                        {
                            let cat = match spec.compat_class {
                                pingnative_compiler::adapters::DepCompatClass::AotCompatible
                                | pingnative_compiler::adapters::DepCompatClass::NativeAdapter => {
                                    CompatCategory::Supported
                                }
                                pingnative_compiler::adapters::DepCompatClass::WebOnly
                                | pingnative_compiler::adapters::DepCompatClass::ServerOnly => {
                                    CompatCategory::WebOnly
                                }
                                pingnative_compiler::adapters::DepCompatClass::PartiallyCompatible => {
                                    CompatCategory::RequiresAdapter
                                }
                                pingnative_compiler::adapters::DepCompatClass::Unsupported => {
                                    CompatCategory::Unsupported
                                }
                            };
                            findings.push(CompatFinding {
                                category: cat,
                                area: "npm-compatibility-engine".into(),
                                item: top_pkg,
                                file: rel.clone(),
                                message: format!("{} ({})", spec.notes, spec.engine),
                            });
                        } else {
                            findings.push(CompatFinding {
                                category: CompatCategory::RequiresAdapter,
                                area: "third-party-npm".into(),
                                item: top_pkg,
                                file: rel.clone(),
                                message: "No built-in PingNative adapter registered yet; run `pingnative deps inspect <pkg>` or guard for Web.".into(),
                            });
                        }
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

    let compiler_dist = std::env::var_os("PINGNATIVE_COMPILER_DIST")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            let p = app_dir
                .join("node_modules")
                .join("@pingnative")
                .join("compiler")
                .join("dist")
                .join("index.js");
            p.is_file().then_some(p)
        })
        .unwrap_or_else(|| {
            crate::resolve_workspace_root()
                .join("packages")
                .join("compiler")
                .join("dist")
                .join("index.js")
        });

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

    // Fallback to local typescript/bin/tsc via node (cross-platform) or .bin/tsc
    let node_tsc = app_dir
        .join("node_modules")
        .join("typescript")
        .join("bin")
        .join("tsc");
    let local_tsc = if cfg!(target_os = "windows") {
        app_dir.join("node_modules").join(".bin").join("tsc.cmd")
    } else {
        app_dir.join("node_modules").join(".bin").join("tsc")
    };
    let out_res = if node_tsc.is_file() {
        Some(
            Command::new("node")
                .arg(&node_tsc)
                .args(["--noEmit", "-p"])
                .arg(app_dir.join("tsconfig.json"))
                .output(),
        )
    } else if local_tsc.is_file() {
        Some(
            Command::new(&local_tsc)
                .args(["--noEmit", "-p"])
                .arg(app_dir.join("tsconfig.json"))
                .output(),
        )
    } else {
        None
    };
    if let Some(res) = out_res {
        let out = res.map_err(|e| e.to_string())?;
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

fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            total = total.saturating_add(dir_size_bytes(&entry.path()));
        }
    }
    total
}

fn percentile_us(sorted_us: &[f64], pct: usize) -> f64 {
    if sorted_us.is_empty() {
        return 0.0;
    }
    let idx = ((sorted_us.len() - 1) * pct) / 100;
    sorted_us[idx]
}

/// Measure TSX->IR lowering, Rust codegen, engine init, isolated layout/display-list P50/P95/P99,
/// cache hit/miss instrumentation, and present artifact/bundle sizes.
pub fn run_benchmark(
    app_dir: &Path,
    json_output: bool,
    with_aot_build: bool,
) -> Result<(), String> {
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
    pingnative_renderer::clear_layout_caches();
    pingnative_renderer::reset_layout_perf_metrics();

    // 1. Route discovery + TSX->IR lowering + Rust codegen timing (kept strictly distinct)
    let t_ir_start = Instant::now();
    let manifest = scan_app_dir(&app_subdir).map_err(|e| e.to_string())?;
    let mut compiled_irs = Vec::new();
    let mut total_bytes_ir_inputs = 0usize;
    for entry in &manifest.routes {
        total_bytes_ir_inputs += fs::read(&entry.page_file).map(|b| b.len()).unwrap_or(0);
        let ir =
            compile_tsx_file_for_target(&entry.page_file, target).map_err(|e| e.to_string())?;
        compiled_irs.push(ir);
    }
    let tsx_to_ir_ms = t_ir_start.elapsed().as_secs_f64() * 1000.0;

    let t_codegen_start = Instant::now();
    let mut generated_rust_bytes = 0usize;
    for ir in &compiled_irs {
        let rust_code = pingnative_compiler::emit_rust_module(ir);
        generated_rust_bytes += rust_code.len();
    }
    let rust_codegen_ms = t_codegen_start.elapsed().as_secs_f64() * 1000.0;

    let mut complete_aot_build_ms: Option<f64> = None;
    if with_aot_build {
        let t_full = Instant::now();
        let aot_manifest = abs_app.join(".pingnative").join("aot").join("Cargo.toml");
        if aot_manifest.is_file() {
            let status = Command::new("cargo")
                .args(["build", "--release", "--manifest-path"])
                .arg(&aot_manifest)
                .status()
                .map_err(|e| format!("Failed invoking cargo for AOT build benchmark: {e}"))?;
            if !status.success() {
                return Err("Native AOT release build benchmark failed".into());
            }
            complete_aot_build_ms = Some(t_full.elapsed().as_secs_f64() * 1000.0);
        }
    }

    // 2. Shell construction + initial PingEngine layout & draw list generation
    let t_shell = Instant::now();
    let shell = crate::desktop_shell::DesktopShellApp::from_app_dir_for_target(
        abs_app.clone(),
        &manifest,
        target,
    )?;
    let shell_init_ms = t_shell.elapsed().as_secs_f64() * 1000.0;

    let t_first_frame = Instant::now();
    let mut engine = pingnative_renderer::PingEngine::new(shell, 960.0, 680.0);
    let first_frame_ms = t_first_frame.elapsed().as_secs_f64() * 1000.0;
    let initial_cmd_count = engine.commands().len();

    // 3. Isolated warm 100-iteration active state-mutation + resize -> layout -> display list
    let click_target = engine.commands().iter().find_map(|c| match c {
        pingnative_renderer::DrawCommand::DrawText { text, box_rect, .. }
            if text == "Increment" || text == "Sign In" || text == "Customers" =>
        {
            Some((
                box_rect.x + box_rect.width / 2.0,
                box_rect.y + box_rect.height / 2.0,
            ))
        }
        _ => None,
    });

    pingnative_renderer::reset_layout_perf_metrics();
    let mut warm_frame_us = Vec::with_capacity(100);
    let mut warm_relayout_us = Vec::with_capacity(100);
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
        warm_frame_us.push(t_iter.elapsed().as_secs_f64() * 1_000_000.0);

        let t_layout = Instant::now();
        let _ = pingnative_renderer::compute_layout(engine.host.tree(), 960.0, 680.0);
        warm_relayout_us.push(t_layout.elapsed().as_secs_f64() * 1_000_000.0);
    }

    warm_frame_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    warm_relayout_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean_frame_us: f64 = warm_frame_us.iter().sum::<f64>() / (warm_frame_us.len() as f64);
    let mean_layout_us: f64 =
        warm_relayout_us.iter().sum::<f64>() / (warm_relayout_us.len() as f64);
    let metrics = engine.perf_metrics();

    // 4. Apples-to-apples identical-workload uncached baseline (alpha.1-style cold-cache layout)
    let mut identical_uncached_us = Vec::with_capacity(25);
    for _ in 0..25usize {
        let t_unc = Instant::now();
        let _ = pingnative_renderer::compute_layout_uncached_for_bench(
            engine.host.tree(),
            960.0,
            680.0,
        );
        identical_uncached_us.push(t_unc.elapsed().as_secs_f64() * 1_000_000.0);
    }
    identical_uncached_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean_identical_uncached_us: f64 =
        identical_uncached_us.iter().sum::<f64>() / (identical_uncached_us.len() as f64);

    // 5. Synthetic stress & virtualized scaling suites: 500/5000 flat + 500/5000/50000/100000 VirtualList + 50000 VirtualGrid
    let (list_first_ms, list_warm_mean_us, list_warm_p95_us) = bench_synthetic_list_500();
    let (list5000_first_ms, list5000_warm_mean_us, list5000_warm_p95_us) =
        bench_synthetic_list_5000();
    let (vlist500_first_ms, vlist500_warm_mean_us, vlist500_warm_p95_us) = bench_virtual_list(500);
    let (vlist5000_first_ms, vlist5000_warm_mean_us, vlist5000_warm_p95_us) =
        bench_virtual_list(5_000);
    let (vlist50000_first_ms, vlist50000_warm_mean_us, vlist50000_warm_p95_us) =
        bench_virtual_list(50_000);
    let (vlist100000_first_ms, vlist100000_warm_mean_us, vlist100000_warm_p95_us) =
        bench_virtual_list(100_000);
    let (vgrid50000_first_ms, vgrid50000_warm_mean_us, vgrid50000_warm_p95_us) =
        bench_virtual_grid(50_000);
    let (grid_first_ms, grid_warm_mean_us, grid_warm_p95_us) = bench_synthetic_grid_192();
    let (anim_mean_us, anim_p95_us) = bench_synthetic_animated_60fps();
    let (input_scroll_mean_us, input_scroll_p95_us) = bench_synthetic_text_input_and_scroll();
    let (img_first_ms, img_warm_mean_us) = bench_synthetic_image_heavy_120();
    let session_1000_rss_delta_kib = bench_extended_1000_session_rss();

    let app_bundle_dir = abs_app.join(".pingnative/macos/PingNative.app");
    let macos_bundle_bytes = if app_bundle_dir.is_dir() {
        Some(dir_size_bytes(&app_bundle_dir))
    } else {
        None
    };

    let find_first_exe = |dir: &std::path::Path| -> Option<std::path::PathBuf> {
        let mut exes: Vec<std::path::PathBuf> = fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            })
            .collect();
        exes.sort();
        exes.into_iter().next()
    };
    let windows_exe_path = find_first_exe(&abs_app.join(".pingnative/windows"))
        .or_else(|| find_first_exe(&abs_app.join(".pingnative/desktop")))
        .unwrap_or_else(|| abs_app.join(".pingnative/windows/pingnative.exe"));
    let signed_apk =
        abs_app.join(".pingnative/android/app/build/outputs/apk/release/app-release.apk");
    let android_apk_path = if signed_apk.is_file() {
        signed_apk
    } else {
        abs_app.join(".pingnative/android/app/build/outputs/apk/release/app-release-unsigned.apk")
    };

    let artifact_candidates = [
        (
            "macosBinary",
            "macOS Executable",
            abs_app.join(".pingnative/macos/PingNative.app/Contents/MacOS/PingNative"),
        ),
        (
            "macosDmg",
            "macOS DMG",
            abs_app.join(".pingnative/macos/PingNative.dmg"),
        ),
        (
            "linuxBinary",
            "Linux Executable",
            abs_app.join(".pingnative/linux/pingnative"),
        ),
        ("windowsExe", "Windows EXE", windows_exe_path),
        ("androidApk", "Android Release APK", android_apk_path),
        (
            "androidAab",
            "Android Release AAB",
            abs_app.join(".pingnative/android/app/build/outputs/bundle/release/app-release.aab"),
        ),
    ];

    if json_output {
        let mut artifacts_json = Vec::new();
        for (key, _, p) in &artifact_candidates {
            match fs::metadata(p) {
                Ok(m) => artifacts_json.push(format!("\"{}\":{}", key, m.len())),
                Err(_) => artifacts_json.push(format!("\"{}\":null", key)),
            }
        }
        if let Some(b) = macos_bundle_bytes {
            artifacts_json.push(format!("\"macosBundle\":{b}"));
        } else {
            artifacts_json.push("\"macosBundle\":null".into());
        }
        println!(
            "{{\"app\":{},\"target\":\"{:?}\",\"routes\":{},\"tsxBytes\":{},\"rustGeneratedBytes\":{},\"tsxToIrMs\":{:.3},\"rustCodegenMs\":{:.3},\"completeAotBuildMs\":{},\"shellInitMs\":{:.3},\"firstFrameMs\":{:.3},\"initialDrawCommands\":{},\"warmFrameUs\":{{\"min\":{:.1},\"mean\":{:.1},\"p50\":{:.1},\"p95\":{:.1},\"p99\":{:.1},\"max\":{:.1}}},\"warmColdTreeLayoutUs\":{{\"min\":{:.1},\"mean\":{:.1},\"p50\":{:.1},\"p95\":{:.1},\"p99\":{:.1},\"max\":{:.1}}},\"identicalUncachedUs\":{{\"min\":{:.1},\"mean\":{:.1},\"p50\":{:.1},\"p95\":{:.1},\"max\":{:.1}}},\"syntheticStress\":{{\"list500FirstMs\":{:.3},\"list500WarmMeanUs\":{:.1},\"list500WarmP95Us\":{:.1},\"list5000FirstMs\":{:.3},\"list5000WarmMeanUs\":{:.1},\"list5000WarmP95Us\":{:.1},\"virtList500FirstMs\":{:.3},\"virtList500WarmMeanUs\":{:.1},\"virtList500WarmP95Us\":{:.1},\"virtList5000FirstMs\":{:.3},\"virtList5000WarmMeanUs\":{:.1},\"virtList5000WarmP95Us\":{:.1},\"virtList50000FirstMs\":{:.3},\"virtList50000WarmMeanUs\":{:.1},\"virtList50000WarmP95Us\":{:.1},\"virtList100000FirstMs\":{:.3},\"virtList100000WarmMeanUs\":{:.1},\"virtList100000WarmP95Us\":{:.1},\"virtGrid50000FirstMs\":{:.3},\"virtGrid50000WarmMeanUs\":{:.1},\"virtGrid50000WarmP95Us\":{:.1},\"grid192FirstMs\":{:.3},\"grid192WarmMeanUs\":{:.1},\"grid192WarmP95Us\":{:.1},\"anim60MeanUs\":{:.1},\"anim60P95Us\":{:.1},\"textInputScrollMeanUs\":{:.1},\"textInputScrollP95Us\":{:.1},\"imageHeavyFirstMs\":{:.3},\"imageHeavyWarmMeanUs\":{:.1},\"session1000RssDeltaKiB\":{}}},\"cacheMetrics\":{{\"textHits\":{},\"textMisses\":{},\"wrapHits\":{},\"wrapMisses\":{},\"intrinsicHits\":{},\"intrinsicMisses\":{},\"subtreeHits\":{},\"subtreeMisses\":{},\"displayListReuses\":{},\"textCacheLen\":{},\"wrapCacheLen\":{}}},\"artifactsBytes\":{{{}}}}}",
            json_escape_str(&cfg.app_name),
            target,
            compiled_irs.len(),
            total_bytes_ir_inputs,
            generated_rust_bytes,
            tsx_to_ir_ms,
            rust_codegen_ms,
            complete_aot_build_ms
                .map(|v| format!("{v:.3}"))
                .unwrap_or_else(|| "null".into()),
            shell_init_ms,
            first_frame_ms,
            initial_cmd_count,
            warm_frame_us[0],
            mean_frame_us,
            percentile_us(&warm_frame_us, 50),
            percentile_us(&warm_frame_us, 95),
            percentile_us(&warm_frame_us, 99),
            *warm_frame_us.last().unwrap_or(&0.0),
            warm_relayout_us[0],
            mean_layout_us,
            percentile_us(&warm_relayout_us, 50),
            percentile_us(&warm_relayout_us, 95),
            percentile_us(&warm_relayout_us, 99),
            *warm_relayout_us.last().unwrap_or(&0.0),
            identical_uncached_us[0],
            mean_identical_uncached_us,
            percentile_us(&identical_uncached_us, 50),
            percentile_us(&identical_uncached_us, 95),
            *identical_uncached_us.last().unwrap_or(&0.0),
            list_first_ms,
            list_warm_mean_us,
            list_warm_p95_us,
            list5000_first_ms,
            list5000_warm_mean_us,
            list5000_warm_p95_us,
            vlist500_first_ms,
            vlist500_warm_mean_us,
            vlist500_warm_p95_us,
            vlist5000_first_ms,
            vlist5000_warm_mean_us,
            vlist5000_warm_p95_us,
            vlist50000_first_ms,
            vlist50000_warm_mean_us,
            vlist50000_warm_p95_us,
            vlist100000_first_ms,
            vlist100000_warm_mean_us,
            vlist100000_warm_p95_us,
            vgrid50000_first_ms,
            vgrid50000_warm_mean_us,
            vgrid50000_warm_p95_us,
            grid_first_ms,
            grid_warm_mean_us,
            grid_warm_p95_us,
            anim_mean_us,
            anim_p95_us,
            input_scroll_mean_us,
            input_scroll_p95_us,
            img_first_ms,
            img_warm_mean_us,
            session_1000_rss_delta_kib,
            metrics.text_cache_hits,
            metrics.text_cache_misses,
            metrics.wrap_cache_hits,
            metrics.wrap_cache_misses,
            metrics.intrinsic_memo_hits,
            metrics.intrinsic_memo_misses,
            metrics.subtree_cache_hits,
            metrics.subtree_cache_misses,
            metrics.display_list_reuses,
            metrics.text_cache_len,
            metrics.wrap_cache_len,
            artifacts_json.join(","),
        );
        return Ok(());
    }

    println!("PingNative Benchmark Report");
    println!(
        "  App                : {} ({})",
        cfg.app_name,
        abs_app.display()
    );
    println!("  Host target        : {:?}", target);
    println!(
        "  Routes             : {} routes ({} B TSX -> {} B Rust IR codegen)",
        compiled_irs.len(),
        total_bytes_ir_inputs,
        generated_rust_bytes
    );
    println!("  TSX -> IR lowering : {:.3} ms", tsx_to_ir_ms);
    println!("  Rust AOT codegen   : {:.3} ms", rust_codegen_ms);
    if let Some(full_ms) = complete_aot_build_ms {
        println!(
            "  Full native build  : {:.3} ms (cargo build --release)",
            full_ms
        );
    } else {
        println!("  Full native build  : skipped (pass `--with-aot-build` to measure cargo release build)");
    }
    println!("  Shell init (IR+CSS): {:.3} ms", shell_init_ms);
    println!(
        "  First frame layout : {:.3} ms ({} draw commands)",
        first_frame_ms, initial_cmd_count
    );
    println!(
        "  Warm state->frame  (100x): min={:.1} us | mean={:.1} us | p50={:.1} us | p95={:.1} us | p99={:.1} us | max={:.1} us",
        warm_frame_us[0],
        mean_frame_us,
        percentile_us(&warm_frame_us, 50),
        percentile_us(&warm_frame_us, 95),
        percentile_us(&warm_frame_us, 99),
        *warm_frame_us.last().unwrap_or(&0.0)
    );
    println!(
        "  Warm compute_layout(100x): min={:.1} us | mean={:.1} us | p50={:.1} us | p95={:.1} us | p99={:.1} us | max={:.1} us",
        warm_relayout_us[0],
        mean_layout_us,
        percentile_us(&warm_relayout_us, 50),
        percentile_us(&warm_relayout_us, 95),
        percentile_us(&warm_relayout_us, 99),
        *warm_relayout_us.last().unwrap_or(&0.0)
    );
    println!(
        "  Uncached baseline  (25x): min={:.1} us | mean={:.1} us | p50={:.1} us | p95={:.1} us | max={:.1} us",
        identical_uncached_us[0],
        mean_identical_uncached_us,
        percentile_us(&identical_uncached_us, 50),
        percentile_us(&identical_uncached_us, 95),
        *identical_uncached_us.last().unwrap_or(&0.0)
    );
    println!(
        "  Synthetic 500-list     : first={:.3} ms | warm mean={:.1} us | p95={:.1} us",
        list_first_ms, list_warm_mean_us, list_warm_p95_us
    );
    println!(
        "  Synthetic 5000-list    : first={:.3} ms | warm mean={:.1} us | p95={:.1} us",
        list5000_first_ms, list5000_warm_mean_us, list5000_warm_p95_us
    );
    println!(
        "  VirtualList  (500)     : first={:.3} ms | warm mean={:.1} us | p95={:.1} us",
        vlist500_first_ms, vlist500_warm_mean_us, vlist500_warm_p95_us
    );
    println!(
        "  VirtualList  (5,000)   : first={:.3} ms | warm mean={:.1} us | p95={:.1} us",
        vlist5000_first_ms, vlist5000_warm_mean_us, vlist5000_warm_p95_us
    );
    println!(
        "  VirtualList  (50,000)  : first={:.3} ms | warm mean={:.1} us | p95={:.1} us",
        vlist50000_first_ms, vlist50000_warm_mean_us, vlist50000_warm_p95_us
    );
    println!(
        "  VirtualList  (100,000) : first={:.3} ms | warm mean={:.1} us | p95={:.1} us",
        vlist100000_first_ms, vlist100000_warm_mean_us, vlist100000_warm_p95_us
    );
    println!(
        "  VirtualGrid  (50,000)  : first={:.3} ms | warm mean={:.1} us | p95={:.1} us",
        vgrid50000_first_ms, vgrid50000_warm_mean_us, vgrid50000_warm_p95_us
    );
    println!(
        "  Synthetic 192-grid     : first={:.3} ms | warm mean={:.1} us | p95={:.1} us",
        grid_first_ms, grid_warm_mean_us, grid_warm_p95_us
    );
    println!(
        "  Synthetic 60x anim tick: mean={:.1} us | p95={:.1} us",
        anim_mean_us, anim_p95_us
    );
    println!(
        "  Text input + scroll    : mean={:.1} us | p95={:.1} us",
        input_scroll_mean_us, input_scroll_p95_us
    );
    println!(
        "  Image-heavy 120-cards  : first={:.3} ms | warm mean={:.1} us",
        img_first_ms, img_warm_mean_us
    );
    println!(
        "  Session 1000-frame RSS : delta={} KiB",
        session_1000_rss_delta_kib
    );
    println!(
        "  Cache stats        : text(hit={}, miss={}, len={}) | wrap(hit={}, miss={}) | intrinsic(hit={}, miss={}) | subtree(hit={}, miss={}) | dl_reuse={}",
        metrics.text_cache_hits,
        metrics.text_cache_misses,
        metrics.text_cache_len,
        metrics.wrap_cache_hits,
        metrics.wrap_cache_misses,
        metrics.intrinsic_memo_hits,
        metrics.intrinsic_memo_misses,
        metrics.subtree_cache_hits,
        metrics.subtree_cache_misses,
        metrics.display_list_reuses,
    );

    println!("\nPresent Build Artifact & Bundle Sizes:");
    if let Some(bundle_bytes) = macos_bundle_bytes {
        println!(
            "  {:<22}: {:.2} MiB ({} bytes)",
            "macOS .app Bundle",
            (bundle_bytes as f64) / (1024.0 * 1024.0),
            bundle_bytes
        );
    }
    for (_, label, path) in artifact_candidates {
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

fn bench_synthetic_list_500() -> (f64, f64, f64) {
    use pingnative_renderer::PingEngine;
    use pingnative_runtime::{EventId, NativeApp, RenderNode, StateStore, StateValue};
    use std::time::Instant;

    struct ListApp;
    impl NativeApp for ListApp {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
        }
        fn render(&self, state: &StateStore) -> RenderNode {
            let tick = state.get_i64(0);
            let mut items = Vec::with_capacity(501);
            items.push(
                RenderNode::element(2, "button", "bg-blue-600 text-white p-3 rounded-lg")
                    .with_text(format!("Refresh Tick {tick}"))
                    .with_on_click(EventId(1)),
            );
            for idx in 0..500u32 {
                items.push(
                    RenderNode::element(
                        100 + idx,
                        "div",
                        "flex flex-row justify-between p-2 border-b",
                    )
                    .with_children(vec![
                        RenderNode::element(1000 + idx, "span", "text-sm font-medium")
                            .with_text(format!("Customer Row #{idx}")),
                        RenderNode::element(2000 + idx, "span", "text-xs text-slate-500")
                            .with_text("Active"),
                    ]),
                );
            }
            RenderNode::element(1, "div", "flex flex-col p-4 gap-2").with_children(items)
        }
        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                state.set(0, StateValue::Int(state.get_i64(0) + 1));
            }
        }
    }

    let t0 = Instant::now();
    let mut engine = PingEngine::new(ListApp, 960.0, 680.0);
    let first_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut samples = Vec::with_capacity(20);
    for _ in 0..20usize {
        let t = Instant::now();
        let _ = engine.touch_down(32.0, 24.0);
        samples.push(t.elapsed().as_secs_f64() * 1_000_000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = samples.iter().sum::<f64>() / (samples.len() as f64);
    (first_ms, mean, percentile_us(&samples, 95))
}

fn bench_synthetic_grid_192() -> (f64, f64, f64) {
    use pingnative_renderer::PingEngine;
    use pingnative_runtime::{EventId, NativeApp, RenderNode, StateStore, StateValue};
    use std::time::Instant;

    struct GridApp;
    impl NativeApp for GridApp {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
        }
        fn render(&self, state: &StateStore) -> RenderNode {
            let active = state.get_i64(0);
            let mut rows = Vec::with_capacity(13);
            rows.push(
                RenderNode::element(2, "button", "bg-slate-900 text-white p-2 rounded")
                    .with_text(format!("Cycle Grid {active}"))
                    .with_on_click(EventId(1)),
            );
            for r in 0..12u32 {
                let mut cols = Vec::with_capacity(16);
                for c in 0..16u32 {
                    let cid = 500 + r * 16 + c;
                    cols.push(
                        RenderNode::element(
                            cid,
                            "div",
                            "p-2 border rounded bg-white flex flex-col",
                        )
                        .with_children(vec![
                            RenderNode::element(cid + 1000, "p", "text-xs font-bold")
                                .with_text(format!("C{r}:{c}")),
                            RenderNode::element(cid + 2000, "p", "text-xs text-slate-600")
                                .with_text("Metric"),
                        ]),
                    );
                }
                rows.push(
                    RenderNode::element(50 + r, "div", "flex flex-row gap-2").with_children(cols),
                );
            }
            RenderNode::element(1, "div", "flex flex-col p-3 gap-2").with_children(rows)
        }
        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                state.set(0, StateValue::Int(state.get_i64(0) + 1));
            }
        }
    }

    let t0 = Instant::now();
    let mut engine = PingEngine::new(GridApp, 1280.0, 800.0);
    let first_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut samples = Vec::with_capacity(20);
    for _ in 0..20usize {
        let t = Instant::now();
        let _ = engine.touch_down(24.0, 20.0);
        samples.push(t.elapsed().as_secs_f64() * 1_000_000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = samples.iter().sum::<f64>() / (samples.len() as f64);
    (first_ms, mean, percentile_us(&samples, 95))
}

fn bench_synthetic_animated_60fps() -> (f64, f64) {
    use pingnative_renderer::PingEngine;
    use pingnative_runtime::{EventId, NativeApp, RenderNode, StateStore, StateValue};
    use std::time::Instant;

    struct AnimApp;
    impl NativeApp for AnimApp {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
        }
        fn render(&self, state: &StateStore) -> RenderNode {
            let step = state.get_i64(0);
            let mut children = Vec::with_capacity(200);
            children.push(
                RenderNode::element(2, "div", "p-3 bg-emerald-600 text-white rounded")
                    .with_text(format!("Frame Tick {step}"))
                    .with_on_click(EventId(1)),
            );
            for i in 0..199u32 {
                children.push(
                    RenderNode::element(100 + i, "p", "text-xs text-slate-700")
                        .with_text(format!("Static Widget #{i}")),
                );
            }
            RenderNode::element(1, "div", "flex flex-col p-3 gap-1").with_children(children)
        }
        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                state.set(0, StateValue::Int(state.get_i64(0) + 1));
            }
        }
    }

    let mut engine = PingEngine::new(AnimApp, 960.0, 680.0);
    let mut samples = Vec::with_capacity(60);
    for _ in 0..60usize {
        let t = Instant::now();
        let _ = engine.touch_down(24.0, 20.0);
        samples.push(t.elapsed().as_secs_f64() * 1_000_000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = samples.iter().sum::<f64>() / (samples.len() as f64);
    (mean, percentile_us(&samples, 95))
}

fn bench_synthetic_list_5000() -> (f64, f64, f64) {
    use pingnative_renderer::PingEngine;
    use pingnative_runtime::{EventId, NativeApp, RenderNode, StateStore, StateValue};
    use std::time::Instant;

    struct List5000App;
    impl NativeApp for List5000App {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
        }
        fn render(&self, state: &StateStore) -> RenderNode {
            let tick = state.get_i64(0);
            let mut items = Vec::with_capacity(5001);
            items.push(
                RenderNode::element(2, "button", "bg-blue-600 text-white p-3 rounded-lg")
                    .with_text(format!("Inbox Tick {tick}"))
                    .with_on_click(EventId(1)),
            );
            for idx in 0..5000u32 {
                items.push(
                    RenderNode::element(
                        100 + idx,
                        "div",
                        "flex flex-row justify-between p-2 border-b",
                    )
                    .with_children(vec![
                        RenderNode::element(10_000 + idx, "span", "text-sm font-medium")
                            .with_text(format!("CRM Record #{idx}")),
                        RenderNode::element(20_000 + idx, "span", "text-xs text-slate-500")
                            .with_text("Open"),
                    ]),
                );
            }
            RenderNode::element(1, "div", "flex flex-col p-4 gap-1").with_children(items)
        }
        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                state.set(0, StateValue::Int(state.get_i64(0) + 1));
            }
        }
    }

    let t0 = Instant::now();
    let mut engine = PingEngine::new(List5000App, 960.0, 680.0);
    let first_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut samples = Vec::with_capacity(10);
    for _ in 0..10usize {
        let t = Instant::now();
        let _ = engine.touch_down(32.0, 24.0);
        samples.push(t.elapsed().as_secs_f64() * 1_000_000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = samples.iter().sum::<f64>() / (samples.len() as f64);
    (first_ms, mean, percentile_us(&samples, 95))
}

fn bench_virtual_container(count: usize, columns: usize) -> (f64, f64, f64) {
    use pingnative_renderer::PingEngine;
    use pingnative_runtime::{
        EventId, NativeApp, RenderNode, StateStore, StateValue, VirtualItemBuilder, VirtualKind,
        VirtualSpec,
    };
    use std::sync::Arc;
    use std::time::Instant;

    struct RowBuilder;
    impl VirtualItemBuilder for RowBuilder {
        fn render_item(&self, idx: usize) -> RenderNode {
            RenderNode::element(
                100_000 + (idx as u32),
                "div",
                "flex flex-row justify-between p-3 border-b bg-white",
            )
            .with_key(format!("vkey-{idx}"))
            .with_children(vec![
                RenderNode::element(200_000 + (idx as u32), "span", "text-sm font-medium")
                    .with_text(format!("CRM Record #{idx}")),
                RenderNode::element(300_000 + (idx as u32), "span", "text-xs text-slate-500")
                    .with_text("Active"),
            ])
        }

        fn item_key(&self, idx: usize) -> String {
            format!("vkey-{idx}")
        }
    }

    struct VirtApp {
        count: usize,
        columns: usize,
        builder: Arc<RowBuilder>,
    }
    impl NativeApp for VirtApp {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
        }

        fn render(&self, state: &StateStore) -> RenderNode {
            let tick = state.get_i64(0);
            let kind = if self.columns > 1 {
                VirtualKind::Grid
            } else {
                VirtualKind::List
            };
            let vnode =
                RenderNode::element(10, "VirtualList", "h-96 w-full").with_virtual(VirtualSpec {
                    kind,
                    total_count: self.count,
                    estimated_item_size: 56.0,
                    overscan: 5,
                    horizontal: false,
                    columns: self.columns,
                    gap: 4.0,
                    end_reached_threshold: 0.2,
                    on_end_reached: None,
                    scroll_id: 1,
                    builder_sig: (self.count as u64) ^ ((self.columns as u64) << 32),
                    sections: Vec::new(),
                    builder: self.builder.clone(),
                });
            RenderNode::element(1, "div", "flex flex-col p-4 gap-2").with_children(vec![
                RenderNode::element(2, "button", "bg-blue-600 text-white p-2 rounded")
                    .with_text(format!("Tick {tick}"))
                    .with_on_click(EventId(1)),
                vnode,
            ])
        }

        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                state.set(0, StateValue::Int(state.get_i64(0) + 1));
            }
        }
    }

    let app = VirtApp {
        count,
        columns,
        builder: Arc::new(RowBuilder),
    };
    let t0 = Instant::now();
    let mut engine = PingEngine::new(app, 960.0, 680.0);
    let first_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut samples = Vec::with_capacity(20);
    for i in 0..20usize {
        let t = Instant::now();
        let delta = if i % 2 == 0 { 168.0 } else { 112.0 };
        let _ = engine.scroll_virtual(1, delta);
        let _ = engine.touch_down(32.0, 20.0);
        samples.push(t.elapsed().as_secs_f64() * 1_000_000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = samples.iter().sum::<f64>() / (samples.len() as f64);
    (first_ms, mean, percentile_us(&samples, 95))
}

fn bench_virtual_list(count: usize) -> (f64, f64, f64) {
    bench_virtual_container(count, 1)
}

fn bench_virtual_grid(count: usize) -> (f64, f64, f64) {
    bench_virtual_container(count, 4)
}

fn process_cpu_time_ms() -> f64 {
    #[cfg(unix)]
    {
        #[repr(C)]
        struct TimeVal {
            tv_sec: LibcLong,
            tv_usec: LibcSuseconds,
        }
        #[cfg(target_os = "macos")]
        type LibcLong = i64;
        #[cfg(target_os = "macos")]
        type LibcSuseconds = i32;
        #[cfg(target_os = "linux")]
        type LibcLong = i64;
        #[cfg(target_os = "linux")]
        type LibcSuseconds = i64;
        #[repr(C)]
        struct RUsage {
            ru_utime: TimeVal,
            ru_stime: TimeVal,
            ru_pad: [i64; 14],
        }
        extern "C" {
            fn getrusage(who: i32, usage: *mut RUsage) -> i32;
        }
        let mut ru = RUsage {
            ru_utime: TimeVal {
                tv_sec: 0,
                tv_usec: 0,
            },
            ru_stime: TimeVal {
                tv_sec: 0,
                tv_usec: 0,
            },
            ru_pad: [0; 14],
        };
        if unsafe { getrusage(0, &mut ru) } == 0 {
            let u = (ru.ru_utime.tv_sec as f64) * 1000.0 + (ru.ru_utime.tv_usec as f64) / 1000.0;
            let s = (ru.ru_stime.tv_sec as f64) * 1000.0 + (ru.ru_stime.tv_usec as f64) / 1000.0;
            return u + s;
        }
    }
    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        #[derive(Default, Copy, Clone)]
        struct FileTime {
            low: u32,
            high: u32,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn GetProcessTimes(
                h_process: *mut core::ffi::c_void,
                creation: *mut FileTime,
                exit: *mut FileTime,
                kernel: *mut FileTime,
                user: *mut FileTime,
            ) -> i32;
        }
        let mut creation = FileTime::default();
        let mut exit = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();
        if unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut creation,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        } != 0
        {
            let k = ((kernel.high as u64) << 32) | (kernel.low as u64);
            let u = ((user.high as u64) << 32) | (user.low as u64);
            return ((k + u) as f64) / 10_000.0;
        }
    }
    0.0
}

pub fn run_sustained_benchmark(
    app_dir: &Path,
    secs_per_workload: u64,
    json_output: bool,
) -> Result<(), String> {
    use pingnative_renderer::PingEngine;
    use pingnative_runtime::{
        EventId, NativeApp, RenderNode, StateStore, StateValue, VirtualItemBuilder, VirtualKind,
        VirtualSpec,
    };
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let abs_app = app_dir
        .canonicalize()
        .unwrap_or_else(|_| app_dir.to_path_buf());
    let app_subdir = abs_app.join("app");
    if !app_subdir.is_dir() {
        return Err(format!(
            "No app/ directory found under {}",
            abs_app.display()
        ));
    }
    let target = CompileTarget::current_host();
    let manifest = scan_app_dir(&app_subdir).map_err(|e| e.to_string())?;
    let shell_for_routes = crate::desktop_shell::DesktopShellApp::from_app_dir_for_target(
        abs_app.clone(),
        &manifest,
        target,
    )?;
    let shell_for_dash = crate::desktop_shell::DesktopShellApp::from_app_dir_for_target(
        abs_app.clone(),
        &manifest,
        target,
    )?;

    struct WorkloadReport {
        name: &'static str,
        target_hz: u32,
        frames: u64,
        elapsed_ms: f64,
        fps: f64,
        capacity_fps: f64,
        mean_us: f64,
        p50_us: f64,
        p95_us: f64,
        p99_us: f64,
        dropped_frames: u64,
        cpu_ms: f64,
        rss_kib: i64,
    }

    fn measure_loop(name: &'static str, secs: u64, mut step_fn: impl FnMut(u64)) -> WorkloadReport {
        let target_hz = std::env::var("PINGNATIVE_TARGET_FPS")
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(60)
            .clamp(24, 240);
        let dur = Duration::from_secs(secs.max(1));
        let start = Instant::now();
        let cpu_start = process_cpu_time_ms();
        let mut scheduler = pingnative_renderer::MonotonicFrameScheduler::new(target_hz);
        let mut frame_us =
            Vec::with_capacity((secs as usize).saturating_mul((target_hz as usize) + 8));
        let mut dropped = 0u64;
        let mut idx = 0u64;
        while start.elapsed() < dur {
            let f_start = Instant::now();
            step_fn(idx);
            let work_elapsed = f_start.elapsed();
            let metrics = scheduler.pace_frame(work_elapsed, false);
            if metrics.deadline_missed || metrics.compute_overrun {
                dropped += 1;
            }
            frame_us.push(metrics.work_us);
            idx += 1;
        }
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        let cpu_ms = (process_cpu_time_ms() - cpu_start).max(0.0);
        let rss_kib = read_process_rss_kib();
        frame_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mean_us = if frame_us.is_empty() {
            0.0
        } else {
            frame_us.iter().sum::<f64>() / (frame_us.len() as f64)
        };
        let fps = if elapsed_ms > 1.0 {
            (idx as f64) * 1000.0 / elapsed_ms
        } else {
            0.0
        };
        let capacity_fps = if mean_us > 0.1 {
            1_000_000.0 / mean_us
        } else {
            0.0
        };
        WorkloadReport {
            name,
            target_hz,
            frames: idx,
            elapsed_ms,
            fps,
            capacity_fps,
            mean_us,
            p50_us: percentile_us(&frame_us, 50),
            p95_us: percentile_us(&frame_us, 95),
            p99_us: percentile_us(&frame_us, 99),
            dropped_frames: dropped,
            cpu_ms,
            rss_kib,
        }
    }

    let mut reports = Vec::with_capacity(6);

    struct SustListBuilder;
    impl VirtualItemBuilder for SustListBuilder {
        fn render_item(&self, i: usize) -> RenderNode {
            RenderNode::element(10_000 + i as u32, "div", "p-3 border-b bg-white")
                .with_key(format!("sl-{i}"))
                .with_text(format!("Sustained CRM Row #{i}"))
        }
        fn item_key(&self, i: usize) -> String {
            format!("sl-{i}")
        }
    }
    struct SustListApp(Arc<SustListBuilder>);
    impl NativeApp for SustListApp {
        fn init_state(&self, _: &mut StateStore) {}
        fn render(&self, _: &StateStore) -> RenderNode {
            RenderNode::element(1, "div", "p-2").with_children(vec![RenderNode::element(
                2,
                "VirtualList",
                "h-96 w-full",
            )
            .with_virtual(VirtualSpec {
                kind: VirtualKind::List,
                total_count: 50_000,
                estimated_item_size: 48.0,
                overscan: 5,
                horizontal: false,
                columns: 1,
                gap: 4.0,
                end_reached_threshold: 0.2,
                on_end_reached: None,
                scroll_id: 1,
                builder_sig: 50_000,
                sections: Vec::new(),
                builder: self.0.clone(),
            })])
        }
        fn dispatch(&mut self, _: EventId, _: &mut StateStore) {}
    }
    let mut eng_list = PingEngine::new(SustListApp(Arc::new(SustListBuilder)), 960.0, 680.0);
    reports.push(measure_loop("large_list_scroll", secs_per_workload, |i| {
        let dir = if (i / 120).is_multiple_of(2) {
            42.0
        } else {
            -42.0
        };
        let _ = eng_list.scroll_virtual(1, dir);
    }));

    let mut eng_dash = PingEngine::new(shell_for_dash, 960.0, 680.0);
    reports.push(measure_loop("complex_dashboard", secs_per_workload, |i| {
        eng_dash.resize(960.0 + ((i % 4) as f32), 680.0);
    }));

    struct EditApp;
    impl NativeApp for EditApp {
        fn init_state(&self, s: &mut StateStore) {
            s.init_slot(0, StateValue::Text("Search".into()));
        }
        fn render(&self, s: &StateStore) -> RenderNode {
            RenderNode::element(1, "div", "p-4").with_children(vec![RenderNode::element(
                2,
                "input",
                "p-2 border rounded",
            )
            .with_input_slot(0)
            .with_text(s.get_text(0))])
        }
        fn dispatch(&mut self, _: EventId, _: &mut StateStore) {}
    }
    let mut eng_edit = PingEngine::new(EditApp, 800.0, 600.0);
    let _ = eng_edit.touch_down(30.0, 30.0);
    reports.push(measure_loop("text_editing", secs_per_workload, |i| {
        if i % 10 == 9 {
            let _ = eng_edit.key_down("Backspace");
        } else {
            let _ = eng_edit.text_input("x");
        }
    }));

    struct SustAnimApp;
    impl NativeApp for SustAnimApp {
        fn init_state(&self, s: &mut StateStore) {
            s.init_slot(0, StateValue::Int(0));
        }
        fn render(&self, s: &StateStore) -> RenderNode {
            let v = s.get_i64(0);
            let mut kids = Vec::with_capacity(200);
            kids.push(
                RenderNode::element(2, "button", "p-2 bg-emerald-600 text-white rounded")
                    .with_text(format!("Tick {v}"))
                    .with_on_click(EventId(1)),
            );
            for k in 0..199u32 {
                kids.push(
                    RenderNode::element(100 + k, "p", "text-xs").with_text(format!("Item {k}")),
                );
            }
            RenderNode::element(1, "div", "flex flex-col p-3").with_children(kids)
        }
        fn dispatch(&mut self, ev: EventId, s: &mut StateStore) {
            if ev == EventId(1) {
                s.set(0, StateValue::Int(s.get_i64(0) + 1));
            }
        }
    }
    let mut eng_anim = PingEngine::new(SustAnimApp, 960.0, 680.0);
    reports.push(measure_loop("animation", secs_per_workload, |_| {
        let _ = eng_anim.touch_down(24.0, 20.0);
    }));

    struct SustImgApp;
    impl NativeApp for SustImgApp {
        fn init_state(&self, s: &mut StateStore) {
            s.init_slot(0, StateValue::Int(0));
        }
        fn render(&self, s: &StateStore) -> RenderNode {
            let v = s.get_i64(0);
            let mut kids = Vec::with_capacity(61);
            kids.push(
                RenderNode::element(2, "button", "p-2 bg-slate-800 text-white")
                    .with_text(format!("Gallery {v}"))
                    .with_on_click(EventId(1)),
            );
            for k in 0..60u32 {
                kids.push(
                    RenderNode::element(100 + k, "img", "w-12 h-12")
                        .with_image_src("/pingnative-badge.png"),
                );
            }
            RenderNode::element(1, "div", "flex flex-col p-2").with_children(kids)
        }
        fn dispatch(&mut self, ev: EventId, s: &mut StateStore) {
            if ev == EventId(1) {
                s.set(0, StateValue::Int(s.get_i64(0) + 1));
            }
        }
    }
    let mut eng_img = PingEngine::new(SustImgApp, 960.0, 680.0);
    reports.push(measure_loop("image_heavy", secs_per_workload, |_| {
        let _ = eng_img.touch_down(20.0, 20.0);
    }));

    let mut eng_nav = PingEngine::new(shell_for_routes, 960.0, 680.0);
    let routes = ["/", "/customers", "/dashboard", "/login"];
    reports.push(measure_loop(
        "navigation_transitions",
        secs_per_workload,
        |i| {
            eng_nav
                .host
                .state
                .nav_push(routes[(i as usize) % routes.len()].to_string());
            eng_nav.relayout();
        },
    ));

    if json_output {
        let entries: Vec<String> = reports
            .iter()
            .map(|r| {
                format!(
                    "{{\"workload\":{},\"targetHz\":{},\"frames\":{},\"elapsedMs\":{:.2},\"fps\":{:.2},\"capacityFps\":{:.1},\"meanUs\":{:.1},\"p50Us\":{:.1},\"p95Us\":{:.1},\"p99Us\":{:.1},\"droppedFrames\":{},\"cpuMs\":{:.2},\"rssKib\":{}}}",
                    json_escape_str(r.name),
                    r.target_hz,
                    r.frames,
                    r.elapsed_ms,
                    r.fps,
                    r.capacity_fps,
                    r.mean_us,
                    r.p50_us,
                    r.p95_us,
                    r.p99_us,
                    r.dropped_frames,
                    r.cpu_ms,
                    r.rss_kib
                )
            })
            .collect();
        println!(
            "{{\"secsPerWorkload\":{},\"workloads\":[{}]}}",
            secs_per_workload,
            entries.join(",")
        );
    } else {
        println!("PingNative Sustained Benchmark Report ({secs_per_workload}s per workload):");
        for r in &reports {
            println!(
                "  {:<22} target={}Hz frames={:<5} cadence={:.2}fps cap={:.0}fps mean={:.1}us p50={:.1}us p95={:.1}us p99={:.1}us dropped={} cpu={:.1}ms rss={}KiB",
                r.name, r.target_hz, r.frames, r.fps, r.capacity_fps, r.mean_us, r.p50_us, r.p95_us, r.p99_us, r.dropped_frames, r.cpu_ms, r.rss_kib
            );
        }
    }
    Ok(())
}

fn bench_synthetic_text_input_and_scroll() -> (f64, f64) {
    use pingnative_renderer::PingEngine;
    use pingnative_runtime::{EventId, NativeApp, RenderNode, StateStore, StateValue};
    use std::time::Instant;

    struct InputScrollApp;
    impl NativeApp for InputScrollApp {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Text(String::new()));
        }
        fn render(&self, state: &StateStore) -> RenderNode {
            let q = state.get_text(0);
            let mut rows = Vec::with_capacity(121);
            rows.push(
                RenderNode::element(2, "input", "p-3 border rounded bg-white text-sm")
                    .with_input_slot(0)
                    .with_on_change(EventId(1))
                    .with_placeholder("Search")
                    .with_text(q),
            );
            for idx in 0..120u32 {
                rows.push(
                    RenderNode::element(100 + idx, "p", "p-2 text-xs text-slate-700")
                        .with_text(format!("Scroll Row {idx}")),
                );
            }
            RenderNode::element(1, "div", "flex flex-col p-4 gap-2").with_children(rows)
        }
        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                let cur = state.get_text(0);
                state.set(0, StateValue::Text(cur));
            }
        }
    }

    let mut engine = PingEngine::new(InputScrollApp, 480.0, 640.0);
    let _ = engine.touch_down(30.0, 30.0);
    let mut samples = Vec::with_capacity(40);
    for i in 0..40usize {
        let t = Instant::now();
        if i % 2 == 0 {
            let _ = engine.text_input("a");
        } else {
            let _ = engine.scroll_by(36.0);
        }
        samples.push(t.elapsed().as_secs_f64() * 1_000_000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = samples.iter().sum::<f64>() / (samples.len() as f64);
    (mean, percentile_us(&samples, 95))
}

fn bench_synthetic_image_heavy_120() -> (f64, f64) {
    use pingnative_renderer::PingEngine;
    use pingnative_runtime::{EventId, NativeApp, RenderNode, StateStore, StateValue};
    use std::time::Instant;

    struct ImageWallApp;
    impl NativeApp for ImageWallApp {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
        }
        fn render(&self, state: &StateStore) -> RenderNode {
            let tick = state.get_i64(0);
            let mut items = Vec::with_capacity(121);
            items.push(
                RenderNode::element(2, "button", "p-2 bg-slate-900 text-white rounded")
                    .with_text(format!("Reload Gallery {tick}"))
                    .with_on_click(EventId(1)),
            );
            for i in 0..120u32 {
                items.push(
                    RenderNode::element(100 + i, "div", "flex flex-row p-2 gap-2 border rounded")
                        .with_children(vec![
                            RenderNode::element(1000 + i, "img", "w-12 h-12 rounded")
                                .with_image_src("/pingnative-badge.png"),
                            RenderNode::element(2000 + i, "p", "text-xs")
                                .with_text(format!("Asset Card #{i}")),
                        ]),
                );
            }
            RenderNode::element(1, "div", "flex flex-col p-3 gap-2").with_children(items)
        }
        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                state.set(0, StateValue::Int(state.get_i64(0) + 1));
            }
        }
    }

    let t0 = Instant::now();
    let mut engine = PingEngine::new(ImageWallApp, 960.0, 680.0);
    let first_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut samples = Vec::with_capacity(20);
    for _ in 0..20usize {
        let t = Instant::now();
        let _ = engine.touch_down(24.0, 20.0);
        samples.push(t.elapsed().as_secs_f64() * 1_000_000.0);
    }
    let mean = samples.iter().sum::<f64>() / (samples.len() as f64);
    (first_ms, mean)
}

fn read_process_rss_kib() -> i64 {
    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        #[derive(Default)]
        #[allow(non_snake_case)]
        struct ProcessMemoryCounters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn K32GetProcessMemoryInfo(
                process: *mut core::ffi::c_void,
                counters: *mut ProcessMemoryCounters,
                cb: u32,
            ) -> i32;
        }
        let mut pmc = ProcessMemoryCounters {
            cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
            ..Default::default()
        };
        if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) } != 0 {
            return (pmc.working_set_size / 1024) as i64;
        }
        0
    }
    #[cfg(target_os = "linux")]
    if let Ok(statm) = fs::read_to_string("/proc/self/statm") {
        if let Some(pages) = statm
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<i64>().ok())
        {
            return pages * 4;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let pid = std::process::id().to_string();
        Command::new("ps")
            .args(["-o", "rss=", "-p", &pid])
            .output()
            .ok()
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .parse::<i64>()
                    .ok()
            })
            .unwrap_or(0)
    }
}

fn bench_extended_1000_session_rss() -> i64 {
    use pingnative_renderer::PingEngine;
    use pingnative_runtime::{EventId, NativeApp, RenderNode, StateStore, StateValue};

    struct SessionApp;
    impl NativeApp for SessionApp {
        fn init_state(&self, state: &mut StateStore) {
            state.init_slot(0, StateValue::Int(0));
        }
        fn render(&self, state: &StateStore) -> RenderNode {
            let n = state.get_i64(0);
            let mut kids = Vec::with_capacity(51);
            kids.push(
                RenderNode::element(2, "button", "p-2 bg-blue-600 text-white rounded")
                    .with_text(format!("Step {n}"))
                    .with_on_click(EventId(1)),
            );
            for i in 0..50u32 {
                kids.push(
                    RenderNode::element(100 + i, "p", "text-xs")
                        .with_text(format!("Session Node {i}: {}", n % 17)),
                );
            }
            RenderNode::element(1, "div", "flex flex-col p-3").with_children(kids)
        }
        fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
            if event == EventId(1) {
                state.set(0, StateValue::Int(state.get_i64(0) + 1));
            }
        }
    }

    let mut engine = PingEngine::new(SessionApp, 960.0, 680.0);
    let rss_before = read_process_rss_kib();
    for _ in 0..1000usize {
        let _ = engine.touch_down(24.0, 20.0);
    }
    let rss_after = read_process_rss_kib();
    rss_after - rss_before
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationSuggestion {
    pub file: String,
    pub kind: String,
    pub severity: String,
    pub description: String,
    pub preview_diff: Option<String>,
}

/// Generates non-destructive migration plans for an existing Next.js project.
pub fn plan_nextjs_migration(app_dir: &Path) -> (CompatibilityReport, Vec<MigrationSuggestion>) {
    let rep = scan_nextjs_app_compatibility(app_dir);
    let mut suggestions = Vec::new();

    if !app_dir.join("pingnative.config.ts").is_file() {
        suggestions.push(MigrationSuggestion {
            file: "pingnative.config.ts".into(),
            kind: "scaffold-config".into(),
            severity: "required".into(),
            description: "Create PingNative configuration referencing packageName, bundleId, and public/fonts.".into(),
            preview_diff: Some("+ export default defineConfig({ appName, targets: [\"web\", \"desktop\", \"android\", \"ios\"] })".into()),
        });
    }
    if !app_dir.join(".pingnative/web-fonts.css").is_file() {
        suggestions.push(MigrationSuggestion {
            file: ".pingnative/web-fonts.css".into(),
            kind: "sync-fonts".into(),
            severity: "recommended".into(),
            description:
                "Generate @font-face CSS from public/fonts for Web parity with native backends."
                    .into(),
            preview_diff: Some("+ /* Auto-generated PingNative Web font faces */".into()),
        });
    }

    for f in &rep.findings {
        match f.area.as_str() {
            "browser-api" if f.item == "localStorage" => {
                suggestions.push(MigrationSuggestion {
                    file: f.file.clone(),
                    kind: "adapter-storage".into(),
                    severity: "action-needed".into(),
                    description: "Replace browser `localStorage` with cross-platform `stor` from `@pingnative/core`.".into(),
                    preview_diff: Some("- localStorage.getItem(k) -> + stor.get(k, \"\")".into()),
                });
            }
            "browser-api" => {
                suggestions.push(MigrationSuggestion {
                    file: f.file.clone(),
                    kind: "adapter-browser".into(),
                    severity: "action-needed".into(),
                    description: f.message.clone(),
                    preview_diff: Some(
                        "+ if (os.isWeb) { ... } else { /* @pingnative/core native adapter */ }"
                            .into(),
                    ),
                });
            }
            "third-party-npm" => {
                suggestions.push(MigrationSuggestion {
                    file: f.file.clone(),
                    kind: "npm-dependency".into(),
                    severity: "warning".into(),
                    description: format!("{} ({})", f.item, f.message),
                    preview_diff: None,
                });
            }
            "app-router-api" => {
                suggestions.push(MigrationSuggestion {
                    file: f.file.clone(),
                    kind: "web-api-separation".into(),
                    severity: "info".into(),
                    description: format!("Keep server route `{}` on Web Next.js; native builds call full HTTPS URLs.", f.item),
                    preview_diff: None,
                });
            }
            "aot-compiler" => {
                suggestions.push(MigrationSuggestion {
                    file: f.file.clone(),
                    kind: "aot-syntax".into(),
                    severity: "error".into(),
                    description: format!("[{}] {}", f.item, f.message),
                    preview_diff: None,
                });
            }
            _ => {}
        }
    }

    (rep, suggestions)
}

fn sha256_hex(bytes: &[u8]) -> String {
    pingnative_runtime::security::sha256_hex(bytes)
}

fn write_atomic(path: &Path, content: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("pingnative_tmp");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    fs::write(&tmp_path, content).map_err(|e| e.to_string())?;
    fs::rename(&tmp_path, path).map_err(|e| e.to_string())
}

/// Runs `pingnative migrate`: dry-run by default; requires `--apply --yes` to write changes,
/// and supports `--revert` with SHA-256 backup verification & post-migration edit conflict checks.
pub fn run_migration_assistant(
    app_dir: &Path,
    apply: bool,
    yes: bool,
    revert: bool,
    force: bool,
    json_output: bool,
) -> Result<(), String> {
    let backup_dir = app_dir.join(".pingnative").join("migrate-backup");
    let manifest_path = backup_dir.join("manifest.json");

    if revert {
        if !manifest_path.is_file() {
            return Err(format!(
                "No migration backup manifest found at {}",
                manifest_path.display()
            ));
        }
        let manifest_text = fs::read_to_string(&manifest_path).map_err(|e| e.to_string())?;
        let parsed = pingnative_runtime::json::parse_json(&manifest_text)
            .map_err(|e| format!("Failed parsing backup manifest: {e}"))?;

        let mut backup_plans: Vec<(String, PathBuf, String, String)> = Vec::new();
        let mut remove_plans: Vec<(String, PathBuf, String)> = Vec::new();
        let mut conflicts: Vec<String> = Vec::new();

        if let pingnative_runtime::StateValue::Object(obj) = parsed {
            if let Some(pingnative_runtime::StateValue::Array(backups)) = obj.get("backups") {
                for entry in backups {
                    if let pingnative_runtime::StateValue::Object(b) = entry {
                        let rel = b.get("relPath").map(|v| v.display()).unwrap_or_default();
                        let bak_file = b.get("backupFile").map(|v| v.display()).unwrap_or_default();
                        let orig_hash = b
                            .get("originalSha256")
                            .map(|v| v.display())
                            .unwrap_or_default();
                        let mig_hash = b
                            .get("migratedSha256")
                            .map(|v| v.display())
                            .unwrap_or_default();
                        if rel.is_empty() || bak_file.is_empty() {
                            continue;
                        }
                        let dest = app_dir.join(&rel);
                        let bak_path = backup_dir.join(&bak_file);
                        let orig_bytes = fs::read(&bak_path).map_err(|e| e.to_string())?;
                        if !orig_hash.is_empty() && sha256_hex(&orig_bytes) != orig_hash {
                            return Err(format!(
                                "INTEGRITY_ERROR: Backup file `{}` failed SHA-256 verification.",
                                bak_path.display()
                            ));
                        }
                        if !force && !mig_hash.is_empty() && dest.is_file() {
                            let cur_bytes = fs::read(&dest).map_err(|e| e.to_string())?;
                            if sha256_hex(&cur_bytes) != mig_hash {
                                conflicts.push(rel.clone());
                            }
                        }
                        backup_plans.push((rel, dest, bak_file, orig_hash));
                    }
                }
            }
            if let Some(pingnative_runtime::StateValue::Array(created)) =
                obj.get("createdExclusively")
            {
                for c in created {
                    let (rel, exp_hash) = match c {
                        pingnative_runtime::StateValue::Object(co) => (
                            co.get("relPath").map(|v| v.display()).unwrap_or_default(),
                            co.get("createdSha256")
                                .map(|v| v.display())
                                .unwrap_or_default(),
                        ),
                        other => (other.display(), String::new()),
                    };
                    if rel.is_empty() {
                        continue;
                    }
                    let p = app_dir.join(&rel);
                    if p.is_file() && !force && !exp_hash.is_empty() {
                        let cur_bytes = fs::read(&p).map_err(|e| e.to_string())?;
                        if sha256_hex(&cur_bytes) != exp_hash {
                            conflicts.push(rel.clone());
                        }
                    }
                    remove_plans.push((rel, p, exp_hash));
                }
            }
        }

        if !conflicts.is_empty() {
            return Err(format!(
                "CONFLICT: Refusing to overwrite post-migration developer edits in [{}]. Pass `--revert --force` to overwrite.",
                conflicts.join(", ")
            ));
        }

        let mut restored = Vec::new();
        for (rel, dest, bak_file, _) in backup_plans {
            let orig_bytes = fs::read(backup_dir.join(&bak_file)).map_err(|e| e.to_string())?;
            write_atomic(&dest, &orig_bytes)?;
            restored.push(rel);
        }
        for (rel, p, _) in remove_plans {
            if p.is_file() {
                let _ = fs::remove_file(&p);
                restored.push(format!("removed:{rel}"));
            }
        }
        let _ = fs::remove_dir_all(&backup_dir);
        if json_output {
            let items: Vec<String> = restored.iter().map(|s| json_escape_str(s)).collect();
            println!("{{\"reverted\":true,\"restored\":[{}]}}", items.join(","));
        } else {
            println!(
                "PingNative Migration Revert ({}): restored {} item(s)",
                app_dir.display(),
                restored.len()
            );
            for item in restored {
                println!("  - {item}");
            }
        }
        return Ok(());
    }

    if apply && !yes {
        return Err(
            "Migration refuses to modify files without explicit confirmation: pass `--apply --yes` (or omit `--apply` for dry-run)."
                .into(),
        );
    }

    let (rep, suggestions) = plan_nextjs_migration(app_dir);
    let mut written_files = Vec::new();
    if apply && yes {
        fs::create_dir_all(&backup_dir).map_err(|e| e.to_string())?;
        let mut created_json: Vec<String> = Vec::new();
        let mut backups_json: Vec<String> = Vec::new();

        // 1. Create starter pingnative.config.ts when absent (tracked with SHA-256 for `--revert`)
        let cfg_path = app_dir.join("pingnative.config.ts");
        if !cfg_path.is_file() {
            let starter = format!(
                "import {{ defineConfig }} from \"@pingnative/core\";\n\nexport default defineConfig({{\n  appName: \"{}\",\n  packageName: \"dev.pingnative.app\",\n  bundleId: \"dev.pingnative.app\",\n  targets: [\"web\", \"desktop\", \"android\", \"ios\"],\n  native: {{\n    renderer: \"skia\",\n    fonts: {{ directory: \"public/fonts\" }},\n  }},\n}});\n",
                rep.app_name.replace('"', "")
            );
            let starter_hash = sha256_hex(starter.as_bytes());
            write_atomic(&cfg_path, starter.as_bytes())?;
            created_json.push(format!(
                "{{\"relPath\":\"pingnative.config.ts\",\"createdSha256\":{}}}",
                json_escape_str(&starter_hash)
            ));
            written_files.push("pingnative.config.ts".into());
        }

        // 2. Safely rewrite direct `localStorage` calls to `stor` with SHA-256-hashed backups
        let mut touched_rel_files = BTreeSet::new();
        for s in &suggestions {
            if s.kind == "adapter-storage" && (s.file.ends_with(".tsx") || s.file.ends_with(".ts"))
            {
                touched_rel_files.insert(s.file.clone());
            }
        }
        for (idx, rel) in touched_rel_files.iter().enumerate() {
            let abs = app_dir.join(rel);
            let Ok(orig) = fs::read_to_string(&abs) else {
                continue;
            };
            if !orig.contains("localStorage.") {
                continue;
            }
            let transformed_body = rewrite_local_storage_calls(&orig);
            if transformed_body == orig {
                continue;
            }
            let backup_name = format!("file_{idx}.bak");
            let orig_hash = sha256_hex(orig.as_bytes());
            write_atomic(&backup_dir.join(&backup_name), orig.as_bytes())?;
            let final_src = ensure_stor_import(&transformed_body);
            let mig_hash = sha256_hex(final_src.as_bytes());
            write_atomic(&abs, final_src.as_bytes())?;
            backups_json.push(format!(
                "{{\"relPath\":{},\"backupFile\":{},\"originalSha256\":{},\"migratedSha256\":{}}}",
                json_escape_str(rel),
                json_escape_str(&backup_name),
                json_escape_str(&orig_hash),
                json_escape_str(&mig_hash),
            ));
            written_files.push(rel.clone());
        }

        let manifest_content = format!(
            "{{\"createdExclusively\":[{}],\"backups\":[{}]}}\n",
            created_json.join(","),
            backups_json.join(",")
        );
        write_atomic(&manifest_path, manifest_content.as_bytes())?;

        let report_path = app_dir.join(".pingnative").join("migration-report.json");
        let items_json: Vec<String> = suggestions
            .iter()
            .map(|s| {
                format!(
                    "{{\"file\":{},\"kind\":{},\"severity\":{},\"description\":{}}}",
                    json_escape_str(&s.file),
                    json_escape_str(&s.kind),
                    json_escape_str(&s.severity),
                    json_escape_str(&s.description),
                )
            })
            .collect();
        let content = format!(
            "{{\"dryRun\":false,\"compatibility\":{},\"suggestions\":[{}]}}\n",
            rep.format_json(),
            items_json.join(",")
        );
        write_atomic(&report_path, content.as_bytes())?;
        written_files.push(report_path.display().to_string());
    }

    if json_output {
        let items_json: Vec<String> = suggestions
            .iter()
            .map(|s| {
                format!(
                    "{{\"file\":{},\"kind\":{},\"severity\":{},\"description\":{},\"previewDiff\":{}}}",
                    json_escape_str(&s.file),
                    json_escape_str(&s.kind),
                    json_escape_str(&s.severity),
                    json_escape_str(&s.description),
                    s.preview_diff
                        .as_deref()
                        .map(json_escape_str)
                        .unwrap_or_else(|| "null".into()),
                )
            })
            .collect();
        let written_json: Vec<String> = written_files.iter().map(|s| json_escape_str(s)).collect();
        println!(
            "{{\"dryRun\":{},\"app\":{},\"suggestions\":[{}],\"writtenFiles\":[{}]}}",
            !(apply && yes),
            json_escape_str(&rep.app_name),
            items_json.join(","),
            written_json.join(",")
        );
        return Ok(());
    }

    println!(
        "PingNative Migration Assistant ({}) [{}]",
        app_dir.display(),
        if apply && yes { "APPLY" } else { "DRY-RUN" }
    );
    println!(
        "  Scanned {} route(s), {} layout(s), {} API handler(s)",
        rep.routes_count,
        rep.layouts_count,
        rep.api_routes.len()
    );
    if suggestions.is_empty() {
        println!("  No migration changes needed.");
    } else {
        println!("  Suggestions ({}):", suggestions.len());
        for s in &suggestions {
            println!(
                "    [{}] {} ({}) — {}",
                s.severity, s.file, s.kind, s.description
            );
            if let Some(diff) = &s.preview_diff {
                println!("      preview: {diff}");
            }
        }
    }
    if !written_files.is_empty() {
        println!("  Written (reversible via `--revert`):");
        for w in written_files {
            println!("    - {w}");
        }
    }
    Ok(())
}

fn rewrite_local_storage_calls(src: &str) -> String {
    let mut out = src
        .replace("localStorage.setItem(", "stor.set(")
        .replace("localStorage.removeItem(", "stor.remove(")
        .replace("localStorage.clear()", "stor.clear()");
    // Rewrite localStorage.getItem(expr) -> stor.getString(expr, "") safely when balanced
    while let Some(idx) = out.find("localStorage.getItem(") {
        let start = idx + "localStorage.getItem(".len();
        let bytes = out.as_bytes();
        let mut depth = 1usize;
        let mut i = start;
        let mut close_idx = None;
        while i < bytes.len() {
            match bytes[i] {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        close_idx = Some(i);
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        let Some(end) = close_idx else {
            break;
        };
        let inner = out[start..end].trim().to_string();
        let replacement = format!("stor.getString({inner}, \"\")");
        out.replace_range(idx..=end, &replacement);
    }
    out
}

fn ensure_stor_import(src: &str) -> String {
    if (src.contains("from \"@pingnative/core\"") || src.contains("from '@pingnative/core'"))
        && src.contains("stor")
    {
        return src.to_string();
    }
    let import_line = "import { stor } from \"@pingnative/core\";\n";
    if let Some(rest) = src.strip_prefix("\"use client\";\n") {
        format!("\"use client\";\n{import_line}{rest}")
    } else if let Some(rest) = src.strip_prefix("'use client';\n") {
        format!("'use client';\n{import_line}{rest}")
    } else {
        format!("{import_line}{src}")
    }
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

    #[test]
    fn scans_virtualized_components_as_supported_aot_route() {
        let tmp = std::env::temp_dir().join(format!("pingnative_scan_virt_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("app")).unwrap();
        let src = r#""use client";
import { VirtualList, VirtualGrid, SectionList } from "@pingnative/core";

export default function VirtualDemo() {
  return (
    <main className="flex flex-col gap-3 p-4">
      <VirtualList
        itemCount={5000}
        estimatedItemSize={44}
        renderItem={(i) => <div className="p-2">{`Row ${i}`}</div>}
      />
      <VirtualGrid
        itemCount={1000}
        columns={3}
        estimatedItemSize={80}
        renderItem={(i) => <div className="p-2">{`Tile ${i}`}</div>}
      />
      <SectionList
        sections={[{ title: "Group", count: 5 }]}
        estimatedItemSize={40}
        renderSectionHeader={(s) => <h2>{s.title}</h2>}
        renderItem={(s, i) => <div>{`${s.title} #${i}`}</div>}
      />
    </main>
  );
}
"#;
        fs::write(tmp.join("app").join("page.tsx"), src).unwrap();
        let rep = scan_nextjs_app_compatibility(&tmp);
        assert_eq!(rep.routes_count, 1);
        assert_eq!(rep.count_by(CompatCategory::Unsupported), 0);
        assert_eq!(rep.count_by(CompatCategory::RequiresAdapter), 0);
        assert_eq!(rep.count_by(CompatCategory::Supported), 1);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn migration_assistant_detects_local_storage_and_supports_reversible_apply_and_revert() {
        let tmp =
            std::env::temp_dir().join(format!("pingnative_migrate_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("app")).unwrap();
        let original_src = "\"use client\";\nexport default function Demo() {\n  const val = localStorage.getItem(\"k\");\n  localStorage.setItem(\"k\", val);\n  return <div>{val}</div>;\n}\n";
        let page_path = tmp.join("app").join("page.tsx");
        fs::write(&page_path, original_src).unwrap();

        let (rep, suggestions) = plan_nextjs_migration(&tmp);
        assert_eq!(rep.routes_count, 1);
        assert!(suggestions.iter().any(|s| s.kind == "adapter-storage"));
        assert!(suggestions.iter().any(|s| s.kind == "scaffold-config"));

        // Applying without `--yes` must fail cleanly and leave app untouched:
        let err = run_migration_assistant(&tmp, true, false, false, false, false).unwrap_err();
        assert!(err.contains("--apply --yes"));
        assert!(!tmp.join(".pingnative/migration-report.json").exists());

        // Dry-run succeeds without writing:
        assert!(run_migration_assistant(&tmp, false, false, false, false, false).is_ok());
        assert!(!tmp.join(".pingnative/migration-report.json").exists());

        // Apply with --yes creates config + rewrites localStorage + records SHA-256 hashes:
        assert!(run_migration_assistant(&tmp, true, true, false, false, false).is_ok());
        assert!(tmp.join("pingnative.config.ts").is_file());
        let manifest =
            fs::read_to_string(tmp.join(".pingnative/migrate-backup/manifest.json")).unwrap();
        assert!(manifest.contains("\"originalSha256\":"));
        assert!(manifest.contains("\"migratedSha256\":"));
        assert!(manifest.contains("\"createdSha256\":"));
        let migrated = fs::read_to_string(&page_path).unwrap();
        assert!(migrated.contains("import { stor } from \"@pingnative/core\";"));
        assert!(migrated.contains("stor.getString(\"k\", \"\")"));
        assert!(migrated.contains("stor.set(\"k\", val)"));
        assert!(!migrated.contains("localStorage."));

        // Simulating a post-migration developer edit must block `--revert` without `--force`:
        fs::write(&page_path, format!("{migrated}\n// dev customization\n")).unwrap();
        let conflict = run_migration_assistant(&tmp, false, false, true, false, false).unwrap_err();
        assert!(conflict.contains("CONFLICT:"));
        assert!(fs::read_to_string(&page_path)
            .unwrap()
            .contains("dev customization"));

        // Explicit `--revert --force` restores exact original file & removes scaffolded config:
        assert!(run_migration_assistant(&tmp, false, false, true, true, false).is_ok());
        assert_eq!(fs::read_to_string(&page_path).unwrap(), original_src);
        assert!(!tmp.join("pingnative.config.ts").exists());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn migration_verifies_across_second_independent_multi_route_project() {
        let tmp =
            std::env::temp_dir().join(format!("pingnative_migrate_proj2_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("app").join("settings")).unwrap();
        let home_src =
            "\"use client\";\nexport default function Home() { return <main>Home</main>; }\n";
        let settings_src = "\"use client\";\nexport default function Settings() {\n  const mode = localStorage.getItem(\"theme\");\n  return <div>{mode}</div>;\n}\n";
        fs::write(tmp.join("app").join("page.tsx"), home_src).unwrap();
        fs::write(
            tmp.join("app").join("settings").join("page.tsx"),
            settings_src,
        )
        .unwrap();

        assert!(run_migration_assistant(&tmp, true, true, false, false, false).is_ok());
        let migrated_settings = fs::read_to_string(tmp.join("app/settings/page.tsx")).unwrap();
        assert!(migrated_settings.contains("stor.getString(\"theme\", \"\")"));

        // Clean untouched revert succeeds without `--force`:
        assert!(run_migration_assistant(&tmp, false, false, true, false, false).is_ok());
        assert_eq!(
            fs::read_to_string(tmp.join("app/settings/page.tsx")).unwrap(),
            settings_src
        );
        assert_eq!(
            fs::read_to_string(tmp.join("app/page.tsx")).unwrap(),
            home_src
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
