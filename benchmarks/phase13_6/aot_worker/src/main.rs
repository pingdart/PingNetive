use pingnative_compiler::{
    compile_tsx_file_for_target_with_semantics, emit_full_app_crate, AppRouteCodegen,
    JsSemanticsMode,
};
use pingnative_runtime::CompileTarget;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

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

fn target_os_from_host() -> CompileTarget {
    if cfg!(target_os = "windows") {
        CompileTarget::Windows
    } else if cfg!(target_os = "macos") {
        CompileTarget::MacOS
    } else {
        CompileTarget::Linux
    }
}

fn find_repo_crates_dir() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .expect("benchmarks/phase13_6/aot_worker should live 3 levels below repo root")
        .join("crates")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!(
            "Usage: aot-worker-136 <page.tsx> [--actions=step_frame,resize:800x600,escape,click:Text]"
        );
        std::process::exit(2);
    }
    let page_path = PathBuf::from(&args[1]);
    let actions_arg = args
        .iter()
        .find_map(|a| a.strip_prefix("--actions="))
        .unwrap_or("");
    let actions_batch = args
        .iter()
        .find_map(|a| a.strip_prefix("--actions-batch="));
    let js_semantics = match args.iter().find_map(|a| a.strip_prefix("--js-semantics=")) {
        None | Some("legacy") => JsSemanticsMode::Legacy,
        Some("heap") => JsSemanticsMode::Heap,
        Some(other) => {
            println!(
                "{{\"ok\":false,\"stage\":\"cli\",\"errorCode\":\"INVALID_SEMANTICS\",\"errorMsg\":{}}}",
                json_esc(&format!("Unknown --js-semantics={other} (expected legacy|heap)"))
            );
            std::process::exit(2);
        }
    };

    let t0 = Instant::now();
    let ir = match compile_tsx_file_for_target_with_semantics(
        &page_path,
        target_os_from_host(),
        js_semantics,
    ) {
        Ok(ir) => ir,
        Err(e) => {
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            println!(
                "{{\"ok\":false,\"stage\":\"compile\",\"compileMs\":{:.2},\"errorCode\":{},\"errorFile\":{},\"errorLine\":{},\"errorMsg\":{}}}",
                ms,
                json_esc(&e.code),
                json_esc(e.file.as_deref().unwrap_or("")),
                e.line,
                json_esc(&e.message)
            );
            return;
        }
    };
    let js_fns = ir.js_bundle.functions.len();

    let work_dir = std::env::temp_dir().join(format!(
        "pn_aot_136_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let crates_dir = find_repo_crates_dir();
    if let Err(e) = emit_full_app_crate(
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
    ) {
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{{\"ok\":false,\"stage\":\"emit\",\"compileMs\":{:.2},\"errorCode\":\"EMIT_ERR\",\"errorMsg\":{}}}",
            ms,
            json_esc(&e.to_string())
        );
        return;
    }

    let manifest = fs::read_to_string(work_dir.join("Cargo.toml")).unwrap_or_default();
    let lib_src = fs::read_to_string(work_dir.join("src/lib.rs")).unwrap_or_default();
    if std::env::var("PN_TRACE_VNODE").is_ok() {
        let _ = fs::write(std::env::temp_dir().join("pn_aot_lib_dump.rs"), &lib_src);
    }
    // Production evaluator exclusion checks
    let runtime_allowed = js_semantics == JsSemanticsMode::Heap || !manifest.contains("pingnative-js-runtime");
    let boundary_clean = runtime_allowed
        && !manifest.contains("pingnative-compiler")
        && !lib_src.contains("IrNativeApp")
        && !lib_src.contains("eval_compiled_js_fn")
        && !lib_src.contains("eval_js_fn_in_frame")
        && !lib_src.contains("JsAotBundle");
    if !boundary_clean {
        println!(
            "{{\"ok\":false,\"stage\":\"boundary\",\"errorCode\":\"BOUNDARY_VIOLATION\",\"errorMsg\":\"Production crate leaked evaluator symbol\"}}"
        );
        let _ = fs::remove_dir_all(&work_dir);
        return;
    }

    let bin_dir = work_dir.join("src/bin");
    let _ = fs::create_dir_all(&bin_dir);
    let mut updated_toml = manifest;
    updated_toml.push_str("\n[[bin]]\nname = \"diff_probe\"\npath = \"src/bin/diff_probe.rs\"\n");
    let _ = fs::write(work_dir.join("Cargo.toml"), updated_toml);
    let _ = fs::write(
        bin_dir.join("diff_probe.rs"),
        r#"use pingnative_renderer::{c_abi::ErasedEngine, layout::LayoutNode, PingEngine};

fn esc(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn collect_texts(node: &pingnative_runtime::RenderNode, out: &mut Vec<String>) {
    if let Some(t) = &node.text {
        if !t.is_empty() {
            out.push(t.clone());
        }
    }
    for ch in &node.children {
        collect_texts(ch, out);
    }
}

fn collect_layout_texts(node: &LayoutNode, out: &mut Vec<String>) {
    if !node.style.display_none {
        if let Some(t) = &node.text {
            if !t.is_empty() {
                out.push(t.clone());
            }
        }
        for ch in &node.children {
            collect_layout_texts(ch, out);
        }
    }
}

fn count_portals(node: &pingnative_runtime::RenderNode) -> usize {
    usize::from(node.portal.is_some())
        + node.children.iter().map(count_portals).sum::<usize>()
}

fn find_click_center(layout: &LayoutNode, needle: &str) -> Option<(f32, f32)> {
    let text_match = layout.text.as_deref().is_some_and(|t| t.contains(needle));
    let id_match = layout.dom_id.as_deref() == Some(needle);
    if (id_match && (layout.on_click.is_some() || layout.tag == "input"))
        || (text_match && layout.on_click.is_some())
    {
        return Some((
            layout.rect.x + layout.rect.width * 0.5,
            layout.rect.y + layout.rect.height * 0.5,
        ));
    }
    for ch in &layout.children {
        if let Some(pt) = find_click_center(ch, needle) {
            return Some(pt);
        }
    }
    None
}

fn main() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
    let actions_raw = std::env::args().nth(1).unwrap_or_default();
    let mut engine = PingEngine::new(pingnative_app_aot::PingNativeMobileApp::new(), 1280.0, 800.0);
    for act in actions_raw.split(',').filter(|s| !s.is_empty()) {
        if act == "step_frame" {
            let _ = engine.step_frame(16.67, 16);
        } else if act == "flush_microtasks" {
            let _ = engine.flush_microtasks();
        } else if let Some(txt) = act.strip_prefix("type:") {
            let _ = engine.text_input(txt);
        } else if let Some(sc) = act.strip_prefix("scroll:") {
            if let Ok(dy) = sc.parse::<f32>() {
                let _ = engine.scroll_by(dy);
            }
        } else if act == "tab" {
            let _ = engine.key_down("Tab");
        } else if let Some(sz) = act.strip_prefix("resize:") {
            let parts: Vec<&str> = sz.split('x').collect();
            if parts.len() == 2 {
                if let (Ok(w), Ok(h)) = (parts[0].parse::<f32>(), parts[1].parse::<f32>()) {
                    engine.resize(w, h);
                }
            }
        } else if act == "escape" {
            let _ = engine.key_down("Escape");
        } else if let Some(key_name) = act.strip_prefix("key:") {
            let _ = engine.key_down(key_name);
        } else if let Some(coords) = act.strip_prefix("pointer_move:") {
            let sep = if coords.contains('x') { 'x' } else { ':' };
            let parts: Vec<&str> = coords.split(sep).collect();
            if parts.len() == 2 {
                if let (Ok(x), Ok(y)) = (parts[0].parse::<f32>(), parts[1].parse::<f32>()) {
                    let _ = engine.pointer_move(x, y);
                }
            }
        } else if let Some(coords) = act.strip_prefix("click_xy:") {
            let sep = if coords.contains('x') { 'x' } else { ':' };
            let parts: Vec<&str> = coords.split(sep).collect();
            if parts.len() == 2 {
                if let (Ok(x), Ok(y)) = (parts[0].parse::<f32>(), parts[1].parse::<f32>()) {
                    let _ = engine.touch_down(x, y);
                }
            }
        } else if let Some(label) = act.strip_prefix("click:") {
            if let Some(layout) = engine.layout().cloned() {
                if let Some((x, y)) = find_click_center(&layout, label) {
                    let _ = engine.touch_down(x, y);
                }
            }
        }
    }
    engine.relayout();
    let mut texts = Vec::new();
    if let Some(layout) = engine.layout() {
        collect_layout_texts(layout, &mut texts);
    } else {
        collect_texts(engine.host.tree(), &mut texts);
    }
    let portals = count_portals(engine.host.tree());
    let a11y = ErasedEngine::accessibility_json(&engine);
    let (vp_w, vp_h, dom_nodes, mo_count) = {
        let b = engine.host.state.browser.lock().unwrap();
        (
            b.viewport.width,
            b.viewport.height,
            b.dom.node_count(),
            b.mutation_observers.observer_count(),
        )
    };
    let j_texts: Vec<String> = texts.iter().map(|s| esc(s)).collect();
    println!(
        "{{\"ok\":true,\"evaluatorExcluded\":true,\"portals\":{},\"vpW\":{},\"vpH\":{},\"domNodes\":{},\"moCount\":{},\"texts\":[{}],\"a11y\":{}}}",
        portals,
        vp_w,
        vp_h,
        dom_nodes,
        mo_count,
        j_texts.join(","),
        a11y
    );
        })
        .unwrap()
        .join()
        .unwrap();
}
"#,
    );

    let shared_target = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join(".aot_target_cache");
    let build = Command::new("cargo")
        .arg("build")
        .arg("--offline")
        .arg("--bin")
        .arg("diff_probe")
        .arg("--target-dir")
        .arg(&shared_target)
        .current_dir(&work_dir)
        .output()
        .expect("run cargo build on generated native binary");

    if !build.status.success() {
        let stderr = String::from_utf8_lossy(&build.stderr);
        let stdout = String::from_utf8_lossy(&build.stdout);
        let e1301 = stderr
            .lines()
            .find(|l| l.contains("PING-E1301") || l.contains("PING-E1306"))
            .unwrap_or("")
            .trim()
            .to_string();
        let stderr_path = work_dir.join("rustc.stderr");
        let stdout_path = work_dir.join("rustc.stdout");
        let _ = fs::write(&stderr_path, stderr.as_ref());
        let _ = fs::write(&stdout_path, stdout.as_ref());
        let source_path = work_dir.join("src/lib.rs");
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{{\"ok\":false,\"stage\":\"rustc\",\"compileMs\":{:.2},\"jsFns\":{},\"errorCode\":{},\"compilerExitCode\":{},\"generatedSourcePath\":{},\"stderrPath\":{},\"stdoutPath\":{},\"stderr\":{},\"stdout\":{}}}",
            ms,
            js_fns,
            json_esc(if e1301.is_empty() { "RUSTC_ERROR" } else { &e1301 }),
            build.status.code().unwrap_or(-1),
            json_esc(&source_path.to_string_lossy()),
            json_esc(&stderr_path.to_string_lossy()),
            json_esc(&stdout_path.to_string_lossy()),
            json_esc(&stderr),
            json_esc(&stdout)
        );
        return;
    }

    let exe_name = if cfg!(target_os = "windows") {
        "diff_probe.exe"
    } else {
        "diff_probe"
    };
    let bin_path = shared_target.join("debug").join(exe_name);
    if let Some(batch_raw) = actions_batch {
        let mut batch_probes = Vec::new();
        for scenario in batch_raw.split(";;") {
            match Command::new(&bin_path).arg(scenario).output() {
                Ok(out) if out.status.success() => {
                    if !out.stderr.is_empty() && std::env::var("PN_TRACE_VNODE").is_ok() {
                        eprint!("=== SCENARIO {} ===\n{}", scenario, String::from_utf8_lossy(&out.stderr));
                    }
                    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    batch_probes.push(format!("{{\"ok\":true,\"probe\":{stdout}}}"));
                }
                Ok(out) => {
                    batch_probes.push(format!(
                        "{{\"ok\":false,\"errorCode\":\"EXIT_{}\",\"stderr\":{}}}",
                        out.status.code().unwrap_or(-1),
                        json_esc(&String::from_utf8_lossy(&out.stderr))
                    ));
                }
                Err(e) => {
                    batch_probes.push(format!(
                        "{{\"ok\":false,\"errorCode\":\"SPAWN_ERR\",\"stderr\":{}}}",
                        json_esc(&e.to_string())
                    ));
                }
            }
        }
        if std::env::var("PN_KEEP_WORK").is_err() { let _ = fs::remove_dir_all(&work_dir); }
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{{\"ok\":true,\"binaryExecuted\":true,\"evaluatorExcluded\":true,\"compileAndRunMs\":{:.2},\"jsFns\":{},\"probes\":[{}]}}",
            ms,
            js_fns,
            batch_probes.join(",")
        );
        return;
    }

    let run = Command::new(&bin_path).arg(actions_arg).output();
    if std::env::var("PN_KEEP_WORK").is_err() { let _ = fs::remove_dir_all(&work_dir); }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;

    match run {
        Ok(out) if out.status.success() => {
            if !out.stderr.is_empty() && std::env::var("PN_TRACE_VNODE").is_ok() {
                eprint!("{}", String::from_utf8_lossy(&out.stderr));
            }
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            println!(
                "{{\"ok\":true,\"binaryExecuted\":true,\"evaluatorExcluded\":true,\"compileAndRunMs\":{:.2},\"jsFns\":{},\"probe\":{}}}",
                ms, js_fns, stdout
            );
        }
        Ok(out) => {
            println!(
                "{{\"ok\":false,\"stage\":\"exec\",\"compileMs\":{:.2},\"errorCode\":\"EXIT_{}\",\"stderr\":{}}}",
                ms,
                out.status.code().unwrap_or(-1),
                json_esc(&String::from_utf8_lossy(&out.stderr))
            );
        }
        Err(e) => {
            println!(
                "{{\"ok\":false,\"stage\":\"exec\",\"compileMs\":{:.2},\"errorCode\":\"SPAWN_ERR\",\"stderr\":{}}}",
                ms,
                json_esc(&e.to_string())
            );
        }
    }
}

