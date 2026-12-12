use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use pingnative_compiler::{
    compile_tsx_file_for_target_with_semantics, emit_full_app_crate, AppRouteCodegen,
    JsSemanticsMode,
};
use pingnative_runtime::CompileTarget;

#[derive(Debug, Default)]
struct Test262Meta {
    description: String,
    flags: Vec<String>,
    features: Vec<String>,
    includes: Vec<String>,
    negative_phase: Option<String>,
    negative_type: Option<String>,
}

#[derive(Debug)]
struct ConformanceResult {
    id: String,
    flags: Vec<String>,
    features: Vec<String>,
    status: &'static str, // PASS | FAIL | UNSUPPORTED_FEATURE | UNVERIFIED_ON_HOST
    duration_ms: f64,
    detail: String,
}

fn json_esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn parse_frontmatter(src: &str) -> Test262Meta {
    let mut meta = Test262Meta::default();
    let Some(start) = src.find("/*---") else {
        return meta;
    };
    let rest = &src[start + 5..];
    let Some(end) = rest.find("---*/") else {
        return meta;
    };
    let yaml = &rest[..end];
    let mut in_negative = false;
    for raw_line in yaml.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw_line.len() - raw_line.trim_start().len();
        if indent == 0 {
            in_negative = false;
        }
        if let Some(v) = trimmed.strip_prefix("description:") {
            meta.description = v.trim().trim_matches('"').trim_matches('\'').to_string();
        } else if let Some(v) = trimmed.strip_prefix("flags:") {
            let inner = v.trim().trim_start_matches('[').trim_end_matches(']');
            for item in inner.split(',') {
                let f = item.trim();
                if !f.is_empty() {
                    meta.flags.push(f.to_string());
                }
            }
        } else if let Some(v) = trimmed.strip_prefix("features:") {
            let inner = v.trim().trim_start_matches('[').trim_end_matches(']');
            for item in inner.split(',') {
                let f = item.trim();
                if !f.is_empty() {
                    meta.features.push(f.to_string());
                }
            }
        } else if let Some(v) = trimmed.strip_prefix("includes:") {
            let inner = v.trim().trim_start_matches('[').trim_end_matches(']');
            for item in inner.split(',') {
                let f = item.trim();
                if !f.is_empty() {
                    meta.includes.push(f.to_string());
                }
            }
        } else if trimmed == "negative:" {
            in_negative = true;
        } else if in_negative {
            if let Some(v) = trimmed.strip_prefix("phase:") {
                meta.negative_phase = Some(v.trim().to_string());
            } else if let Some(v) = trimmed.strip_prefix("type:") {
                meta.negative_type = Some(v.trim().to_string());
            }
        }
    }
    meta
}

fn load_unsupported_features(revision_path: &Path) -> Result<(String, BTreeSet<String>), String> {
    let raw = fs::read_to_string(revision_path)
        .map_err(|e| format!("Failed to read `{}`: {e}", revision_path.display()))?;
    let mut pinned = String::from("tc39/test262");
    if let Some(idx) = raw.find("\"pinnedRevision\"") {
        if let Some(colon) = raw[idx..].find(':') {
            let after = raw[idx + colon + 1..].trim_start();
            if let Some(stripped) = after.strip_prefix('"') {
                if let Some(endq) = stripped.find('"') {
                    pinned = stripped[..endq].to_string();
                }
            }
        }
    }
    let mut set = BTreeSet::new();
    if let Some(idx) = raw.find("\"unsupportedFeatures\"") {
        if let Some(open) = raw[idx..].find('[') {
            if let Some(close) = raw[idx + open..].find(']') {
                let arr = &raw[idx + open + 1..idx + open + close];
                for item in arr.split(',') {
                    let s = item.trim().trim_matches('"').trim();
                    if !s.is_empty() {
                        set.insert(s.to_string());
                    }
                }
            }
        }
    }
    Ok((pinned, set))
}

fn collect_test_files(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read `{}`: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_test_files(&p, root, out)?;
        } else if p.extension().and_then(|e| e.to_str()) == Some("js") {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.starts_with('_') && !name.contains("_FIXTURE") {
                out.push(p);
            }
        }
    }
    let _ = root;
    Ok(())
}

fn split_imports_and_body(src: &str) -> (String, String) {
    let mut imports = Vec::new();
    let mut body = Vec::new();
    for line in src.lines() {
        let t = line.trim_start();
        if t.starts_with("import ") || t.starts_with("export ") {
            imports.push(line);
        } else {
            body.push(line);
        }
    }
    (imports.join("\n"), body.join("\n"))
}

pub fn run_conformance_suite(
    repo_root: &Path,
    platform: &str,
    report: &str,
    out_path: Option<&Path>,
    custom_dir: Option<&Path>,
    limit: Option<usize>,
) -> Result<(), String> {
    let conf_dir = repo_root.join("tests/conformance");
    let (pinned_revision, unsupported_set) =
        load_unsupported_features(&conf_dir.join("revision.json"))?;
    let sta_js = fs::read_to_string(conf_dir.join("harness/sta.js"))
        .map_err(|e| format!("Failed to read sta.js: {e}"))?;
    let assert_js = fs::read_to_string(conf_dir.join("harness/assert.js"))
        .map_err(|e| format!("Failed to read assert.js: {e}"))?;

    let tests_root = custom_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| conf_dir.join("tests"));
    let mut files = Vec::new();
    collect_test_files(&tests_root, &tests_root, &mut files)?;
    if let Some(max) = limit {
        files.truncate(max);
    }

    let total_discovered = files.len();
    let mut results = Vec::new();
    let mut unsupported_breakdown: BTreeMap<String, usize> = BTreeMap::new();

    let host = crate::test_cmd::host_platform();
    let shared_target_dir = std::env::temp_dir().join("pn_diff_shared_target");
    let crates_dir = repo_root.join("crates");

    for (idx, file_path) in files.into_iter().enumerate() {
        if total_discovered > 50 && (idx == 0 || (idx + 1) % 100 == 0) {
            eprintln!("[conformance] {}/{} ...", idx + 1, total_discovered);
        }
        let rel = file_path
            .strip_prefix(&tests_root)
            .unwrap_or(&file_path)
            .to_string_lossy()
            .replace('\\', "/");
        let raw_src = fs::read_to_string(&file_path)
            .map_err(|e| format!("Failed to read `{}`: {e}", file_path.display()))?;
        let meta = parse_frontmatter(&raw_src);

        let hit_unsupported: Vec<String> = meta
            .features
            .iter()
            .filter(|f| unsupported_set.contains(*f))
            .cloned()
            .collect();
        if !hit_unsupported.is_empty() {
            for f in &hit_unsupported {
                *unsupported_breakdown.entry(f.clone()).or_insert(0) += 1;
            }
            results.push(ConformanceResult {
                id: rel,
                flags: meta.flags,
                features: meta.features,
                status: "UNSUPPORTED_FEATURE",
                duration_ms: 0.0,
                detail: format!(
                    "Explicitly excluded by feature filter: {}",
                    hit_unsupported.join(", ")
                ),
            });
            continue;
        }

        if platform != host {
            results.push(ConformanceResult {
                id: rel,
                flags: meta.flags,
                features: meta.features,
                status: "UNVERIFIED_ON_HOST",
                duration_ms: 0.0,
                detail: format!(
                    "Target `{platform}` requires `{platform}` runner (host is `{host}`)"
                ),
            });
            continue;
        }

        let t0 = Instant::now();
        let is_module = meta.flags.iter().any(|f| f == "module");
        let is_async = meta.flags.iter().any(|f| f == "async");
        let is_strict = meta.flags.iter().any(|f| f == "onlyStrict");
        let is_raw = meta.flags.iter().any(|f| f == "raw");

        let dir = std::env::temp_dir().join(format!(
            "pn_conf_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let src_dir = dir.join("src");
        fs::create_dir_all(&src_dir).map_err(|e| e.to_string())?;

        if is_module {
            if let Some(parent) = file_path.parent() {
                if let Ok(entries) = fs::read_dir(parent) {
                    for ent in entries.flatten() {
                        let p = ent.path();
                        if p.is_file() && p != file_path {
                            let fname = p.file_name().unwrap();
                            let _ = fs::copy(&p, dir.join(fname));
                        }
                    }
                }
            }
        }

        let mut extra_includes = String::new();
        for inc in &meta.includes {
            if inc == "sta.js" || inc == "assert.js" {
                continue;
            }
            let mut inc_path = conf_dir.join("harness").join(inc);
            if !inc_path.is_file() {
                // Walk up from `tests_root` to find upstream `harness/` directory.
                let mut cur = tests_root.clone();
                for _ in 0..6 {
                    let cand = cur.join("harness").join(inc);
                    if cand.is_file() {
                        inc_path = cand;
                        break;
                    }
                    if !cur.pop() {
                        break;
                    }
                }
            }
            if let Ok(content) = fs::read_to_string(&inc_path) {
                extra_includes.push_str(&content);
                extra_includes.push('\n');
            }
        }

        let entry_name = if is_module { "entry.mts" } else { "entry.tsx" };
        let entry_path = dir.join(entry_name);
        let composed = if is_raw {
            format!("import {{ useState }} from \"react\";\nfunction probe() {{\n{raw_src}\n}}\nexport default function ConfProbe() {{ const [out] = useState(() => probe()); return <text>{{out}}</text>; }}\n")
        } else if is_module {
            let (imports, body) = split_imports_and_body(&raw_src);
            format!("import {{ useState }} from \"react\";\n{imports}\nfunction probe() {{\n{sta_js}\n{assert_js}\n{extra_includes}\n{body}\n}}\nexport default function ConfProbe() {{ const [out] = useState(() => probe()); return <text>{{out}}</text>; }}\n")
        } else if is_strict {
            format!("import {{ useState }} from \"react\";\nfunction probe() {{\n\"use strict\";\n{sta_js}\n{assert_js}\n{extra_includes}\n{raw_src}\n}}\nexport default function ConfProbe() {{ const [out] = useState(() => probe()); return <text>{{out}}</text>; }}\n")
        } else {
            format!("import {{ useState }} from \"react\";\nfunction probe() {{\n{sta_js}\n{assert_js}\n{extra_includes}\n{raw_src}\n}}\nexport default function ConfProbe() {{ const [out] = useState(() => probe()); return <text>{{out}}</text>; }}\n")
        };
        fs::write(&entry_path, &composed).map_err(|e| e.to_string())?;

        let compiled = compile_tsx_file_for_target_with_semantics(
            &entry_path,
            CompileTarget::MacOS,
            JsSemanticsMode::Heap,
        );

        let ir = match compiled {
            Ok(c) => c,
            Err(err) => {
                let _ = fs::remove_dir_all(&dir);
                if meta.negative_phase.as_deref() == Some("parse")
                    || meta.negative_phase.as_deref() == Some("resolution")
                {
                    results.push(ConformanceResult {
                        id: rel,
                        flags: meta.flags,
                        features: meta.features,
                        status: "PASS",
                        duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                        detail: format!(
                            "Negative {} error matched ({}): {}",
                            meta.negative_phase.as_deref().unwrap_or("parse"),
                            meta.negative_type.as_deref().unwrap_or("Error"),
                            err.message.lines().next().unwrap_or("")
                        ),
                    });
                } else {
                    results.push(ConformanceResult {
                        id: rel,
                        flags: meta.flags,
                        features: meta.features,
                        status: "FAIL",
                        duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                        detail: format!("Compile error: {} ({})", err.code, err.message),
                    });
                }
                continue;
            }
        };

        if let Err(codegen_err) =
            pingnative_compiler::js_aot::emit_rust_js_bundle_heap(&ir.js_bundle)
        {
            let _ = fs::remove_dir_all(&dir);
            if meta.negative_phase.as_deref() == Some("parse") {
                results.push(ConformanceResult {
                    id: rel,
                    flags: meta.flags,
                    features: meta.features,
                    status: "PASS",
                    duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                    detail: format!(
                        "Negative parse/codegen error matched: {}",
                        codegen_err.lines().next().unwrap_or("")
                    ),
                });
            } else {
                results.push(ConformanceResult {
                    id: rel,
                    flags: meta.flags,
                    features: meta.features,
                    status: "FAIL",
                    duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                    detail: format!("Codegen error: {codegen_err}"),
                });
            }
            continue;
        }

        let work_dir = dir.join("aot_app");
        emit_full_app_crate(
            &[AppRouteCodegen {
                route_path: "/".into(),
                label: "Home".into(),
                aot_ir: Some(ir),
                system_bar: None,
            }],
            "",
            None,
            &work_dir,
            &crates_dir,
        )
        .map_err(|e| e.to_string())?;

        let toml = fs::read_to_string(work_dir.join("Cargo.toml")).unwrap_or_default();
        fs::create_dir_all(work_dir.join("src/bin")).map_err(|e| e.to_string())?;
        fs::write(
            work_dir.join("Cargo.toml"),
            format!("{toml}\n[[bin]]\nname = \"conf_runner\"\npath = \"src/bin/conf_runner.rs\"\n"),
        )
        .map_err(|e| e.to_string())?;
        fs::write(
            work_dir.join("src/bin/conf_runner.rs"),
            r#"use pingnative_renderer::PingEngine;
fn main() {
    let mut engine = PingEngine::new(pingnative_app_aot::PingNativeMobileApp::new(), 800.0, 600.0);
    let _ = engine.step_frame(16.67, 16);
}
"#,
        )
        .map_err(|e| e.to_string())?;

        let build = Command::new("cargo")
            .arg("build")
            .arg("--bin")
            .arg("conf_runner")
            .current_dir(&work_dir)
            .env("CARGO_TARGET_DIR", &shared_target_dir)
            .output()
            .map_err(|e| format!("cargo build failed: {e}"))?;

        if !build.status.success() {
            let err_txt = String::from_utf8_lossy(&build.stderr).to_string();
            let _ = fs::remove_dir_all(&dir);
            if meta.negative_phase.as_deref() == Some("parse") {
                results.push(ConformanceResult {
                    id: rel,
                    flags: meta.flags,
                    features: meta.features,
                    status: "PASS",
                    duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                    detail: "Negative parse/compile error matched".into(),
                });
            } else {
                results.push(ConformanceResult {
                    id: rel,
                    flags: meta.flags,
                    features: meta.features,
                    status: "FAIL",
                    duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                    detail: format!("rustc error: {err_txt}"),
                });
            }
            continue;
        }

        let bin_path = shared_target_dir.join("debug/conf_runner");
        let mut child = Command::new(&bin_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn conf_runner: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(5);
        let timed_out = loop {
            match child.try_wait() {
                Ok(Some(_)) => break false,
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    break true;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(_) => break false,
            }
        };
        let run = child
            .wait_with_output()
            .map_err(|e| format!("Failed to wait conf_runner: {e}"))?;
        let _ = fs::remove_dir_all(&dir);
        if timed_out {
            results.push(ConformanceResult {
                id: rel,
                flags: meta.flags,
                features: meta.features,
                status: "FAIL",
                duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                detail: "Runtime timeout (>5s)".into(),
            });
            continue;
        }

        let stdout = String::from_utf8_lossy(&run.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&run.stderr).trim().to_string();
        let dur = t0.elapsed().as_secs_f64() * 1000.0;

        if meta.negative_phase.as_deref() == Some("runtime") {
            let expected_type = meta.negative_type.as_deref().unwrap_or("Error");
            let ok = !run.status.success()
                && (stderr.contains(expected_type)
                    || stderr.contains("Throw(")
                    || stderr.contains("PING-E1310"));
            results.push(ConformanceResult {
                id: rel,
                flags: meta.flags,
                features: meta.features,
                status: if ok { "PASS" } else { "FAIL" },
                duration_ms: dur,
                detail: if ok {
                    format!("Negative runtime {expected_type} matched")
                } else {
                    format!(
                        "Expected runtime {expected_type}, exit={:?}, stderr={stderr}",
                        run.status.code()
                    )
                },
            });
            continue;
        }

        if meta.negative_phase.is_some() {
            results.push(ConformanceResult {
                id: rel,
                flags: meta.flags,
                features: meta.features,
                status: "FAIL",
                duration_ms: dur,
                detail: format!(
                    "Expected negative {:?} {:?}, but execution succeeded",
                    meta.negative_phase, meta.negative_type
                ),
            });
            continue;
        }

        if !run.status.success() {
            results.push(ConformanceResult {
                id: rel,
                flags: meta.flags,
                features: meta.features,
                status: "FAIL",
                duration_ms: dur,
                detail: format!("Runtime error (exit {:?}): {stderr}", run.status.code()),
            });
            continue;
        }

        if is_async {
            let ok =
                stdout.contains("TEST262_ASYNC_PASS") && !stdout.contains("TEST262_ASYNC_FAIL");
            results.push(ConformanceResult {
                id: rel,
                flags: meta.flags,
                features: meta.features,
                status: if ok { "PASS" } else { "FAIL" },
                duration_ms: dur,
                detail: if ok {
                    meta.description
                } else {
                    format!("Async $DONE did not pass (stdout={stdout})")
                },
            });
        } else {
            results.push(ConformanceResult {
                id: rel,
                flags: meta.flags,
                features: meta.features,
                status: "PASS",
                duration_ms: dur,
                detail: meta.description,
            });
        }
    }

    let selected = results
        .iter()
        .filter(|r| r.status != "UNSUPPORTED_FEATURE")
        .count();
    let pass = results.iter().filter(|r| r.status == "PASS").count();
    let fail = results.iter().filter(|r| r.status == "FAIL").count();
    let unsupported = results
        .iter()
        .filter(|r| r.status == "UNSUPPORTED_FEATURE")
        .count();
    let unverified = results
        .iter()
        .filter(|r| r.status == "UNVERIFIED_ON_HOST")
        .count();

    let mut items = Vec::new();
    for r in &results {
        let flags_json: Vec<String> = r.flags.iter().map(|f| json_esc(f)).collect();
        let feat_json: Vec<String> = r.features.iter().map(|f| json_esc(f)).collect();
        items.push(format!(
            "{{\"id\":{},\"flags\":[{}],\"features\":[{}],\"status\":{},\"durationMs\":{:.2},\"detail\":{}}}",
            json_esc(&r.id),
            flags_json.join(","),
            feat_json.join(","),
            json_esc(r.status),
            r.duration_ms,
            json_esc(&r.detail)
        ));
    }
    let breakdown_json: Vec<String> = unsupported_breakdown
        .iter()
        .map(|(k, v)| format!("{}:{}", json_esc(k), v))
        .collect();

    let json_report = format!(
        "{{\"suite\":\"conformance\",\"pinnedRevision\":{},\"platform\":{},\"summary\":{{\"totalDiscovered\":{},\"selected\":{},\"pass\":{},\"fail\":{},\"unsupportedFeature\":{},\"unverifiedOnHost\":{}}},\"unsupportedFeaturesBreakdown\":{{{}}},\"results\":[{}]}}",
        json_esc(&pinned_revision),
        json_esc(platform),
        total_discovered,
        selected,
        pass,
        fail,
        unsupported,
        unverified,
        breakdown_json.join(","),
        items.join(",")
    );

    if let Some(out) = out_path {
        if let Some(parent) = out.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(out, &json_report)
            .map_err(|e| format!("Failed to write `{}`: {e}", out.display()))?;
    }

    if report == "json" {
        println!("{json_report}");
    } else {
        println!(
            "Conformance suite ({pinned_revision}, {platform}): discovered={total_discovered}, selected={selected}, pass={pass}, fail={fail}, unsupported_feature={unsupported}, unverified={unverified}"
        );
        for r in &results {
            println!("  [{:<19}] {} ({})", r.status, r.id, r.detail);
        }
    }

    if fail > 0 {
        return Err(format!("Conformance suite failed ({fail} failures)"));
    }
    Ok(())
}
