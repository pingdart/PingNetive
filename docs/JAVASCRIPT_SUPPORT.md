# JavaScript & TypeScript AOT Support (Phase 13.5; Selected Subset)

PingNative compiles application code and installed third-party `node_modules` libraries directly to Rust source and native machine code without embedding V8, Hermes, JavaScriptCore, or a WebView.

`eval_compiled_js_fn` is used by `IrNativeApp` for development preview and tests. Generated native apps receive emitted Rust functions and do not link the compiler crate; the AOT boundary integration test verifies this source/manifest boundary, not generated-binary behavior parity. Existing package differential tests execute through `RuntimeHost` unless explicitly stated otherwise.

## Supported Features in `crates/pingnative-compiler/src/js_aot.rs`

- **Module Resolution**: `find_app_root` and `resolve_module_specifier` (`resolver.rs`) resolve relative files, `.esm` dotted stems, TypeScript sources, ESM `import`/`export` (including selective barrel filtering & `export *`), CJS `module.exports`/`exports`/`require()` (including destructuring and `Ctor.prototype.method`), package entrypoints, transitive dependencies, and circular imports, plus transitive DOM/`react-dom` hazard detection.
- **Control Flow & Data Structures**: Functions, shared mutable closures, `arguments`, `Function.prototype.bind`/`.call`/`.apply`, classes & ES5 `function Ctor()` constructors, `if`/`else`, `for`/`while`/`switch`/`try`/`catch`, template literals, comma sequences, `?.` optional chaining, unary `+` (`UnaryPlus`), `typeof`, `instanceof`, `in`, deep member/index assignments, arrays, objects, `Map`, and `Set`.
- **Standard Library, `Date` & Pure-Rust RegExp**: `web_apis.rs` provides pure-Rust `Date` (`new Date()`, `Date.now`, `Date.parse`, `Date.UTC`, getters/setters/`toISOString`), `js_regex_test`, `js_regex_replace`, `js_regex_match`, `js_math_call`, `js_object_call`, `js_array_from`, `js_typeof`, `URL`/`URLSearchParams`, and OS-CSPRNG `crypto.randomUUID()` / `crypto.getRandomValues()`.
- **Rust Code Generation**: `emit_rust_js_bundle` lowers parsed functions into standalone `__ping_js_fn_{id}` Rust functions referenced from `ExprIr::JsModuleCall` by generated app code. `interpreter.rs` is a separate `IrNativeApp` preview path, not a production app dependency.
- **React & TSX Integration**: `parser.rs` preserves child component `js_session` state and skips TSX component/hook files already lowered natively via `imported_components`/`imported_hooks`.
- **Differential Binary & Preview Verification**:
  - `crates/pingnative-compiler/tests/aot_boundary.rs` (`compiles_and_executes_real_native_binary_with_p0_browser_apis_and_node_parity`) compiles TSX with production `emit_full_app_crate` into a standalone native Rust executable (no `pingnative-compiler`, no `IrNativeApp`, no JS engine) and verifies live output parity against `node`.
  - `benchmarks/phase13_6/run_phase13_6_aot_diff.mjs` executes compiled native binaries (`aot-worker-136`) against live `node` across `lodash-es`, `zod`, `requestAnimationFrame`/`cancelAnimationFrame` with lexical mutable closures (`__PingJsEnv`), `ResizeObserver`, `IntersectionObserver`, `matchMedia`, `getComputedStyle`, `getBoundingClientRect`, `<Portal>` focus/Escape dismissal, and button state transitions (`7/7` cases).
- **Production AOT Lowering Features**:
  - Supports lexical mutable captured variables in closures via `__PingJsEnv` / `__PING_JS_CLOSURES` (`__ping_fn__:{packed}` callbacks), as well as `String(...)`, `Number(...)`, `Boolean(...)`, `parseInt(...)`, `parseFloat(...)`, and `performance.now()`.

## Explicit Non-Goals (Compile-Time Rejected)

- Dynamic `eval()`, `new Function()`, arbitrary `Proxy` / prototype mutation, and dynamic runtime `require(variable)`.
- Direct unshimmed browser DOM manipulation (`document.createElement`, `MutationObserver`, `getSelection`, `alert`/`confirm`/`prompt`) and Node-only native C++ addons.
- While P0 browser APIs (`requestAnimationFrame`, `cancelAnimationFrame`, `performance.now`, `ResizeObserver`, `IntersectionObserver`, `matchMedia`, `getComputedStyle`, `getBoundingClientRect`, and React `createPortal`/`<Portal>`) lower to native `pingnative_runtime::browser::aot_*` and `PortalSpec` overlays, unimplemented DOM APIs continue to fail compilation explicitly with `PING-E1301`.
