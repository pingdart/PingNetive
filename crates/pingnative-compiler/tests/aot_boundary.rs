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
fn production_codegen_rejects_preview_only_browser_apis_explicitly() {
    let dir = std::env::temp_dir().join(format!(
        "pingnative_preview_api_aot_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let package_dir = dir.join("node_modules/preview-api-fixture");
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::create_dir_all(&package_dir).unwrap();
    std::fs::write(
        dir.join("package.json"),
        r#"{"name":"preview-api-app","dependencies":{"preview-api-fixture":"1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("package.json"),
        r#"{"name":"preview-api-fixture","version":"1.0.0","type":"module","main":"./index.js"}"#,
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
  requestAnimationFrame(() => {});
  window.cancelAnimationFrame(0);
  const observer = new ResizeObserver(() => {});
  observer.observe({ width: 10, height: 10 });
  const intersection = new IntersectionObserver(() => {});
  intersection.observe({});
  const media = window.matchMedia("(min-width: 1px)");
  getComputedStyle({ style: {} });
  createPortal(null, null);
  return media.matches + performance.now() + window.innerWidth;
}
"#,
    )
    .unwrap();
    let entry = dir.join("app/page.tsx");
    std::fs::write(
        &entry,
        r#"
import { Portal, probe } from "preview-api-fixture";
export default function Page() {
  return <div>{probe()}<Portal><text>preview</text></Portal></div>;
}
"#,
    )
    .unwrap();

    let ir = compile_tsx_file(&entry).expect("preview-only APIs should compile for dev preview");
    let generated = emit_rust_module(&ir);
    for api in [
        "requestAnimationFrame",
        "cancelAnimationFrame",
        "ResizeObserver",
        "IntersectionObserver",
        "matchMedia",
        "getComputedStyle",
        "createPortal",
        "innerWidth",
    ] {
        assert!(
            generated.contains(&format!("PING-E1301: `{api}`")),
            "native codegen must reject preview-only API {api} rather than return a fallback"
        );
    }
    assert!(generated.contains("js_performance_now_ms()"));
    assert!(generated
        .contains("PING-E1301: React portal preview placeholder has no native AOT lowering"));

    let _ = std::fs::remove_dir_all(&dir);
}
