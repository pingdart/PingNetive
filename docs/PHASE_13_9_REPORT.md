# PingNative — Phase 13.9 Report (General NPM Compatibility & Beta Stabilization)

**Host Verified:** Windows 11 x64 (`win32-x64`, MSVC + Rust + Node.js `v22.22.3`)  
**Base Commit:** `87763db`  
**Architecture:** Direct Rust/LLVM AOT (zero WebView, zero V8/QuickJS/Hermes/JSC, zero production JS interpreter)

---

## 1. Root-Cause Fixes (General Compiler & Runtime)

Instead of adding package-specific shims, Phase 13.9 resolved three general JavaScript/React AOT compilation and runtime gaps:

1. **Cross-Module `FnRef` Name Collision (`crates/pingnative-compiler/src/js_aot.rs`, `js_aot_emit.rs`)**
   - **Root cause:** Emitted `JsExpr::FnRef(id)` checked `__ping_js_try_get(&__env, name)`, which fell back to `__ping_js_lookup_global_fn(name)` when `name` was not in local scope. When two bundled modules defined functions with the same name (e.g. `computePosition` in `@floating-ui/core` vs `@floating-ui/dom`), the global table hijacked the call into infinite self-recursion until `__PingCallDepthGuard` returned `Null`.
   - **Fix:** Added `__ping_js_try_get_local` (lexical scope chain only, no global name fallback) and `__ping_js_fn_matches_id` for `JsExpr::FnRef(id)` lookups, preserving local reassignments while preventing cross-module name collisions.

2. **Top-Level TSX React Hook Frame (`crates/pingnative-compiler/src/codegen.rs`)**
   - **Root cause:** Top-level `.tsx` `render()` called compiled AOT JS hooks (such as `useFloating`) without pushing a React hook frame, causing `useState`/`useRef`/`useCallback` inside those hooks to receive `__pn_builtin:noop` / `Null`.
   - **Fix:** Wrapped `PNativeApp::render` with `aot_react_push_frame("tsx_root")` / `aot_react_pop_frame()` whenever `has_js` is true.

3. **Compiled-Mode `Map` / `Set` / `WeakMap` / `WeakSet` (`crates/pingnative-compiler/src/js_aot_emit.rs`, `js_aot.rs`)**
   - **Root cause:** `JsExpr::New` / `JsExpr::NewExpr` fell through to `{ "__cls": "Map" }` without `__type: "Map"` / `__map` or `__type: "Set"` / `__items`, and `__ping_js_call_method` lacked `Map` (`get`, `set`, `has`, `delete`, `clear`, `keys`, `values`, `entries`, `forEach`) and `Set` (`add`, `has`, `delete`, `clear`, `keys`, `values`, `entries`, `forEach`) dispatch.
   - **Fix:** Added proper `Map`/`Set`/`WeakMap`/`WeakSet` AOT construction and `__ping_js_call_method` writeback support.

4. **Recursion Depth Guard Audit (`crates/pingnative-compiler/src/js_aot.rs`)**
   - Audited `__PingCallDepthGuard` and raised the runtime recursion limit from `96` to `256` (fitting comfortably within the 8 MB worker thread stack) so valid deep recursion and nested component trees do not prematurely return `Null`.

---

## 2. Verification Results (`win32-x64`)

### 2.1 Phase 13.8 / 13.9 UI & Core Compatibility Matrix (`benchmarks/phase13_8/run_phase13_8.mjs`)

- **Core Compatibility:** **`3 / 3`** passed (`css_stylesheet_vars_media_computed_style`, `w3c_three_phase_events_capture_bubble_stop_prevent_once`, `focus_blur_pointer_input_event_ordering`).
- **Hook Frame Regression:** **Passed** (`HookCount:2:HookStatus:updated`).
- **UI Package Compilation:** **`9 / 9`** compiled to native Rust/LLVM binaries.
- **UI Package Mounting:** **`9 / 9`** mounted cleanly.
- **UI Package Interactive Parity:** **`9 / 9`** passed (**100%**):
  - `react-hook-form@7.93.0`: Passed
  - `@radix-ui/react-dialog@1.3.4`: Passed
  - `@radix-ui/react-popover@1.3.4`: Passed
  - `@floating-ui/react@0.27.20`: **Passed** (`FloatingHook:object:bottom:Calc:bottom:60,98` matching `node` `bottom:60,98`)
  - `react-select@5.10.2`: Passed (menu open, `ArrowDown`, `Enter`, `Selected:erp`, `Menu:false`)
  - `@mui/material@9.6.0`: Passed (`MuiCount:1:Theme:#1976d2`)
  - `@emotion/styled@11.14.1`: Passed
  - `framer-motion@15.0.2`: Passed
  - `@tanstack/react-virtual@3.14.32`: Passed

### 2.2 Rust Workspace, Formatting, Clippy & AOT Boundary Tests

- `cargo fmt --all -- --check`: **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings`: **Passed (0 warnings)**
- `pingnative-compiler` unit tests: **`39 / 39` passed**
- `pingnative-compiler` `--test aot_boundary`: **`7 / 7` passed** (including new `aot_compiled_map_set_recursion_depth_and_fn_shadowing` verifying `Map`, `Set`, `Array.isArray`, recursion depth `120` = `7260`, and cross-module function non-shadowing)
- `pingnative-css`: **`4 / 4` passed**
- `pingnative-renderer`: **`22 / 22` passed**
- `pingnative-router`: **`2 / 2` passed**
- `pingnative-runtime`: **`38 / 38` passed** (with loopback socket access)
- `pingnative-cli`: **`22` passed, `1` ignored** (`live_e2e_desktop_pay_with_razorpay_creates_real_order`)
- `benchmarks/phase13_7/run_phase13_7_diff.mjs`: **`7 / 7` parity**, **`1 / 1` diagnostic** (`PING-E1301`), **`8 / 8` UI binaries compiled**
- TypeScript workspaces: **`11 / 11` packages built**
- Next.js Web (`examples/my-app`): **`13 / 13` routes built** (`next build`)

### 2.3 Production Binary Audit (`P0-007`)

- Built `target/release/pingnative.exe` (`cargo build --release -p pingnative-cli`).
- `dumpbin /dependents target/release/pingnative.exe`: links **only** standard Windows OS & CRT DLLs (`KERNEL32.dll`, `GDI32.dll`, `USER32.dll`, `ole32.dll`, `bcrypt.dll`, `ntdll.dll`, `WS2_32.dll`, `VCRUNTIME140.dll`, `api-ms-win-*`).
- `cargo tree --workspace` scan for `v8|boa|quickjs|deno|webview|wry|cef|electron|webkit|hermes|jsc`: **0 matches**.

### 2.4 Cross-Platform Status (`P0-006`)

- **Windows (`win32-x64`)**: **Verified** on current changes.
- **Next.js Web**: **Verified** (`13/13` routes).
- **Linux / macOS / Android / iOS**: Pending re-verification on their respective target hosts/runners (not locally executed on this Windows host).
