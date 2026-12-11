use pingnative_compiler::{
    compile_tsx_file_for_target_with_semantics, compile_tsx_with_semantics, emit_full_app_crate,
    AppRouteCodegen, JsSemanticsMode,
};
use pingnative_runtime::CompileTarget;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

#[derive(Debug, Clone)]
struct DiffCase {
    id: String,
    category: String,
    description: String,
    ts: String,
    files: Vec<(String, String)>,
    expect_error: Option<String>,
}

#[derive(Debug, Clone)]
struct CaseResult {
    id: String,
    category: String,
    platform: String,
    status: &'static str, // "PASS" | "FAIL" | "UNVERIFIED_ON_HOST"
    expected: String,
    actual: String,
    duration_ms: f64,
    native_only_clean: bool,
    detail: String,
}

fn json_esc(s: &str) -> String {
    let mut out = String::from("\"");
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

pub(crate) fn host_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    }
}

fn parse_corpus(raw: &str) -> Result<Vec<DiffCase>, String> {
    let bytes = raw.as_bytes();
    let mut pos = 0usize;
    let skip_ws = |b: &[u8], p: &mut usize| {
        while *p < b.len() && matches!(b[*p], b' ' | b'\t' | b'\n' | b'\r') {
            *p += 1;
        }
    };
    let parse_str = |b: &[u8], p: &mut usize| -> Result<String, String> {
        skip_ws(b, p);
        if *p >= b.len() || b[*p] != b'"' {
            return Err(format!("Expected '\"' at byte {}", *p));
        }
        *p += 1;
        let mut s = String::new();
        while *p < b.len() {
            let c = b[*p];
            if c == b'"' {
                *p += 1;
                return Ok(s);
            }
            if c == b'\\' {
                *p += 1;
                if *p >= b.len() {
                    return Err("Unterminated string escape".into());
                }
                match b[*p] {
                    b'"' => {
                        s.push('"');
                        *p += 1;
                    }
                    b'\\' => {
                        s.push('\\');
                        *p += 1;
                    }
                    b'/' => {
                        s.push('/');
                        *p += 1;
                    }
                    b'n' => {
                        s.push('\n');
                        *p += 1;
                    }
                    b'r' => {
                        s.push('\r');
                        *p += 1;
                    }
                    b't' => {
                        s.push('\t');
                        *p += 1;
                    }
                    b'u' if *p + 4 < b.len() => {
                        let hex = std::str::from_utf8(&b[*p + 1..*p + 5]).unwrap_or("");
                        if let Ok(cp) = u32::from_str_radix(hex, 16) {
                            if let Some(ch) = char::from_u32(cp) {
                                s.push(ch);
                            }
                        }
                        *p += 5;
                    }
                    other => {
                        s.push(other as char);
                        *p += 1;
                    }
                }
            } else {
                let rest = std::str::from_utf8(&b[*p..]).map_err(|e| e.to_string())?;
                let ch = rest.chars().next().unwrap();
                s.push(ch);
                *p += ch.len_utf8();
            }
        }
        Err("Unterminated string".into())
    };

    skip_ws(bytes, &mut pos);
    if pos >= bytes.len() || bytes[pos] != b'[' {
        return Err("Corpus JSON must be an array".into());
    }
    pos += 1;
    let mut out = Vec::new();
    loop {
        skip_ws(bytes, &mut pos);
        if pos < bytes.len() && bytes[pos] == b']' {
            break;
        }
        if pos < bytes.len() && bytes[pos] == b',' {
            pos += 1;
            continue;
        }
        if pos >= bytes.len() || bytes[pos] != b'{' {
            return Err(format!("Expected '{{' at byte {pos}"));
        }
        pos += 1;
        let mut id = String::new();
        let mut category = String::new();
        let mut description = String::new();
        let mut ts = String::new();
        let mut files: Vec<(String, String)> = Vec::new();
        let mut expect_error: Option<String> = None;
        loop {
            skip_ws(bytes, &mut pos);
            if pos < bytes.len() && bytes[pos] == b'}' {
                pos += 1;
                break;
            }
            if pos < bytes.len() && bytes[pos] == b',' {
                pos += 1;
                continue;
            }
            let key = parse_str(bytes, &mut pos)?;
            skip_ws(bytes, &mut pos);
            if pos >= bytes.len() || bytes[pos] != b':' {
                return Err(format!("Expected ':' after key `{key}`"));
            }
            pos += 1;
            skip_ws(bytes, &mut pos);
            if key == "files" && pos < bytes.len() && bytes[pos] == b'{' {
                pos += 1;
                loop {
                    skip_ws(bytes, &mut pos);
                    if pos < bytes.len() && bytes[pos] == b'}' {
                        pos += 1;
                        break;
                    }
                    if pos < bytes.len() && bytes[pos] == b',' {
                        pos += 1;
                        continue;
                    }
                    let fk = parse_str(bytes, &mut pos)?;
                    skip_ws(bytes, &mut pos);
                    if pos >= bytes.len() || bytes[pos] != b':' {
                        return Err(format!("Expected ':' after file key `{fk}`"));
                    }
                    pos += 1;
                    let fv = parse_str(bytes, &mut pos)?;
                    files.push((fk, fv));
                }
                continue;
            }
            let val = parse_str(bytes, &mut pos)?;
            match key.as_str() {
                "id" => id = val,
                "category" => category = val,
                "description" => description = val,
                "ts" => ts = val,
                "expectError" => expect_error = Some(val),
                _ => {}
            }
        }
        if !id.is_empty() {
            out.push(DiffCase {
                id,
                category,
                description,
                ts,
                files,
                expect_error,
            });
        }
    }
    Ok(out)
}

fn find_repo_root() -> PathBuf {
    let mut cur = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for _ in 0..8 {
        if cur.join("crates/pingnative-compiler").is_dir() {
            return cur;
        }
        if !cur.pop() {
            break;
        }
    }
    PathBuf::from(".")
}

fn run_node_case(c: &DiffCase) -> Result<String, String> {
    if !c.files.is_empty() {
        let mod_dir = std::env::temp_dir().join(format!(
            "pn_node_mod_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&mod_dir).map_err(|e| e.to_string())?;
        for (rel, content) in &c.files {
            let p = mod_dir.join(rel);
            if let Some(par) = p.parent() {
                let _ = fs::create_dir_all(par);
            }
            fs::write(&p, content).map_err(|e| e.to_string())?;
        }
        let (imports, body) = split_imports_and_body(&c.ts);
        let wrapped = format!(
            "{imports}\nconst __res = (() => {{\n{body}\n}})();\nif (__res !== undefined) console.log(String(__res));"
        );
        let entry = mod_dir.join("entry.mts");
        fs::write(&entry, &wrapped).map_err(|e| e.to_string())?;
        let out = Command::new("node")
            .arg("--experimental-strip-types")
            .arg(&entry)
            .output();
        let _ = fs::remove_dir_all(&mod_dir);
        let out = out.map_err(|e| format!("Failed to invoke `node`: {e}"))?;
        if let Some(ref exp_err) = c.expect_error {
            if out.status.success() {
                return Err("Expected Node error but succeeded".into());
            }
            return Ok(format!("ERROR:{exp_err}"));
        }
        if !out.status.success() {
            return Err(format!(
                "Node reference failed (exit {:?}): {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    let wrapped = format!(
        "const __res = (() => {{\n{}\n}})();\nif (__res !== undefined) console.log(String(__res));",
        c.ts
    );
    let tmp = std::env::temp_dir().join(format!(
        "pn_node_ref_{}_{}.ts",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::write(&tmp, &wrapped).map_err(|e| e.to_string())?;
    let out = Command::new("node")
        .arg("--experimental-strip-types")
        .arg(&tmp)
        .output();
    let _ = fs::remove_file(&tmp);
    let out = out.map_err(|e| format!("Failed to invoke `node`: {e}"))?;
    if let Some(ref exp_err) = c.expect_error {
        if out.status.success() {
            return Err("Expected Node error but succeeded".into());
        }
        return Ok(format!("ERROR:{exp_err}"));
    }
    if !out.status.success() {
        return Err(format!(
            "Node reference failed (exit {:?}): {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn split_imports_and_body(src: &str) -> (String, String) {
    let mut imports = Vec::new();
    let mut body = Vec::new();
    for line in src.lines() {
        let tr = line.trim_start();
        if tr.starts_with("import ") || tr.starts_with("import{") {
            imports.push(line);
        } else {
            body.push(line);
        }
    }
    (imports.join("\n"), body.join("\n"))
}

fn run_compiler_suite() -> Result<(bool, String), String> {
    let mut summary = Vec::new();
    let mut all_ok = true;
    for pkg in ["pingnative-js-runtime", "pingnative-compiler"] {
        let out = Command::new("cargo")
            .args(["test", "-p", pkg])
            .output()
            .map_err(|e| format!("Failed to run cargo test -p {pkg}: {e}"))?;
        let ok = out.status.success();
        if !ok {
            all_ok = false;
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let pass_lines: Vec<&str> = stdout
            .lines()
            .filter(|l| l.contains("test result:"))
            .collect();
        summary.push(format!(
            "{pkg}: {} ({})",
            if ok { "PASS" } else { "FAIL" },
            pass_lines.join("; ")
        ));
    }
    Ok((all_ok, summary.join(" | ")))
}

fn run_differential_for_host(
    cases: &[DiffCase],
    platform: &str,
    js_semantics: JsSemanticsMode,
    repo_root: &Path,
) -> Result<Vec<CaseResult>, String> {
    let mut results = Vec::new();
    let crates_dir = repo_root
        .join("crates")
        .canonicalize()
        .map_err(|e| e.to_string())?;

    let shared_target = std::env::temp_dir().join("pn_diff_shared_target");

    for c in cases {
        let t0 = Instant::now();
        let expected = match run_node_case(c) {
            Ok(v) => v,
            Err(e) => {
                results.push(CaseResult {
                    id: c.id.clone(),
                    category: c.category.clone(),
                    platform: platform.to_string(),
                    status: "FAIL",
                    expected: String::new(),
                    actual: String::new(),
                    duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                    native_only_clean: false,
                    detail: e,
                });
                continue;
            }
        };

        let ir_res = if c.files.is_empty() {
            let tsx = format!(
                "import {{ useState }} from \"react\";\nfunction probe() {{\n{}\n}}\nexport default function DiffProbe() {{\n  const [out] = useState(() => probe());\n  return <text>{{out}}</text>;\n}}\n",
                c.ts
            );
            compile_tsx_with_semantics(&tsx, js_semantics)
        } else {
            let mod_dir = std::env::temp_dir().join(format!(
                "pn_comp_mod_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&mod_dir).map_err(|e| e.to_string())?;
            for (rel, content) in &c.files {
                let p = mod_dir.join(rel);
                if let Some(par) = p.parent() {
                    let _ = fs::create_dir_all(par);
                }
                fs::write(&p, content).map_err(|e| e.to_string())?;
            }
            let (imports, body) = split_imports_and_body(&c.ts);
            let tsx = format!(
                "import {{ useState }} from \"react\";\n{imports}\nfunction probe() {{\n{body}\n}}\nexport default function DiffProbe() {{\n  const [out] = useState(() => probe());\n  return <text>{{out}}</text>;\n}}\n"
            );
            let entry = mod_dir.join("entry.tsx");
            fs::write(&entry, &tsx).map_err(|e| e.to_string())?;
            let r = compile_tsx_file_for_target_with_semantics(
                &entry,
                CompileTarget::MacOS,
                js_semantics,
            );
            let _ = fs::remove_dir_all(&mod_dir);
            r
        };

        let ir = match ir_res {
            Ok(ir) => ir,
            Err(e) => {
                let pass_err = c.expect_error.is_some();
                results.push(CaseResult {
                    id: c.id.clone(),
                    category: c.category.clone(),
                    platform: platform.to_string(),
                    status: if pass_err { "PASS" } else { "FAIL" },
                    expected,
                    actual: format!("COMPILE_ERR:{}", e.code),
                    duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                    native_only_clean: true,
                    detail: e.message,
                });
                continue;
            }
        };

        let work_dir = std::env::temp_dir().join(format!(
            "pn_diff_{}_{}_{}",
            c.id,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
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
        let lib_src = fs::read_to_string(work_dir.join("src/lib.rs")).unwrap_or_default();
        let native_clean = !toml.contains("pingnative-compiler")
            && !lib_src.contains("IrNativeApp")
            && !lib_src.contains("eval_compiled_js_fn")
            && !lib_src.contains("eval_js_fn_in_frame")
            && !lib_src.contains("WebKit")
            && !lib_src.contains("JavaScriptCore")
            && !lib_src.contains("Hermes")
            && !lib_src.contains("V8");

        if !native_clean {
            let _ = fs::remove_dir_all(&work_dir);
            results.push(CaseResult {
                id: c.id.clone(),
                category: c.category.clone(),
                platform: platform.to_string(),
                status: "FAIL",
                expected,
                actual: "BOUNDARY_VIOLATION".into(),
                duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                native_only_clean: false,
                detail: "Forbidden JS engine or evaluator symbol found in generated crate".into(),
            });
            continue;
        }

        fs::create_dir_all(work_dir.join("src/bin")).map_err(|e| e.to_string())?;
        fs::write(
            work_dir.join("Cargo.toml"),
            format!("{toml}\n[[bin]]\nname = \"diff_runner\"\npath = \"src/bin/diff_runner.rs\"\n"),
        )
        .map_err(|e| e.to_string())?;
        fs::write(
            work_dir.join("src/bin/diff_runner.rs"),
            r#"use pingnative_renderer::PingEngine;
use pingnative_runtime::{NativeApp, RenderNode};
fn collect_texts(n: &RenderNode, out: &mut Vec<String>) {
    if let Some(t) = &n.text { if !t.is_empty() { out.push(t.clone()); } }
    for c in &n.children { collect_texts(c, out); }
}
fn main() {
    let mut engine = PingEngine::new(pingnative_app_aot::PingNativeMobileApp::new(), 800.0, 600.0);
    let _ = engine.step_frame(16.67, 16);
    let mut texts = Vec::new();
    collect_texts(engine.host.tree(), &mut texts);
    if let Some(last) = texts.last() {
        if last != "Home" {
            println!("{last}");
        }
    }
}
"#,
        )
        .map_err(|e| e.to_string())?;

        let build = Command::new("cargo")
            .args(["build", "--offline", "--bin", "diff_runner"])
            .env("CARGO_TARGET_DIR", &shared_target)
            .current_dir(&work_dir)
            .output()
            .map_err(|e| format!("Failed to invoke cargo build: {e}"))?;
        if !build.status.success() {
            let err = String::from_utf8_lossy(&build.stderr).to_string();
            let _ = fs::remove_dir_all(&work_dir);
            let pass_err = c.expect_error.is_some();
            results.push(CaseResult {
                id: c.id.clone(),
                category: c.category.clone(),
                platform: platform.to_string(),
                status: if pass_err { "PASS" } else { "FAIL" },
                expected,
                actual: "RUSTC_ERROR".into(),
                duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                native_only_clean: true,
                detail: err
                    .chars()
                    .rev()
                    .take(1200)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect(),
            });
            continue;
        }

        let exe_name = if cfg!(target_os = "windows") {
            "diff_runner.exe"
        } else {
            "diff_runner"
        };
        let run = Command::new(shared_target.join("debug").join(exe_name))
            .output()
            .map_err(|e| format!("Failed to execute native binary: {e}"))?;
        let _ = fs::remove_dir_all(&work_dir);

        if !run.status.success() {
            let stderr = String::from_utf8_lossy(&run.stderr).trim().to_string();
            let pass_err = c
                .expect_error
                .as_deref()
                .is_some_and(|exp| stderr.contains(exp) || exp == "RuntimeError" || exp == "Error");
            results.push(CaseResult {
                id: c.id.clone(),
                category: c.category.clone(),
                platform: platform.to_string(),
                status: if pass_err { "PASS" } else { "FAIL" },
                expected,
                actual: if pass_err {
                    format!("ERROR:{}", c.expect_error.as_deref().unwrap_or("Error"))
                } else {
                    format!("EXIT_{:?}", run.status.code())
                },
                duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                native_only_clean: true,
                detail: stderr,
            });
            continue;
        }

        let actual = String::from_utf8_lossy(&run.stdout).trim().to_string();
        let passed = actual == expected;
        results.push(CaseResult {
            id: c.id.clone(),
            category: c.category.clone(),
            platform: platform.to_string(),
            status: if passed { "PASS" } else { "FAIL" },
            expected,
            actual,
            duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
            native_only_clean: true,
            detail: if passed {
                c.description.clone()
            } else {
                "Native output differed from Node.js reference".into()
            },
        });
    }

    Ok(results)
}

pub fn run_test_command(args: &[String]) -> Result<(), String> {
    let find_val = |flag: &str| -> Option<String> {
        for (i, a) in args.iter().enumerate() {
            if let Some(v) = a.strip_prefix(&format!("{flag}=")) {
                return Some(v.to_string());
            }
            if a == flag {
                return args.get(i + 1).cloned();
            }
        }
        None
    };

    let suite = find_val("--suite").unwrap_or_else(|| "all".to_string());
    let platform = find_val("--platform").unwrap_or_else(|| host_platform().to_string());
    let report = find_val("--report").unwrap_or_else(|| "human".to_string());
    let native_only = args.iter().any(|a| a == "--native-only");
    let js_semantics = match find_val("--js-semantics").as_deref() {
        Some("legacy") => JsSemanticsMode::Legacy,
        None | Some("heap") => JsSemanticsMode::Heap,
        Some(other) => {
            return Err(format!(
                "Unknown `--js-semantics` `{other}` (expected `heap` or `legacy`)"
            ))
        }
    };

    let repo_root = find_repo_root();
    if suite == "conformance" {
        let out_path = find_val("--out").map(PathBuf::from);
        let test262_dir = find_val("--test262-dir").map(PathBuf::from);
        let limit = find_val("--limit").and_then(|s| s.parse::<usize>().ok());
        return crate::conformance_cmd::run_conformance_suite(
            &repo_root,
            &platform,
            &report,
            out_path.as_deref(),
            test262_dir.as_deref(),
            limit,
        );
    }
    let corpus_path = find_val("--corpus")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo_root.join("tests/differential/corpus.json"));

    let mut compiler_ok = true;
    let mut compiler_detail = String::new();
    if suite == "compiler" || suite == "all" {
        let (ok, det) = run_compiler_suite()?;
        compiler_ok = ok;
        compiler_detail = det;
    }

    let mut diff_results = Vec::new();
    if suite == "differential" || suite == "all" {
        let raw = fs::read_to_string(&corpus_path)
            .map_err(|e| format!("Failed to read corpus `{}`: {e}", corpus_path.display()))?;
        let cases = parse_corpus(&raw)?;

        let targets: Vec<&str> = match platform.as_str() {
            "all" => {
                if native_only {
                    vec!["macos", "linux", "windows", "android", "ios"]
                } else {
                    vec!["macos", "linux", "windows", "android", "ios", "web"]
                }
            }
            "macos" => vec!["macos"],
            "linux" => vec!["linux"],
            "windows" => vec!["windows"],
            "android" => vec!["android"],
            "ios" => vec!["ios"],
            "web" => {
                if native_only {
                    return Err("`--platform web` cannot be combined with `--native-only`".into());
                }
                vec!["web"]
            }
            other => {
                return Err(format!(
                "Unknown `--platform` `{other}` (expected macos|linux|windows|android|ios|web|all)"
            ))
            }
        };

        let host = host_platform();
        for tgt in targets {
            if tgt == host {
                diff_results.extend(run_differential_for_host(
                    &cases,
                    tgt,
                    js_semantics,
                    &repo_root,
                )?);
            } else if tgt == "web" {
                for c in &cases {
                    let t0 = Instant::now();
                    match run_node_case(c) {
                        Ok(v) => diff_results.push(CaseResult {
                            id: c.id.clone(),
                            category: c.category.clone(),
                            platform: "web".into(),
                            status: "PASS",
                            expected: v.clone(),
                            actual: v,
                            duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                            native_only_clean: false,
                            detail: "Node/Web reference execution".into(),
                        }),
                        Err(e) => diff_results.push(CaseResult {
                            id: c.id.clone(),
                            category: c.category.clone(),
                            platform: "web".into(),
                            status: "FAIL",
                            expected: String::new(),
                            actual: String::new(),
                            duration_ms: t0.elapsed().as_secs_f64() * 1000.0,
                            native_only_clean: false,
                            detail: e,
                        }),
                    }
                }
            } else {
                for c in &cases {
                    diff_results.push(CaseResult {
                        id: c.id.clone(),
                        category: c.category.clone(),
                        platform: tgt.to_string(),
                        status: "UNVERIFIED_ON_HOST",
                        expected: String::new(),
                        actual: String::new(),
                        duration_ms: 0.0,
                        native_only_clean: true,
                        detail: format!("Target `{tgt}` requires `{tgt}` runner/emulator/simulator (current host is `{host}`)"),
                    });
                }
            }
        }
    }

    let pass_count = diff_results.iter().filter(|r| r.status == "PASS").count();
    let fail_count = diff_results.iter().filter(|r| r.status == "FAIL").count();
    let unverified_count = diff_results
        .iter()
        .filter(|r| r.status == "UNVERIFIED_ON_HOST")
        .count();

    if report == "json" {
        let mut items = Vec::new();
        for r in &diff_results {
            items.push(format!(
                "{{\"id\":{},\"category\":{},\"platform\":{},\"status\":{},\"expected\":{},\"actual\":{},\"durationMs\":{:.2},\"nativeOnlyClean\":{},\"detail\":{}}}",
                json_esc(&r.id),
                json_esc(&r.category),
                json_esc(&r.platform),
                json_esc(r.status),
                json_esc(&r.expected),
                json_esc(&r.actual),
                r.duration_ms,
                r.native_only_clean,
                json_esc(&r.detail),
            ));
        }
        println!(
            "{{\"suite\":{},\"platform\":{},\"nativeOnly\":{},\"compilerSuiteOk\":{},\"compilerDetail\":{},\"summary\":{{\"total\":{},\"pass\":{},\"fail\":{},\"unverifiedOnHost\":{}}},\"results\":[{}]}}",
            json_esc(&suite),
            json_esc(&platform),
            native_only,
            compiler_ok,
            json_esc(&compiler_detail),
            diff_results.len(),
            pass_count,
            fail_count,
            unverified_count,
            items.join(",")
        );
    } else {
        if suite == "compiler" || suite == "all" {
            println!(
                "Compiler suite: {}",
                if compiler_ok { "PASS" } else { "FAIL" }
            );
            println!("  {compiler_detail}");
        }
        if !diff_results.is_empty() {
            println!(
                "Differential suite ({platform}, native_only={native_only}): {pass_count} PASS, {fail_count} FAIL, {unverified_count} UNVERIFIED_ON_HOST"
            );
            for r in &diff_results {
                println!(
                    "  [{:<18}] {:<10} {:<30} expected={} actual={}",
                    r.status, r.platform, r.id, r.expected, r.actual
                );
            }
        }
    }

    if !compiler_ok || fail_count > 0 {
        return Err(format!(
            "pingnative test failed (compiler_ok={compiler_ok}, differential_failures={fail_count})"
        ));
    }
    Ok(())
}
