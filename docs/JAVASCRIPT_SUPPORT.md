# JavaScript & TypeScript AOT Support (`Phase 13.2`)

PingNative compiles application code and installed third-party `node_modules` libraries directly to Rust source and native machine code without embedding V8, Hermes, JavaScriptCore, or a WebView.

## Supported Features in `crates/pingnative-compiler/src/js_aot.rs`

- **Module Resolution**: `find_app_root` and `resolve_module_specifier` (`resolver.rs`) resolve relative files, TypeScript sources, ESM `import`/`export`, CJS `module.exports`/`exports`/`require()` (including destructuring), package entrypoints, transitive dependencies, and circular imports.
- **Control Flow & Data Structures**: Functions, closures, classes, `if`/`else`, `for`/`while`/`switch`, template literals, arrays, objects, `Map`, and `Set`.
- **Standard Library & Pure-Rust RegExp**: `web_apis.rs` provides pure-Rust `js_regex_test`, `js_regex_replace`, `js_regex_match`, `js_math_call`, `js_object_call`, `js_array_from`, `js_typeof`, `URL`/`URLSearchParams`, and OS-CSPRNG `crypto.randomUUID()`.
- **Rust Code Generation**: `emit_rust_js_bundle` lowers parsed functions into standalone `__ping_js_fn_{id}` Rust functions referenced from `ExprIr::JsModuleCall` in `ir.rs`, `interpreter.rs`, and `codegen.rs`.
- **React & TSX Integration**: `parser.rs` preserves child component `js_session` state and skips TSX component/hook files already lowered natively via `imported_components`/`imported_hooks`.
- **Differential Verification**: `compiles_arbitrary_node_modules_js_and_cjs_packages_with_node_parity` compiles real ESM & CJS `node_modules` packages and verifies native AOT output against live `node` execution on both Windows and Linux.

## Explicit Non-Goals (Compile-Time Rejected)

- Dynamic `eval()`, `new Function()`, arbitrary `Proxy` / prototype mutation, and dynamic runtime `require(variable)`.
- Direct unshimmed browser DOM manipulation (`document.createElement`, direct layout/mutation) and Node-only native C++ addons.
