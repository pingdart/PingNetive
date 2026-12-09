# JavaScript & TypeScript AOT Support (Phase 13.7; Selected Subset)

PingNative compiles application code and installed third-party `node_modules` libraries directly to Rust source and native machine code without embedding V8, Hermes, JavaScriptCore, or a WebView.

`eval_compiled_js_fn` is used by `IrNativeApp` for development preview and tests. Generated native apps receive emitted Rust functions and do not link the compiler crate; the AOT boundary integration test verifies this source/manifest boundary, while `aot_boundary` and `benchmarks/phase13_7/run_phase13_7_diff.mjs` compile and execute standalone native binaries against `node` / reference expectations. Existing historical Phase 13.3/13.4 package tables executed through `RuntimeHost` unless explicitly stated otherwise.

## Supported Features in `crates/pingnative-compiler/src/js_aot.rs`

- **Module Resolution**: `find_app_root` and `resolve_module_specifier` (`resolver.rs`) resolve relative files, `.esm` dotted stems, TypeScript sources, ESM `import`/`export` (including selective barrel filtering & `export *`), CJS `module.exports`/`exports`/`require()` (including destructuring and `Ctor.prototype.method`), package entrypoints, transitive dependencies, and circular imports, plus transitive DOM/`react-dom` hazard detection.
- **Control Flow, Closures & Memory Lifecycle**: Functions, lexical shared mutable closures (`__PingJsEnv`, `__PingClosureTable` slot reuse, BFS mark-and-sweep GC via `__ping_js_gc_closures` / `__ping_js_active_closure_count` rooted from `StateRootsScope` / `StateStore::collect_live_fn_ids` and `BrowserHost`), `arguments`, `Function.prototype.bind`/`.call`/`.apply`, classes & ES5 `function Ctor()` constructors, `if`/`else`, `for`/`while`/`switch`/`try`/`catch`, template literals, comma sequences, `?.` optional chaining, unary `+` (`UnaryPlus`), `typeof`, `instanceof`, `in`, deep member/index assignments, arrays, objects, `Map`, and `Set`.
- **Standard Library, `Date` & Pure-Rust RegExp**: `web_apis.rs` provides pure-Rust `Date` (`new Date()`, `Date.now`, `Date.parse`, `Date.UTC`, getters/setters/`toISOString`), `js_regex_test`, `js_regex_replace`, `js_regex_match`, `js_math_call`, `js_object_call`, `js_array_from`, `js_typeof`, `URL`/`URLSearchParams`, and OS-CSPRNG `crypto.randomUUID()` / `crypto.getRandomValues()`.
- **Phase 13.7 Native DOM, Observer & Browser API Lowerings (`crates/pingnative-runtime/src/{dom,browser}.rs`)**:
  - `document.createElement()`, `createElementNS()`, `getElementById()`, `querySelector()`, `querySelectorAll()`, `document.body`, `document.documentElement`.
  - Element model (`DomTree` / `DomNode`): `appendChild`, `removeChild`, `insertBefore`, `remove`, `setAttribute`, `getAttribute`, `removeAttribute`, `classList` (`add`/`remove`/`toggle`/`contains`), `element.style`, `contains`, `isConnected`, `focus`, `blur`, `activeElement`.
  - `MutationObserver` (`observe`, `disconnect`, `takeRecords`, `childList`, `attributes`, `subtree`, `characterData`, batched async microtask delivery) and `getSelection()`.
  - P0 browser scheduling & geometry: `requestAnimationFrame`, `cancelAnimationFrame`, `performance.now()`, `ResizeObserver`, `IntersectionObserver`, `matchMedia`, `getComputedStyle`, `getBoundingClientRect`, `window.innerWidth`/`innerHeight`/`devicePixelRatio`, and `createPortal`/`<Portal>`.
- **Rust Code Generation**: `emit_rust_js_bundle` lowers parsed functions into standalone `__ping_js_fn_{id}` Rust functions referenced from `ExprIr::JsModuleCall` by generated app code. `interpreter.rs` is a separate `IrNativeApp` preview path, not a production app dependency.
- **React & TSX Integration**: `parser.rs` preserves child component `js_session` state and skips TSX component/hook files already lowered natively via `imported_components`/`imported_hooks`.
- **Differential Binary & Memory Verification**:
  - `crates/pingnative-compiler/tests/aot_boundary.rs` (`4/4` tests passed, including `closure_gc_and_observer_lifecycle_stay_bounded_across_1000_frames` and `compiles_and_executes_real_native_binary_with_p0_browser_apis_and_node_parity`) compiles TSX with production `emit_full_app_crate` into a standalone native Rust executable (zero `pingnative-compiler`, zero `IrNativeApp`, zero JS engine) and verifies live output parity and bounded closure GC memory growth.
  - `benchmarks/phase13_7/run_phase13_7_diff.mjs` executes compiled native binaries (`aot-worker-136`) against live `node` / DOM specifications (`7/7` parity cases passed, `1/1` expected diagnostic check passed on `alert` -> `PING-E1301`, `8/8` UI libraries compiled to native binaries).

## Explicit Non-Goals (Compile-Time Rejected)

- Dynamic `eval()`, `new Function()`, arbitrary `Proxy` / prototype mutation, and dynamic runtime `require(variable)`.
- Modal browser prompts (`alert`, `confirm`, `prompt`) and Node-only native C++ addons continue to fail compilation explicitly with `PING-E1301`.
- Complete CSS-in-JS DOM layout fidelity and full browser event-loop parity across every third-party widget library are not claimed solely from compilation.
