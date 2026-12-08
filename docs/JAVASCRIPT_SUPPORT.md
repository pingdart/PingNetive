# JavaScript & TypeScript AOT Support (Phase 13.5; Selected Subset)

PingNative compiles application code and installed third-party `node_modules` libraries directly to Rust source and native machine code without embedding V8, Hermes, JavaScriptCore, or a WebView.

`eval_compiled_js_fn` is used by `IrNativeApp` for development preview and tests. Generated native apps receive emitted Rust functions and do not link the compiler crate; the AOT boundary integration test verifies this source/manifest boundary, not generated-binary behavior parity. Existing package differential tests execute through `RuntimeHost` unless explicitly stated otherwise.

## Supported Features in `crates/pingnative-compiler/src/js_aot.rs`

- **Module Resolution**: `find_app_root` and `resolve_module_specifier` (`resolver.rs`) resolve relative files, `.esm` dotted stems, TypeScript sources, ESM `import`/`export` (including selective barrel filtering & `export *`), CJS `module.exports`/`exports`/`require()` (including destructuring and `Ctor.prototype.method`), package entrypoints, transitive dependencies, and circular imports, plus transitive DOM/`react-dom` hazard detection.
- **Control Flow & Data Structures**: Functions, shared mutable closures, `arguments`, `Function.prototype.bind`/`.call`/`.apply`, classes & ES5 `function Ctor()` constructors, `if`/`else`, `for`/`while`/`switch`/`try`/`catch`, template literals, comma sequences, `?.` optional chaining, unary `+` (`UnaryPlus`), `typeof`, `instanceof`, `in`, deep member/index assignments, arrays, objects, `Map`, and `Set`.
- **Standard Library, `Date` & Pure-Rust RegExp**: `web_apis.rs` provides pure-Rust `Date` (`new Date()`, `Date.now`, `Date.parse`, `Date.UTC`, getters/setters/`toISOString`), `js_regex_test`, `js_regex_replace`, `js_regex_match`, `js_math_call`, `js_object_call`, `js_array_from`, `js_typeof`, `URL`/`URLSearchParams`, and OS-CSPRNG `crypto.randomUUID()` / `crypto.getRandomValues()`.
- **Rust Code Generation**: `emit_rust_js_bundle` lowers parsed functions into standalone `__ping_js_fn_{id}` Rust functions referenced from `ExprIr::JsModuleCall` by generated app code. `interpreter.rs` is a separate `IrNativeApp` preview path, not a production app dependency.
- **React & TSX Integration**: `parser.rs` preserves child component `js_session` state and skips TSX component/hook files already lowered natively via `imported_components`/`imported_hooks`.
- **Differential Preview Verification**: `compiles_arbitrary_node_modules_js_and_cjs_packages_with_node_parity` compares the `IrNativeApp`/`RuntimeHost` result for ESM & CJS package fixtures against live `node`. This does not execute the generated Rust functions.

## Explicit Non-Goals (Compile-Time Rejected)

- Dynamic `eval()`, `new Function()`, arbitrary `Proxy` / prototype mutation, and dynamic runtime `require(variable)`.
- Direct unshimmed browser DOM manipulation (`document.createElement`, direct layout/mutation) and Node-only native C++ addons.
- The Phase 13.5F `requestAnimationFrame`, `ResizeObserver`, `IntersectionObserver`, `matchMedia`, `getComputedStyle`, and portal experiment is preview-only. Its synchronous/fixed-viewport behavior is not browser parity; generated native code rejects these unsupported calls with `PING-E1301` until real AOT lowerings exist. `performance.now()` has a direct runtime lowering.
