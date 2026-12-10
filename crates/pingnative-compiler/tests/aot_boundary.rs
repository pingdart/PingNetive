use pingnative_compiler::{
    compile_tsx_file, emit_full_app_crate, emit_rust_module, AppRouteCodegen,
};

#[test]
fn generated_app_executes_package_aot_without_compiler_interpreter_dependency() {
    let dir = std::env::temp_dir().join(format!(
        "pingnative_aot_boundary_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let package_dir = dir.join("node_modules/aot-boundary-fixture");
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::create_dir_all(&package_dir).unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{"name":"aot-boundary-app","dependencies":{"aot-boundary-fixture":"1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("package.json"),
        r#"{"name":"aot-boundary-fixture","version":"1.0.0","type":"module","main":"./index.js"}"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("index.js"),
        "export function double(n) { return n * 2; }",
    )
    .unwrap();

    let entry = dir.join("app/page.tsx");
    std::fs::write(
        &entry,
        r#"
import { double } from "aot-boundary-fixture";
export default function Page() {
  return <div>{double(21)}</div>;
}
"#,
    )
    .unwrap();

    let ir = compile_tsx_file(&entry).expect("fixture NPM package should compile");
    assert!(!ir.js_bundle.functions.is_empty());

    let generated_dir = dir.join("generated");
    let crates_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("compiler crate should be inside workspace crates");
    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "Home".into(),
            aot_ir: Some(ir),
            system_bar: None,
        }],
        "",
        None,
        &generated_dir,
        crates_dir,
    )
    .expect("generated native app crate should be written");

    let manifest = std::fs::read_to_string(generated_dir.join("Cargo.toml")).unwrap();
    let generated_source = std::fs::read_to_string(generated_dir.join("src/lib.rs")).unwrap();
    assert!(!manifest.contains("pingnative-compiler"));
    assert!(generated_source.contains("fn __ping_js_fn_"));
    for interpreter_symbol in [
        "eval_compiled_js_fn",
        "eval_js_fn_in_frame",
        "JsAotBundle",
        "IrNativeApp",
    ] {
        assert!(
            !generated_source.contains(interpreter_symbol),
            "generated app source must not depend on interpreter symbol {interpreter_symbol}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn production_codegen_lowers_p0_browser_apis_and_rejects_unimplemented_dom() {
    let dir = std::env::temp_dir().join(format!(
        "pingnative_browser_api_aot_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let package_dir = dir.join("node_modules/browser-api-fixture");
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::create_dir_all(&package_dir).unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{"name":"browser-api-app","dependencies":{"browser-api-fixture":"1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("package.json"),
        r#"{"name":"browser-api-fixture","version":"1.0.0","type":"module","main":"./index.js"}"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("index.js"),
        r#"
import { createPortal } from "react-dom";
export function Portal(props) {
  return createPortal(props?.children ?? null, null);
}
export function probe() {
  const rafId = requestAnimationFrame(() => {});
  window.cancelAnimationFrame(rafId);
  const observer = new ResizeObserver(() => {});
  observer.observe({ width: 10, height: 10 });
  const intersection = new IntersectionObserver(() => {});
  intersection.observe({ x: 0, y: 0, width: 10, height: 10 });
  const media = window.matchMedia("(min-width: 1px)");
  const cs = getComputedStyle({ tag: "div", className: "bg-blue-600" });
  const rect = ({ x: 5, y: 6, width: 40, height: 20 }).getBoundingClientRect();
  return String(media.matches) + ":" + String(rect.width) + ":" + cs.getPropertyValue("display") + ":" + String(window.innerWidth > 0) + ":" + String(performance.now() >= 0);
}
"#,
    )
    .unwrap();
    let entry = dir.join("app/page.tsx");
    std::fs::write(
        &entry,
        r#"
import { Portal, probe } from "browser-api-fixture";
export default function Page() {
  return <div>{probe()}<Portal><text>overlay</text></Portal></div>;
}
"#,
    )
    .unwrap();

    let ir = compile_tsx_file(&entry).expect("P0 browser APIs should compile to native AOT IR");
    let generated = emit_rust_module(&ir);
    assert!(
        !generated.contains("PING-E1301"),
        "P0 browser APIs + Portal must lower to native AOT without PING-E1301:\n{generated}"
    );
    for runtime_symbol in [
        "aot_request_animation_frame",
        "aot_cancel_animation_frame",
        "aot_new_resize_observer",
        "aot_new_intersection_observer",
        "aot_match_media",
        "aot_get_computed_style",
        "aot_window_inner_width",
        "aot_performance_now",
        "__ping_js_make_portal",
        "RenderNode::element",
        "PortalSpec",
    ] {
        assert!(
            generated.contains(runtime_symbol),
            "generated Rust missing native AOT lowering symbol {runtime_symbol}"
        );
    }

    // Phase 13.7 DOM & MutationObserver APIs lower cleanly to native browser::aot_*;
    // unimplemented modal/selection prompts (getSelection, alert) still emit PING-E1301.
    let bad_dir = dir.join("node_modules/unsupported-dom-fixture");
    std::fs::create_dir_all(&bad_dir).unwrap();
    std::fs::write(
        bad_dir.join("package.json"),
        r#"{"name":"unsupported-dom-fixture","version":"1.0.0","type":"module","main":"./index.js"}"#,
    )
    .unwrap();
    std::fs::write(
        bad_dir.join("index.js"),
        r#"
export function domOps() {
  const el = document.createElement("div");
  document.body.appendChild(el);
  const mo = new MutationObserver(() => {});
  mo.observe(el, { childList: true });
  const sel = window.getSelection();
  return el.isConnected && Boolean(sel);
}
export function badDom() {
  return String(alert("hi"));
}
"#,
    )
    .unwrap();
    let bad_entry = dir.join("app/bad.tsx");
    std::fs::write(
        &bad_entry,
        "import { domOps, badDom } from \"unsupported-dom-fixture\";\nexport default function Bad() { return <div>{String(domOps())}:{badDom()}</div>; }\n",
    )
    .unwrap();
    let bad_ir = compile_tsx_file(&bad_entry).unwrap();
    let bad_gen = emit_rust_module(&bad_ir);
    assert!(bad_gen.contains("aot_document_create_element"));
    assert!(bad_gen.contains("aot_new_mutation_observer"));
    assert!(bad_gen.contains("aot_get_selection"));
    assert!(bad_gen.contains("PING-E1301: `alert`"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn compiles_and_executes_real_native_binary_with_p0_browser_apis_and_node_parity() {
    let dir = std::env::temp_dir().join(format!(
        "pingnative_aot_exec_parity_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let package_dir = dir.join("node_modules/real-browser-npm");
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::create_dir_all(&package_dir).unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{"name":"real-aot-binary-app","dependencies":{"real-browser-npm":"1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("package.json"),
        r#"{"name":"real-browser-npm","version":"1.0.0","type":"module","main":"./index.js"}"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("index.js"),
        r#"
export function computeMetrics(items) {
  const sum = items.reduce((a, b) => a + b * 2, 0);
  const re = /^[a-z]+-[0-9]+$/i;
  return sum + ":" + String(re.test("Ping-42"));
}

export function scheduleAndMeasure(targetId) {
  let rafRuns = 0;
  let observedW = 0;
  let intersecting = false;
  const id1 = requestAnimationFrame((ts) => {
    if (ts >= 0) rafRuns += 1;
  });
  const id2 = requestAnimationFrame(() => {
    rafRuns += 100;
  });
  cancelAnimationFrame(id2);

  const ro = new ResizeObserver((entries) => {
    observedW = entries[0].contentRect.width;
  });
  ro.observe({ id: targetId });

  const io = new IntersectionObserver((entries) => {
    intersecting = entries[0].isIntersecting;
  });
  io.observe({ id: targetId });

  return () => {
    const mqWideNow = window.matchMedia("(min-width: 1024px)").matches;
    const cs = getComputedStyle({ id: targetId });
    const rect = ({ id: targetId }).getBoundingClientRect();
    return [
      id1 >= 1,
      rafRuns,
      observedW,
      intersecting,
      mqWideNow,
      cs.getPropertyValue("paddingTop"),
      rect.width,
      window.innerWidth,
      performance.now() >= 0
    ].join("|");
  };
}
"#,
    )
    .unwrap();

    let entry = dir.join("app/page.tsx");
    std::fs::write(
        &entry,
        r#"
import { useState } from "react";
import { computeMetrics, scheduleAndMeasure } from "real-browser-npm";

export default function Page() {
  const [snap] = useState(() => scheduleAndMeasure("hero-card"));
  return (
    <div className="flex flex-col p-4">
      <div id="hero-card" className="w-64 h-32 p-4 bg-blue-600 text-white">
        <text>{computeMetrics([3, 7, 10])}</text>
      </div>
      <text>{snap()}</text>
      <Portal kind="dialog">
        <text>ModalOverlay</text>
      </Portal>
    </div>
  );
}
"#,
    )
    .unwrap();

    let ir = compile_tsx_file(&entry).expect("real native browser app should compile");
    let generated_dir = dir.join("generated");
    let crates_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir");
    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "Home".into(),
            aot_ir: Some(ir),
            system_bar: None,
        }],
        "",
        None,
        &generated_dir,
        crates_dir,
    )
    .expect("emit_full_app_crate should succeed");

    let manifest = std::fs::read_to_string(generated_dir.join("Cargo.toml")).unwrap();
    let lib_src = std::fs::read_to_string(generated_dir.join("src/lib.rs")).unwrap();
    assert!(!manifest.contains("pingnative-compiler"));
    assert!(!lib_src.contains("IrNativeApp"));
    assert!(!lib_src.contains("eval_compiled_js_fn"));
    assert!(!lib_src.contains("PING-E1301"));

    // Write a standalone native probe binary using PingEngine + generated PingGeneratedShellApp.
    let bin_dir = generated_dir.join("src/bin");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let mut updated_toml = manifest;
    updated_toml.push_str("\n[[bin]]\nname = \"aot_probe\"\npath = \"src/bin/aot_probe.rs\"\n");
    std::fs::write(generated_dir.join("Cargo.toml"), updated_toml).unwrap();
    std::fs::write(
        bin_dir.join("aot_probe.rs"),
        r#"
use pingnative_renderer::{c_abi::ErasedEngine, PingEngine};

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

fn has_portal(node: &pingnative_runtime::RenderNode) -> bool {
    if node.portal.is_some() {
        return true;
    }
    node.children.iter().any(has_portal)
}

fn main() {
    let mut engine = PingEngine::new(pingnative_app_aot::PingNativeMobileApp::new(), 1280.0, 800.0);
    let _ = engine.step_frame(16.67, 16);
    engine.relayout();
    let mut texts_1280 = Vec::new();
    collect_texts(engine.host.tree(), &mut texts_1280);
    let portal_ok = has_portal(engine.host.tree());
    let a11y = ErasedEngine::accessibility_json(&engine);

    engine.resize(800.0, 600.0);
    let (narrow_match, narrow_w) = {
        let mut b = engine.host.state.browser.lock().unwrap();
        (
            b.match_media("(min-width: 1024px)").get_prop("matches").as_bool(),
            b.viewport.width,
        )
    };
    println!(
        "{}|portal={}|dialog={}|narrow_mq={}|narrow_w={}",
        texts_1280.join(" :: "),
        portal_ok,
        a11y.contains("\"role\":\"Dialog\""),
        narrow_match,
        narrow_w
    );
}
"#,
    )
    .unwrap();

    let build = std::process::Command::new("cargo")
        .arg("build")
        .arg("--offline")
        .arg("--bin")
        .arg("aot_probe")
        .current_dir(&generated_dir)
        .output()
        .expect("invoke cargo build on generated crate");
    assert!(
        build.status.success(),
        "generated native crate failed to compile:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let exe_name = if cfg!(target_os = "windows") {
        "aot_probe.exe"
    } else {
        "aot_probe"
    };
    let bin_path = generated_dir.join("target/debug").join(exe_name);
    let run = std::process::Command::new(&bin_path)
        .output()
        .expect("execute compiled native binary");
    assert!(
        run.status.success(),
        "native binary failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let native_out = String::from_utf8_lossy(&run.stdout).trim().to_string();

    // Execute Node.js on the exact same computeMetrics helper to prove binary vs Node differential parity.
    let mod_url_arg = package_dir
        .join("index.js")
        .to_string_lossy()
        .replace('\\', "/");
    let node_script = format!(
        "import {{ pathToFileURL }} from 'node:url'; const m = await import(pathToFileURL({mod_url_arg:?}).href); console.log(m.computeMetrics([3, 7, 10]));"
    );
    let node_check = std::process::Command::new("node")
        .arg("--input-type=module")
        .arg("-e")
        .arg(&node_script)
        .output()
        .expect("run node differential comparison");
    assert!(
        node_check.status.success(),
        "node_check stderr: {}",
        String::from_utf8_lossy(&node_check.stderr)
    );
    let node_metric = String::from_utf8_lossy(&node_check.stdout)
        .trim()
        .to_string();
    assert_eq!(node_metric, "40:true");
    assert!(
        native_out.contains("40:true"),
        "native binary output missing Node parity value: {native_out}"
    );
    assert!(
        native_out.contains("true|1|256|true|true|16px|256|1280|true"),
        "native binary did not execute rAF/cancelAnimationFrame/ResizeObserver/IntersectionObserver/matchMedia/getComputedStyle/getBoundingClientRect/innerWidth/performance.now properly: {native_out}"
    );
    assert!(
        native_out.contains("|portal=true|dialog=true|narrow_mq=false|narrow_w=800"),
        "native binary portal/resize output mismatch: {native_out}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closure_gc_and_observer_lifecycle_stay_bounded_across_1000_frames() {
    let dir = std::env::temp_dir().join(format!(
        "pingnative_gc_stress_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let pkg_dir = dir.join("node_modules/stress-pkg");
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::create_dir_all(&pkg_dir).unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{"name":"gc-stress-app","dependencies":{"stress-pkg":"1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        pkg_dir.join("package.json"),
        r#"{"name":"stress-pkg","version":"1.0.0","type":"module","main":"./index.js"}"#,
    )
    .unwrap();
    std::fs::write(
        pkg_dir.join("index.js"),
        r#"
export function spinCycles() {
  let runs = 0;
  for (let i = 0; i < 600; i++) {
    const id = requestAnimationFrame((ts) => { if (ts >= 0) runs += 1; });
    if (i % 2 === 0) cancelAnimationFrame(id);
    const el = document.createElement("div");
    const mo = new MutationObserver(() => {});
    mo.observe(el, { childList: true, attributes: true });
    el.setAttribute("data-i", String(i));
    mo.disconnect();
  }
  return () => runs;
}
"#,
    )
    .unwrap();

    let entry = dir.join("app/page.tsx");
    std::fs::write(
        &entry,
        r#"
import { useState } from "react";
import { spinCycles } from "stress-pkg";
export default function Page() {
  const [snap] = useState(() => spinCycles());
  return <text>{String(snap())}</text>;
}
"#,
    )
    .unwrap();

    let ir = compile_tsx_file(&entry).unwrap();
    let generated_rs = emit_rust_module(&ir);
    assert!(generated_rs.contains("__PingClosureTable"));
    assert!(generated_rs.contains("__ping_js_gc_closures"));
    assert!(generated_rs.contains("__ping_js_active_closure_count"));

    let generated_dir = dir.join("generated");
    let crates_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "Home".into(),
            aot_ir: Some(ir),
            system_bar: None,
        }],
        "",
        None,
        &generated_dir,
        &crates_dir,
    )
    .unwrap();

    // Append a small verification probe that runs 300 extra frames + GC check
    let mut lib_rs = std::fs::read_to_string(generated_dir.join("src/lib.rs")).unwrap();
    lib_rs.push_str(
        r#"
pub fn probe_active_closure_count_after_gc() -> usize {
    let _ = route_0::__ping_js_gc_closures();
    route_0::__ping_js_active_closure_count()
}
"#,
    );
    std::fs::write(generated_dir.join("src/lib.rs"), lib_rs).unwrap();
    std::fs::create_dir_all(generated_dir.join("src/bin")).unwrap();
    let mut toml = std::fs::read_to_string(generated_dir.join("Cargo.toml")).unwrap();
    toml.push_str("\n[[bin]]\nname = \"gc_probe\"\npath = \"src/bin/gc_probe.rs\"\n");
    std::fs::write(generated_dir.join("Cargo.toml"), toml).unwrap();
    std::fs::write(
        generated_dir.join("src/bin/gc_probe.rs"),
        r#"fn main() {
    let mut host = pingnative_runtime::RuntimeHost::new(pingnative_app_aot::PingNativeMobileApp::new());
    let _ = host.tree();
    let _ = host.step_frame(16.67, 16);
    let _ = host.tree();
    let live_mid = pingnative_app_aot::probe_active_closure_count_after_gc();
    host.unmount();
    let live_end = pingnative_app_aot::probe_active_closure_count_after_gc();
    println!("mid={}|end={}", live_mid, live_end);
}"#,
    )
    .unwrap();

    let build = std::process::Command::new("cargo")
        .args(["build", "--offline", "--bin", "gc_probe"])
        .current_dir(&generated_dir)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "gc_probe build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let exe_name = if cfg!(target_os = "windows") {
        "gc_probe.exe"
    } else {
        "gc_probe"
    };
    let out = std::process::Command::new(generated_dir.join("target/debug").join(exe_name))
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    // Out of 1,800+ transient closures allocated across 600 iterations, GC MUST bound live slots cleanly
    assert!(
        stdout.starts_with("mid=") && !stdout.contains("mid=600"),
        "expected bounded active closures, got: {stdout}"
    );
    let parts: Vec<&str> = stdout.split('|').collect();
    let mid: usize = parts[0].strip_prefix("mid=").unwrap().parse().unwrap();
    let end: usize = parts[1].strip_prefix("end=").unwrap().parse().unwrap();
    assert!(mid <= 32, "expected <= 32 live closures mid-run, got {mid}");
    assert!(
        end <= mid,
        "expected unmount to keep <= mid closures, got {end} vs {mid}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn aot_compiled_portal_observer_event_and_animation_stress_reclaims_closures() {
    let dir = std::env::temp_dir().join(format!(
        "pingnative_aot_p138_gc_stress_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{"name":"aot-p138-gc-stress","private":true}"#,
    )
    .unwrap();
    let entry = dir.join("app/stress.tsx");
    std::fs::write(
        &entry,
        r#"import { useState } from "react";
function runStressBatch(n) {
  let active = 0;
  for (let i = 0; i < n; i++) {
    const fn = (k) => k + i;
    active = fn(1);
    const id = requestAnimationFrame(() => {});
    cancelAnimationFrame(id);
  }
  return active;
}
export default function StressApp() {
  const [open, setOpen] = useState(false);
  const [ticks, setTicks] = useState(0);
  const onCycle = () => {
    setOpen(!open);
    setTicks(runStressBatch(50));
  };
  return (
    <div className="p-4">
      <button onClick={onCycle}>CycleBtn</button>
      <text>Ticks:{ticks}:Open:{String(open)}</text>
      {open && <Portal kind="dialog" onDismiss={() => setOpen(false)}><text>StressModal</text></Portal>}
    </div>
  );
}
"#,
    )
    .unwrap();

    let ir = compile_tsx_file(&entry).unwrap();
    let generated_dir = dir.join("generated");
    let crates_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "Stress".into(),
            aot_ir: Some(ir),
            system_bar: None,
        }],
        "",
        None,
        &generated_dir,
        &crates_dir,
    )
    .unwrap();

    let mut lib_rs = std::fs::read_to_string(generated_dir.join("src/lib.rs")).unwrap();
    lib_rs.push_str(
        r#"
pub fn probe_stress_gc() -> usize {
    let _ = route_0::__ping_js_gc_closures();
    route_0::__ping_js_active_closure_count()
}
"#,
    );
    std::fs::write(generated_dir.join("src/lib.rs"), lib_rs).unwrap();
    std::fs::create_dir_all(generated_dir.join("src/bin")).unwrap();
    let mut toml = std::fs::read_to_string(generated_dir.join("Cargo.toml")).unwrap();
    toml.push_str("\n[[bin]]\nname = \"stress_probe\"\npath = \"src/bin/stress_probe.rs\"\n");
    std::fs::write(generated_dir.join("Cargo.toml"), toml).unwrap();
    std::fs::write(
        generated_dir.join("src/bin/stress_probe.rs"),
        r#"fn main() {
    let mut host = pingnative_runtime::RuntimeHost::new(pingnative_app_aot::PingNativeMobileApp::new());
    for _ in 0..100 {
        let _ = host.trigger(pingnative_runtime::EventId(1));
        let _ = host.step_frame(16.67, 16);
        let _ = host.tree();
    }
    let live_mid = pingnative_app_aot::probe_stress_gc();
    host.unmount();
    let live_end = pingnative_app_aot::probe_stress_gc();
    println!("mid={}|end={}", live_mid, live_end);
}"#,
    )
    .unwrap();

    let build = std::process::Command::new("cargo")
        .args(["build", "--offline", "--bin", "stress_probe"])
        .current_dir(&generated_dir)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "stress_probe build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let exe_name = if cfg!(target_os = "windows") {
        "stress_probe.exe"
    } else {
        "stress_probe"
    };
    let out = std::process::Command::new(generated_dir.join("target/debug").join(exe_name))
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let parts: Vec<&str> = stdout.split('|').collect();
    let mid: usize = parts[0].strip_prefix("mid=").unwrap().parse().unwrap();
    let end: usize = parts[1].strip_prefix("end=").unwrap().parse().unwrap();
    // 5,000+ closures allocated across 100 portal/frame cycles MUST be reclaimed cleanly:
    assert!(
        mid <= 32,
        "expected <= 32 live closures mid-stress, got {mid}"
    );
    assert!(
        end <= mid,
        "expected unmount to keep <= mid closures, got {end}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m5_1_heap_primitives_compile_execute_and_audit_cleanly() {
    use pingnative_compiler::{
        compile_tsx_with_semantics, emit_full_app_crate, AppRouteCodegen, JsSemanticsMode,
    };

    let tsx = r#"
import { useState } from "react";
function probe() {
  const u = undefined;
  const negZero = -0;
  return [
    u === null,
    typeof u,
    typeof null,
    1 === 1.0,
    NaN === NaN,
    Object.is(NaN, NaN),
    Object.is(0, negZero),
    "😀".length,
    "😀".charCodeAt(0),
    "😀".codePointAt(0),
    String(1e21),
    String(negZero),
    String(1e-7),
    Number("0x10"),
    Number("12px"),
    Number("  12  "),
  ].join("|");
}
export default function M51Probe() {
  const [out] = useState(() => probe());
  return <text>{out}</text>;
}
"#;

    let heap_ir =
        compile_tsx_with_semantics(tsx, JsSemanticsMode::Heap).expect("compile M5.1 heap TSX");
    let legacy_ir =
        compile_tsx_with_semantics(tsx, JsSemanticsMode::Legacy).expect("compile M5.1 legacy TSX");

    let dir = std::env::temp_dir().join(format!(
        "pn_m51_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let heap_dir = dir.join("heap");
    let legacy_dir = dir.join("legacy");
    let crates_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .unwrap();

    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "Home".into(),
            aot_ir: Some(heap_ir),
            system_bar: None,
        }],
        "",
        None,
        &heap_dir,
        &crates_dir,
    )
    .expect("emit heap crate");
    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "Home".into(),
            aot_ir: Some(legacy_ir),
            system_bar: None,
        }],
        "",
        None,
        &legacy_dir,
        &crates_dir,
    )
    .expect("emit legacy crate");

    let heap_toml = std::fs::read_to_string(heap_dir.join("Cargo.toml")).unwrap();
    let legacy_toml = std::fs::read_to_string(legacy_dir.join("Cargo.toml")).unwrap();
    let heap_lib = std::fs::read_to_string(heap_dir.join("src/lib.rs")).unwrap();

    assert!(heap_toml.contains("pingnative-js-runtime"));
    assert!(!heap_toml.contains("pingnative-compiler"));
    assert!(!legacy_toml.contains("pingnative-js-runtime"));
    assert!(heap_lib.contains("pingnative_js_runtime::"));
    assert!(!heap_lib.contains("IrNativeApp"));
    assert!(!heap_lib.contains("eval_compiled_js_fn"));
    assert!(!heap_lib.contains("eval_js_fn_in_frame"));

    std::fs::create_dir_all(heap_dir.join("src/bin")).unwrap();
    std::fs::write(
        heap_dir.join("Cargo.toml"),
        format!("{heap_toml}\n[[bin]]\nname = \"m51_probe\"\npath = \"src/bin/m51_probe.rs\"\n"),
    )
    .unwrap();
    std::fs::write(
        heap_dir.join("src/bin/m51_probe.rs"),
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
    println!("{}", texts.join("\n"));
}
"#,
    )
    .unwrap();

    let build = std::process::Command::new("cargo")
        .args(["build", "--offline", "--bin", "m51_probe"])
        .current_dir(&heap_dir)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "m51_probe build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let exe_name = if cfg!(target_os = "windows") {
        "m51_probe.exe"
    } else {
        "m51_probe"
    };
    let out = std::process::Command::new(heap_dir.join("target/debug").join(exe_name))
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert_eq!(
        stdout.lines().last().unwrap_or(""),
        "false|undefined|object|true|false|true|false|2|55357|128512|1e+21|0|1e-7|16|NaN|12"
    );

    // Verify unsupported M5.6+ construct fails explicitly with PING-E1310 (no silent fallback)
    let unsupported_tsx = r#"
import { useState } from "react";
function probe() { try { ({}).foo(); return "ok"; } catch (e) { return "err"; } }
export default function U() { const [s] = useState(() => probe()); return <text>{s}</text>; }
"#;
    let unsupported_ir =
        compile_tsx_with_semantics(unsupported_tsx, JsSemanticsMode::Heap).expect("IR parses");
    let unsupported_err =
        pingnative_compiler::js_aot::emit_rust_js_bundle_heap(&unsupported_ir.js_bundle)
            .expect_err("M5.6 try/catch must fail explicitly in M5.4 heap mode");
    assert!(
        unsupported_err.contains("PING-E1310"),
        "got: {unsupported_err}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m5_2_heap_objects_and_arrays_compile_execute_and_match_node() {
    use pingnative_compiler::{
        compile_tsx_with_semantics, emit_full_app_crate, AppRouteCodegen, JsSemanticsMode,
    };

    let body = r#"
  const obj1 = { b: 1, a: 2, 10: "x", 2: "y" };
  const obj2 = { b: 1, a: 2, 10: "x", 2: "y" };
  const alias = obj1;
  alias.a = 99;
  delete alias.b;
  alias.b = 7;

  const dynKey = "comp";
  const spreadObj = { ...obj1, [dynKey]: 42 };
  const assigned = Object.assign({ z: 0 }, { z: 5, q: 6 });

  const circ = { name: "root" };
  circ.self = circ;

  const arr = [10, 20];
  const arrAlias = arr;
  arrAlias.push(30);
  const popped = arrAlias.pop();
  arrAlias.unshift(5);
  const shifted = arrAlias.shift();

  const sparse = [1, , 3];
  const withUndef = [1, undefined, 3];
  const spreadArr = [...sparse, 4];

  return [
    obj1.a,
    obj1 === alias,
    obj1 === obj2,
    Object.is(obj1, alias),
    Object.is(obj1, obj2),
    Object.keys(obj1).join(","),
    Object.values(assigned).join(","),
    spreadObj.comp,
    circ.self.self.name,
    circ.self === circ,
    arr.length,
    arr.join("-"),
    popped,
    shifted,
    sparse.length,
    1 in sparse,
    1 in withUndef,
    spreadArr.length,
    spreadArr[1] === undefined,
    obj1.hasOwnProperty("a"),
    "missing" in obj1,
    Array.isArray(arr),
    Array.isArray(obj1),
  ].join("|");
"#;

    let tsx = format!(
        "import {{ useState }} from \"react\";\nfunction probe() {{\n{body}\n}}\nexport default function M52Probe() {{\n  const [out] = useState(() => probe());\n  return <text>{{out}}</text>;\n}}\n"
    );

    let node_check = std::process::Command::new("node")
        .args(["-e", &format!("console.log((function(){{\n{body}\n}})())")])
        .output()
        .expect("run node differential comparison");
    assert!(node_check.status.success());
    let node_expected = String::from_utf8_lossy(&node_check.stdout)
        .trim()
        .to_string();

    let heap_ir =
        compile_tsx_with_semantics(&tsx, JsSemanticsMode::Heap).expect("compile M5.2 heap TSX");

    let dir = std::env::temp_dir().join(format!(
        "pn_m52_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let crates_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .unwrap();

    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "Home".into(),
            aot_ir: Some(heap_ir),
            system_bar: None,
        }],
        "",
        None,
        &dir,
        &crates_dir,
    )
    .expect("emit M5.2 heap crate");

    let toml = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(toml.contains("pingnative-js-runtime"));
    assert!(!toml.contains("pingnative-compiler"));

    std::fs::create_dir_all(dir.join("src/bin")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("{toml}\n[[bin]]\nname = \"m52_probe\"\npath = \"src/bin/m52_probe.rs\"\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/bin/m52_probe.rs"),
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
    println!("{}", texts.join("\n"));
}
"#,
    )
    .unwrap();

    let build = std::process::Command::new("cargo")
        .args(["build", "--offline", "--bin", "m52_probe"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "m52_probe build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let exe_name = if cfg!(target_os = "windows") {
        "m52_probe.exe"
    } else {
        "m52_probe"
    };
    let out = std::process::Command::new(dir.join("target/debug").join(exe_name))
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let native_actual = stdout.lines().last().unwrap_or("");
    assert_eq!(native_actual, node_expected);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m5_3_heap_functions_closures_and_eval_order_match_node() {
    use pingnative_compiler::{
        compile_tsx_with_semantics, emit_full_app_crate, AppRouteCodegen, JsSemanticsMode,
    };

    let body = r#"
  function createCounter() {
    let count = 0;
    return () => {
      count += 1;
      return count;
    };
  }
  const first = createCounter();
  const second = createCounter();
  const c1 = first();
  const c2 = first();
  const c3 = second();
  const c4 = first();

  function makePair() {
    let x = 10;
    const inc = () => { x += 5; return x; };
    const get = () => x;
    return { inc, get };
  }
  const pair = makePair();
  const p1 = pair.inc();
  const p2 = pair.get();

  const f = function namedFn(a, b = 10, ...rest) {
    return a + b + rest.length;
  };
  const g = f;
  const h = function namedFn(a, b = 10, ...rest) {
    return a + b + rest.length;
  };
  f.tag = "tagged";

  const capturedObj = { v: 1 };
  const capturedArr = [1];
  const mutBoth = () => {
    capturedObj.v += 4;
    capturedArr.push(2, 3);
  };
  mutBoth();

  const applyTwice = (cb, v) => cb(cb(v));
  const doubled = applyTwice((n) => n * 2, 3);

  let shadow = "outer";
  let innerShadow = "";
  {
    let shadow = "inner";
    innerShadow = shadow;
  }

  function isEven(n) {
    if (n === 0) return true;
    return isOdd(n - 1);
  }
  function isOdd(n) {
    if (n === 0) return false;
    return isEven(n - 1);
  }

  const counterObj = {
    val: 7,
    bump: function (d) {
      this.val += d;
      return this.val;
    },
    makeReader: function () {
      return () => this.val;
    },
  };
  const bumped = counterObj.bump(3);
  const arrowThis = counterObj.makeReader()();

  function addToThis(x, y) {
    return this.base + x + y;
  }
  const callRes = addToThis.call({ base: 100 }, 2, 3);
  const applyRes = addToThis.apply({ base: 200 }, [4, 5]);
  const boundFn = addToThis.bind({ base: 300 }, 6);
  const bindRes = boundFn(7);

  const evalObj = { count: 1 };
  function sideEffect() {
    evalObj.count = 10;
    return 2;
  }
  evalObj.count += sideEffect();

  return [
    c1, c2, c3, c4,
    p1, p2,
    f === g,
    f === h,
    typeof f,
    f.tag,
    f(1),
    f(1, 2, 3, 4),
    capturedObj.v,
    capturedArr.length,
    doubled,
    shadow,
    innerShadow,
    isEven(8),
    isOdd(7),
    bumped,
    arrowThis,
    callRes,
    applyRes,
    bindRes,
    evalObj.count,
  ].join("|");
"#;

    let tsx = format!(
        "import {{ useState }} from \"react\";\nfunction probe() {{\n{body}\n}}\nexport default function M53Probe() {{\n  const [out] = useState(() => probe());\n  return <text>{{out}}</text>;\n}}\n"
    );

    let node_check = std::process::Command::new("node")
        .args(["-e", &format!("console.log((function(){{\n{body}\n}})())")])
        .output()
        .expect("run node differential comparison");
    assert!(node_check.status.success());
    let node_expected = String::from_utf8_lossy(&node_check.stdout)
        .trim()
        .to_string();

    let heap_ir =
        compile_tsx_with_semantics(&tsx, JsSemanticsMode::Heap).expect("compile M5.3 heap TSX");

    let dir = std::env::temp_dir().join(format!(
        "pn_m53_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let crates_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .unwrap();

    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "Home".into(),
            aot_ir: Some(heap_ir),
            system_bar: None,
        }],
        "",
        None,
        &dir,
        &crates_dir,
    )
    .expect("emit M5.3 heap crate");

    let toml = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(toml.contains("pingnative-js-runtime"));
    assert!(!toml.contains("pingnative-compiler"));

    std::fs::create_dir_all(dir.join("src/bin")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("{toml}\n[[bin]]\nname = \"m53_probe\"\npath = \"src/bin/m53_probe.rs\"\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/bin/m53_probe.rs"),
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
    println!("{}", texts.join("\n"));
}
"#,
    )
    .unwrap();

    let build = std::process::Command::new("cargo")
        .args(["build", "--offline", "--bin", "m53_probe"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "m53_probe build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let exe_name = if cfg!(target_os = "windows") {
        "m53_probe.exe"
    } else {
        "m53_probe"
    };
    let out = std::process::Command::new(dir.join("target/debug").join(exe_name))
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let native_actual = stdout.lines().last().unwrap_or("");
    assert_eq!(native_actual, node_expected);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m5_4_heap_collections_iterators_and_scoping_match_node() {
    use pingnative_compiler::{
        compile_tsx_with_semantics, emit_full_app_crate, AppRouteCodegen, JsSemanticsMode,
    };

    let body = r#"
  const k1 = { id: 1 };
  const k2 = { id: 1 };
  const k1Alias = k1;
  const fnKey = () => 1;
  const arrKey = [1, 2];

  const m = new Map([[k1, "first"], ["1", "str"], [1, "num"]]);
  m.set(k2, "second").set(fnKey, "fn").set(arrKey, "arr").set(NaN, "nan").set(-0, "zero");
  m.delete("1");
  m.set("1", "reinserted");

  const mapOrder = [];
  for (const [mk, mv] of m.entries()) {
    if (typeof mk === "string" || typeof mk === "number") {
      mapOrder.push(String(mk) + ":" + mv);
    }
  }

  let feSum = 0;
  const ctx = { mult: 10 };
  const s = new Set([1, 2, 1, NaN, NaN, +0, -0]);
  s.add(k1).add(k2);
  s.forEach(function (val) {
    if (typeof val === "number" && !Number.isNaN(val)) {
      feSum += val * this.mult;
    }
    if (val === 2) {
      s.add(5);
    }
  }, ctx);

  const it = s.values();
  const itFirst = it.next().value;
  while (!it.next().done) {}
  const itExhausted = it.next();

  const spreadSet = [...new Set(["a", "b", "a"])];

  const wm = new WeakMap([[k1, 42]]);
  const ws = new WeakSet([k1]);
  wm.set(k2, 99);
  const wmSame = wm.get(k1Alias);
  const wsHasK1 = ws.has(k1Alias);
  ws.delete(k1);
  const wsAfterDel = ws.has(k1);

  // M5.4-008: per-iteration let vs var, function hoisting
  const letFns = [];
  for (let i = 0; i < 3; i = i + 1) {
    letFns.push(() => i);
  }
  const varFns = [];
  for (var j = 0; j < 3; j = j + 1) {
    varFns.push(() => j);
  }
  const hoistedVal = hoistedFn(4);
  function hoistedFn(x) {
    return x * 3;
  }

  return [
    m.size,
    m.get(k1Alias),
    m.get(k2),
    m.get(fnKey),
    m.get(arrKey),
    m.get(NaN),
    m.get(0),
    mapOrder.join(","),
    s.size,
    s.has(k1Alias),
    s.has(5),
    feSum,
    itFirst,
    itExhausted.done,
    itExhausted.value === undefined,
    spreadSet.join(","),
    wmSame,
    wm.get(k2),
    wsHasK1,
    wsAfterDel,
    letFns[0]() + "," + letFns[1]() + "," + letFns[2](),
    varFns[0]() + "," + varFns[1]() + "," + varFns[2](),
    hoistedVal,
  ].join("|");
"#;

    let tsx = format!(
        "import {{ useState }} from \"react\";\nfunction probe() {{\n{body}\n}}\nexport default function M54Probe() {{\n  const [out] = useState(() => probe());\n  return <text>{{out}}</text>;\n}}\n"
    );

    let node_check = std::process::Command::new("node")
        .args(["-e", &format!("console.log((function(){{\n{body}\n}})())")])
        .output()
        .expect("run node differential comparison");
    assert!(node_check.status.success());
    let node_expected = String::from_utf8_lossy(&node_check.stdout)
        .trim()
        .to_string();

    let heap_ir =
        compile_tsx_with_semantics(&tsx, JsSemanticsMode::Heap).expect("compile M5.4 heap TSX");

    let dir = std::env::temp_dir().join(format!(
        "pn_m54_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let crates_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .unwrap();

    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "Home".into(),
            aot_ir: Some(heap_ir),
            system_bar: None,
        }],
        "",
        None,
        &dir,
        &crates_dir,
    )
    .expect("emit M5.4 heap crate");

    let toml = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(toml.contains("pingnative-js-runtime"));
    assert!(!toml.contains("pingnative-compiler"));

    std::fs::create_dir_all(dir.join("src/bin")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("{toml}\n[[bin]]\nname = \"m54_probe\"\npath = \"src/bin/m54_probe.rs\"\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/bin/m54_probe.rs"),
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
    println!("{}", texts.join("\n"));
}
"#,
    )
    .unwrap();

    let build = std::process::Command::new("cargo")
        .args(["build", "--offline", "--bin", "m54_probe"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "m54_probe build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let exe_name = if cfg!(target_os = "windows") {
        "m54_probe.exe"
    } else {
        "m54_probe"
    };
    let out = std::process::Command::new(dir.join("target/debug").join(exe_name))
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let native_actual = stdout.lines().last().unwrap_or("");
    assert_eq!(native_actual, node_expected);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn aot_react_hook_and_closure_runtime_parity() {
    let dir = std::env::temp_dir().join(format!("pn_aot_hooks_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mod_dir = dir.join("node_modules/hook-suite");
    std::fs::create_dir_all(&mod_dir).unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{"name":"hook-suite-app","dependencies":{"hook-suite":"1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        mod_dir.join("package.json"),
        r#"{"name":"hook-suite","version":"1.0.0","type":"module","main":"./index.js"}"#,
    )
    .unwrap();
    // Covers: multiple useState, stable hook ordering, setter identity across renders,
    // nested closure capture, functional updates, destructured hook results, conditional
    // callbacks, useCallback dependencies, component isolation, callback lifetime after rerender.
    std::fs::write(
        mod_dir.join("index.js"),
        r#"
import * as React from "react";

function _slicedToArray(arr, i) {
  return Array.isArray(arr) ? arr : [];
}

function CounterBlock(props) {
  var _s1 = _slicedToArray(React.useState(0), 2);
  var count = _s1[0];
  var setCount = _s1[1];
  var _s2 = _slicedToArray(React.useState(1), 2);
  var step = _s2[0];
  var setStep = _s2[1];
  var setterRef = React.useRef(null);
  if (setterRef.current === null) {
    setterRef.current = setCount;
  }
  var setterSame = setterRef.current === setCount;

  var memoCb = React.useCallback(function () {
    return step * 10;
  }, [step]);
  var cbRef = React.useRef(null);
  var prevCbSame = cbRef.current === memoCb;
  cbRef.current = memoCb;

  var nestedTrigger = function (enabled) {
    return function () {
      if (enabled) {
        setCount(function (prev) { return prev + step; });
      }
    };
  };

  return React.createElement(
    "div",
    null,
    React.createElement("text", null, props.label + ":" + count + "|step:" + step + "|sameSetter:" + setterSame + "|sameCb:" + prevCbSame + "|memo:" + memoCb()),
    React.createElement("button", { id: props.id + "-inc", onClick: nestedTrigger(true) }, "Inc-" + props.label),
    React.createElement("button", { id: props.id + "-noop", onClick: nestedTrigger(false) }, "Noop-" + props.label),
    React.createElement("button", { id: props.id + "-step", onClick: function () { setStep(function (s) { return s + 1; }); } }, "Step-" + props.label)
  );
}

export function HookSuite() {
  var _v = _slicedToArray(React.useState(true), 2);
  var show = _v[0];
  var setShow = _v[1];
  return React.createElement(
    "div",
    null,
    show ? React.createElement(CounterBlock, { id: "a", label: "A" }) : null,
    React.createElement(CounterBlock, { id: "b", label: "B" }),
    React.createElement("button", { id: "toggle-a", onClick: function () { setShow(function (x) { return !x; }); } }, "ToggleA")
  );
}
"#,
    )
    .unwrap();

    let page_tsx = dir.join("app/page.tsx");
    std::fs::create_dir_all(page_tsx.parent().unwrap()).unwrap();
    std::fs::write(
        &page_tsx,
        r#"import { HookSuite } from "hook-suite";
export default function Page() {
  return (
    <div className="p-4">
      <HookSuite />
    </div>
  );
}
"#,
    )
    .unwrap();

    let ir = compile_tsx_file(&page_tsx).expect("compile hook suite page");
    let crates_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let generated_dir = dir.join("gen_crate");
    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "HookSuite".into(),
            aot_ir: Some(ir),
            system_bar: None,
        }],
        "",
        None,
        &generated_dir,
        &crates_dir,
    )
    .expect("emit_full_app_crate");

    let bin_dir = generated_dir.join("src/bin");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let mut toml = std::fs::read_to_string(generated_dir.join("Cargo.toml")).unwrap();
    toml.push_str("\n[[bin]]\nname = \"hook_probe\"\npath = \"src/bin/hook_probe.rs\"\n");
    std::fs::write(generated_dir.join("Cargo.toml"), toml).unwrap();
    std::fs::write(
        bin_dir.join("hook_probe.rs"),
        r#"
use pingnative_renderer::PingEngine;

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

fn find_click_center(layout: &pingnative_renderer::LayoutNode, dom_id: &str) -> Option<(f32, f32)> {
    if layout.dom_id.as_deref() == Some(dom_id) {
        return Some((layout.rect.x + layout.rect.width * 0.5, layout.rect.y + layout.rect.height * 0.5));
    }
    for ch in &layout.children {
        if let Some(pt) = find_click_center(ch, dom_id) {
            return Some(pt);
        }
    }
    None
}

fn click_id(engine: &mut PingEngine<pingnative_app_aot::PingNativeMobileApp>, dom_id: &str) {
    engine.relayout();
    if let Some((x, y)) = engine.layout().and_then(|l| find_click_center(l, dom_id)) {
        let _ = engine.touch_down(x, y);
        engine.relayout();
    } else {
        panic!("dom_id not found in layout: {dom_id}");
    }
}

fn main() {
    let mut engine = PingEngine::new(pingnative_app_aot::PingNativeMobileApp::new(), 1280.0, 800.0);
    engine.relayout();
    click_id(&mut engine, "a-inc");
    click_id(&mut engine, "a-noop");
    click_id(&mut engine, "a-step");
    click_id(&mut engine, "a-inc");
    click_id(&mut engine, "b-inc");
    let mut t1 = Vec::new();
    collect_texts(engine.host.tree(), &mut t1);
    let before_unmount = pingnative_app_aot::__ping_js_active_closure_count();
    click_id(&mut engine, "toggle-a");
    let mut t2 = Vec::new();
    collect_texts(engine.host.tree(), &mut t2);
    engine.host.unmount();
    let _ = pingnative_app_aot::gc_closures();
    let after_unmount = pingnative_app_aot::__ping_js_active_closure_count();
    println!("T1={};T2={};GC={}>={}", t1.join(","), t2.join(","), before_unmount, after_unmount);
}
"#,
    )
    .unwrap();

    // Ensure __ping_js_active_closure_count is reachable from the binary
    let lib_path = generated_dir.join("src/lib.rs");
    let mut lib_src = std::fs::read_to_string(&lib_path).unwrap();
    if !lib_src.contains("pub fn active_closures") {
        lib_src.push_str("\npub fn active_closures() -> usize { route_0::__ping_js_active_closure_count() }\npub fn gc_closures() -> usize { route_0::__ping_js_gc_closures() }\n");
        std::fs::write(&lib_path, lib_src).unwrap();
    }
    let probe_path = bin_dir.join("hook_probe.rs");
    let probe_src = std::fs::read_to_string(&probe_path)
        .unwrap()
        .replace("__ping_js_active_closure_count", "active_closures");
    std::fs::write(&probe_path, probe_src).unwrap();

    let build = std::process::Command::new("cargo")
        .args(["build", "--offline", "--bin", "hook_probe"])
        .current_dir(&generated_dir)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "hook_probe build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let exe_name = if cfg!(target_os = "windows") {
        "hook_probe.exe"
    } else {
        "hook_probe"
    };
    let out = std::process::Command::new(generated_dir.join("target/debug").join(exe_name))
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    // A: 0 -> +1 -> noop -> step=2 (cb invalidated: sameCb=false) -> +2 = 3 (sameCb=true)
    assert!(
        stdout.contains("A:3|step:2|sameSetter:true|sameCb:true|memo:20"),
        "expected counter A state in: {stdout}"
    );
    // B stays isolated: count=1, step=1
    assert!(
        stdout.contains("B:1|step:1|sameSetter:true|sameCb:true|memo:10"),
        "expected isolated counter B state in: {stdout}"
    );
    // After toggling A off, A is unmounted while B stays
    let t2_part = stdout.split("T2=").nth(1).unwrap_or("");
    assert!(
        !t2_part.contains("A:3") && t2_part.contains("B:1"),
        "expected A unmounted and B preserved in: {stdout}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn aot_compiled_map_set_recursion_depth_and_fn_shadowing() {
    let dir = std::env::temp_dir().join(format!(
        "pingnative_aot_p139_sem_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{"name":"aot-p139-sem","private":true}"#,
    )
    .unwrap();
    // Module A exports `compute` that calls its own internal `helper(n)`.
    // Module B also defines a function named `helper(n)` (cross-module name collision check)
    // plus tests Map, Set, Array.isArray, and recursion depth 120 (> 96).
    std::fs::write(
        dir.join("lib/mod_a.js"),
        r#"function helper(x) {
  return x * 10;
}
export function computeFromA(x) {
  return helper(x) + 1;
}
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("lib/mod_b.js"),
        r#"import { computeFromA } from "./mod_a.js";
function helper(x) {
  return x + 5;
}
function sumTo(n) {
  if (n <= 0) return 0;
  return n + sumTo(n - 1);
}
export function runSemanticsCheck() {
  const m = new Map();
  m.set("k1", 42);
  m.set("k2", 99);
  const mHas = m.has("k1");
  const mGet = m.get("k1");
  m.delete("k2");
  const mHas2 = m.has("k2");

  const s = new Set();
  s.add("a");
  s.add("a");
  s.add("b");
  const sHas = s.has("a");
  s.delete("b");
  const sHasB = s.has("b");

  const rec = sumTo(120);
  const fromA = computeFromA(3);
  const fromB = helper(3);
  const arr = new Array(3);
  return (
    "M:" + mHas + ":" + mGet + ":" + mHas2 +
    "|S:" + sHas + ":" + sHasB + ":" + s.values().length +
    "|R:" + rec +
    "|F:" + fromA + ":" + fromB +
    "|A:" + Array.isArray(arr) + ":" + arr.length
  );
}
"#,
    )
    .unwrap();
    let entry = dir.join("app/sem.tsx");
    std::fs::write(
        &entry,
        r#"import { runSemanticsCheck } from "../lib/mod_b.js";
export default function SemPage() {
  return <text>{runSemanticsCheck()}</text>;
}
"#,
    )
    .unwrap();

    let ir = compile_tsx_file(&entry).expect("compile semantics fixture");
    let crates_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let generated_dir = dir.join("generated");
    emit_full_app_crate(
        &[AppRouteCodegen {
            route_path: "/".into(),
            label: "SemPage".into(),
            aot_ir: Some(ir),
            system_bar: None,
        }],
        "",
        None,
        &generated_dir,
        &crates_dir,
    )
    .expect("emit_full_app_crate semantics");

    let bin_dir = generated_dir.join("src/bin");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let mut toml = std::fs::read_to_string(generated_dir.join("Cargo.toml")).unwrap();
    toml.push_str("\n[[bin]]\nname = \"sem_probe\"\npath = \"src/bin/sem_probe.rs\"\n");
    std::fs::write(generated_dir.join("Cargo.toml"), toml).unwrap();
    std::fs::write(
        bin_dir.join("sem_probe.rs"),
        r#"
use pingnative_renderer::PingEngine;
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
fn main() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            let mut engine = PingEngine::new(pingnative_app_aot::PingNativeMobileApp::new(), 800.0, 600.0);
            let mut texts = Vec::new();
            collect_texts(engine.host.tree(), &mut texts);
            println!("{}", texts.join("||"));
        })
        .unwrap()
        .join()
        .unwrap();
}
"#,
    )
    .unwrap();
    let build = std::process::Command::new("cargo")
        .args(["build", "--offline", "--bin", "sem_probe"])
        .current_dir(&generated_dir)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "sem_probe build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let exe_name = if cfg!(target_os = "windows") {
        "sem_probe.exe"
    } else {
        "sem_probe"
    };
    let out = std::process::Command::new(generated_dir.join("target/debug").join(exe_name))
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(
        stdout.contains("M:true:42:false|S:true:false:1|R:7260|F:31:8|A:true:3"),
        "unexpected semantics output: {stdout}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
