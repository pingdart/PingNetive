use pingnative_compiler::{compile_tsx_file, emit_full_app_crate, AppRouteCodegen};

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
