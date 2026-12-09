# PingNative — Phase 13.8 Report: Real-World React UI Library Behavioural Parity (`darwin-arm64`)

**Date:** 9 December 2026  
**Baseline:** WebView-free `main` (`eb6d9ba` above `84dca81`; `a1de978` embedded WebView experiment preserved on `exp/webview-checkout`)  
**Scope Verified:** macOS `darwin-arm64` host + offline compiled AOT native binaries (`aot-worker-136`)  
**Remaining Platform Gaps:** Windows, Linux X11/Wayland, Android, and iOS Phase 13.8 re-verification await CI/native runners.

---

## 1. P0-001 — Zero-WebView / Zero-JS-Engine Core Baseline

- Preserved `a1de978` safely on git branch `exp/webview-checkout`.
- Removed `WKWebView`, `WebKit2GTK`, `WebView2`, and `android.webkit.WebView` modal engines from core `crates/pingnative-runtime`, `packages/ios/template`, and `packages/android/template`, keeping external OS browser checkout handoff (`checkout_server.rs` loopback HTTP server + `open`/`xdg-open`/`cmd /C start`) and `fetch` `Response` parity.
- Cleaned a leftover duplicate `<script>` branch referencing `win32_webview` in `crates/pingnative-runtime/src/browser.rs`.
- Audited native binaries with `otool -L target/debug/deps/pingnative-*`: zero `WebKit.framework` and zero `JavaScriptCore.framework` linkage.

---

## 2. P0-002 — CSS-in-JS & PingCSS Engine (`crates/pingnative-css/src/stylesheet.rs`, `dom.rs`, `browser.rs`, `parser.rs`)

- **Stylesheet & CSSOM (`CssStyleSheet`, `stylesheet.rs`)**: Implemented `new CSSStyleSheet()`, `<style>` `.sheet` creation & automatic child/text sync, `document.styleSheets`, `document.adoptedStyleSheets`, `insertRule(rule, index?)`, `deleteRule(index)`, `replaceSync(css)`, `replace(css)`, and `cssRules` / `rules`.
- **Cascade, Custom Properties, Media Queries, Pseudo-States & Motion**:
  - Added specificity ranking (`CssSpecificity { ids, classes_attrs_pseudos, tags }`), `!important` layers, inherited CSS custom properties (`--var` / `var(--name, fallback)` with nested fallback & cycle guard), and `normalize_css_prop` preservation of `--*`.
  - Added `@media` evaluation (`min-width`, `max-width`, `min-height`, `max-height`, `prefers-color-scheme`, `prefers-reduced-motion`, `orientation`), pseudo-class selector matching (`:root`, `:hover`, `:focus`, `:focus-visible`, `:focus-within`, `:active`, `:disabled`, `:enabled`, `:first-child`, `:last-child`, `:not(...)`), and CSS `transition` interpolation (`interpolate_style`) + `@keyframes` evaluation (`CssKeyframes::evaluate`).
  - Added `@emotion/styled` top-level `styled.<tag>\`...\`` template parsing (`try_parse_styled_component_decl` in `parser.rs`) lowering CSS declarations into PingCSS style classes cleanly.

---

## 3. P0-003 — W3C 3-Phase DOM Event System & AOT Dispatch (`dom.rs`, `browser.rs`, `js_aot.rs`, `PingEngine`)

- Upgraded `DomNode::listeners` and `BrowserHost::window_listeners` (`WIN_ID = -2`) to store `{ callback, capture, once, passive }` listener descriptors.
- Implemented lock-free W3C 3-phase propagation (`CAPTURING_PHASE=1` across `Window -> Document -> ... -> parent`, `AT_TARGET=2`, `BUBBLING_PHASE=3`) in `dispatch_event_on_host` with live `DomEvent` state for `stopPropagation()`, `stopImmediatePropagation()`, `preventDefault()`, `composedPath()`, `target`, `currentTarget`, `relatedTarget`, `defaultPrevented`, and `{ once: true }` auto-removal.
- Added AOT constructor lowerings (`js_aot.rs`) for `Event`, `CustomEvent`, `KeyboardEvent`, `MouseEvent`, `PointerEvent`, `TouchEvent`, `FocusEvent`, `InputEvent`, and `CSSStyleSheet`, plus extracted shared runtime dispatch helper `__ping_js_call_method` (covering mutating array `push`/`pop`/`shift`/`unshift`/`reverse` with `__env` writeback, `Object.assign` writeback, `JSON.{parse,stringify}`, and `Promise.{resolve,reject,all,then,catch,finally}`).
- Connected `PingEngine::touch_down`, `pointer_move`, and `key_down` in `crates/pingnative-renderer/src/lib.rs` to dispatch native DOM pointer/mouse/keyboard/focus events via `RuntimeHost::dispatch_browser_event`.

---

## 4. P0-004 — Core Parity & Real Installed UI Library Interactive Verification (`benchmarks/phase13_8/phase13_8_results_darwin.json`)

Executed against pinned unmodified `node_modules` in `benchmarks/phase13_6/ui_matrix` using release `aot-worker-136` on `darwin-arm64`:

### Core CSS-in-JS & W3C Event Binary Parity (`3 / 3` Passed)
- `css_stylesheet_vars_media_computed_style`: `#2563eb|rgb(37, 99, 235)|14px|10px|rgb(15, 23, 42)` (**Pass**)
- `w3c_three_phase_events_capture_bubble_stop_prevent_once`: `1:outer>2:inner|false|1|KeyboardEvent:Escape:true` (**Pass**)
- `focus_blur_pointer_input_event_ordering`: `focus:btn1>focusin:btn1>blur:btn1:btn2>focusout:btn1>focus:btn2|pointer:pen:42|input:insertText:hi` (**Pass**)

### Installed NPM UI Library Interactive Matrix (`9 / 9` Compiled, `9 / 9` Mounted, `7 / 9` Interactive Passed)

| Package (`version`) | Binary Compiled | Mounted | Interactive Passed | Observed Behavior & Honest Limitations |
|---|---|---|---|---|
| `react-hook-form@7.93.0` | **Yes** | **Yes** | **Yes** | Validation, live typing (`ada@ping.dev`), form `handleSubmit` (`Status:submitted:ada@ping.dev`), and `reset()` (`Status:reset`) all pass interactively. |
| `@radix-ui/react-dialog@1.3.4` | **Yes** | **Yes** | **Yes** | Initial closed state (`DlgOpen:false`, `portals:0`), Trigger `click:OpenDlg` (`DlgOpen:true`, `portals:1`), `Escape` dismiss (`DlgOpen:false`), outside click `click_xy:5x5` dismiss (`DlgOpen:false`), and `CloseBtn` click all pass. |
| `@radix-ui/react-popover@1.3.4` | **Yes** | **Yes** | **Yes** | Initial closed (`PopOpen:false`), Trigger `click:OpenPop` (`PopOpen:true`, `RadixPopBody`), and `Escape` dismiss (`PopOpen:false`) pass cleanly. |
| `@emotion/styled@11.14.1` | **Yes** | **Yes** | **Yes** | `ThemeProvider` + `styled.div\`...\`` component `<Card>` compiles, mounts, and renders natively (`EmotionCard:ready:string`). |
| `framer-motion@15.0.2` | **Yes** | **Yes** | **Yes** | `motion.div` initial state -> trigger click + `step_frame` transition (`MotionState:false` -> `MotionState:true`) passes cleanly. |
| `@tanstack/react-virtual@3.14.32` | **Yes** | **Yes** | **Yes** | `useVirtualizer` (`function`) + 500-row `<VirtualList>` materializes visible window `VRow-0..VRow-17`, and after `scroll:400` shifts cleanly to `VRow-7..VRow-27`. |
| `@mui/material@9.6.0` | **Yes** | **Yes** | **Yes** | `ThemeProvider`, `Tabs`, `TextField`, and `Button` compile (`jsFns`), mount (`MuiCount:0`), and handle `click:MuiAction` (`MuiCount:1`). Limitation: `createTheme` nested `palette.primary.main` deepmerge & full Emotion CSS-in-JS visual theme cascade remain partial. |
| `@floating-ui/react@0.27.20` | **Yes** | **Yes** | **No** (`Partial`) | `useFloating()` hook mounts (`FloatingHook:object`), while async `computePosition(...).then(...)` positioning / DOM `offsetParent` geometry stays `pending` in native runtime. |
| `react-select@5.10.2` | **Yes** | **Yes** | **No** (`Partial`) | `Select` mounts with controlled `value` (`Selected:crm`); dropdown menu portal opening and keyboard `ArrowDown`+`Enter` option selection rely on browser Select DOM menu elements. |

---

## 5. P0-005 & P0-007 — Native Memory Stability & Workspace Release Gates (`darwin-arm64`)

- `cargo fmt --all -- --check`: **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings`: **Passed (`0` warnings)**
- `cargo test --workspace`: **Passed (`128` passed, `0` failed, `2` ignored live external/network checks)**:
  - `pingnative-cli`: `23` passed, `1` ignored
  - `pingnative-compiler` unit: `37` passed
  - `pingnative-compiler` `aot_boundary` integration: **`5/5` passed**, including `aot_compiled_portal_observer_event_and_animation_stress_reclaims_closures` (100 portal/frame/rAF cycles allocating 5,000+ closures reclaimed to `<= 32` live slots via `__ping_js_gc_closures` + `unmount()`)
  - `pingnative-css`: **`4/4` passed** (incl. `css_stylesheet_variables_specificity_media_and_keyframes`)
  - `pingnative-renderer`: **`19/19` passed**
  - `pingnative-router`: **`2/2` passed**
  - `pingnative-runtime`: **`38` passed, `1` ignored** (incl. `stylesheet_cascade_pseudo_state_and_custom_property_inheritance`, `w3c_three_phase_event_capture_target_bubble_and_cancellation`, `css_style_sheet_insert_rule_updates_get_computed_style`, and `native_memory_dom_events_stylesheets_observers_stress_2000_cycles` verifying 0 DOM node leaks & bounded active events across 2,000 cycles)
- TypeScript & Web (`npm run build:ts`, `npm test --workspaces --if-present`, `npm --workspace=my-app run build`): **11/11** TS packages built, **`2/2`** `@pingnative/compiler` + **`8/8`** `@pingnative/core` tests passed, Next.js `16.5.0` built `13/13` routes, and `pingnative check --app examples/my-app` reported `unsupported=0`.

---

## 6. Phase 13.8 Regression Recovery & `react-select` Fix (`win32-x64`)

**Date:** 9 December 2026  
**Scope Verified:** Windows `win32-x64` (`benchmarks/phase13_8/run_phase13_8.mjs`, `benchmarks/phase13_8/phase13_8_results_win32.json`) + full workspace Rust & TypeScript gates

### Root Causes Fixed
- **Full Compiler Diagnostics (`benchmarks/phase13_8/run_phase13_8.mjs`)**: Removed output truncation; preserved complete rustc stderr, extracted Rust error codes (`E0xxx`), generated source paths, compiler exit codes, and per-package logs under `benchmarks/phase13_8/logs/`.
- **Mid-Render Closure GC & Listener Sync (`js_aot.rs`, `pingnative-renderer/src/lib.rs`)**: Added `__PingReconcileGuard` to defer `__ping_js_gc_closures()` during `__ping_js_reconcile_vnode` so uncommitted closures on the Rust stack are never swept mid-render, and ensured `relayout()`'s unchanged-`tree_sig` fast path calls `sync_vnode_tree_listeners()` so DOM event listeners always match newly generated closure tags.
- **Class `props`, `useCallback`, and `useRef` Runtime Parity (`browser.rs`, `js_aot.rs`)**: Tracked live `react_class_props` per instance (`aot_react_class_props_commit`), memoized `React.useCallback` slots by shallow dependency comparison (`aot_react_use_callback`), and persisted `useRef` `.current` mutations across re-renders (`__pn_ref_key`).
- **Babel/Emotion/`memoizeOne` AOT Runtime Parity (`js_aot.rs`, `js_aot_emit.rs`)**:
  - Implemented `Array.isArray` and `Array.from` in `__ping_js_call_method` (fixing Babel's `_slicedToArray` destructuring of `useState` tuples in `react-select` `useStateManager`).
  - Implemented `new Array(...)`, `React.Fragment` VNode pass-through, `String.prototype.indexOf`, `__pn_callable` preservation for functions with attached properties (e.g. `memoizeOne` `.clear`), `typeof` recognition for `__pn_ev__:`/`__pn_react_set:`/`__pn_fn:`/`__pn_callable`, and `__ping_js_lookup_global_fn` fallback for forward-referenced module helpers (`isFocusable`).
  - Added `__PingCallDepthGuard` (`depth <= 96`) in `__ping_js_fn_env_*` and `8 MB` probe thread stack in `aot_worker` to match macOS/Linux stack headroom on Windows.

### Verified `win32-x64` Results
- **Core Parity (`3/3` Passed)** & **Hook State Regression**: `HookCount:2:HookStatus:updated` (**Passed**)
- **UI Package Matrix (`9/9` Compiled, `9/9` Mounted, `8/9` Interactive Passed)**:
  - Passed interactively (`8/9`): `react-hook-form@7.93.0`, `@radix-ui/react-dialog@1.3.4`, `@radix-ui/react-popover@1.3.4`, **`react-select@5.10.2`** (`open_menu` -> `Menu:true`, `ArrowDown`+`ArrowDown`+`Enter` -> `Selected:erp`, `Menu:false`), `@mui/material@9.6.0` (`MuiCount:0` -> `MuiCount:1`), `@emotion/styled@11.14.1`, `framer-motion@15.0.2`, `@tanstack/react-virtual@3.14.32`.
  - Partial (`1/9`): `@floating-ui/react@0.27.20` (compiled and mounted; async `computePosition` / DOM `offsetParent` geometry remains incomplete vs browser).
- **Workspace Gates (`win32-x64`)**:
  - `cargo fmt --all -- --check`: **Passed**
  - `cargo clippy --workspace --all-targets -- -D warnings`: **Passed (`0` warnings)**
  - `cargo test --workspace`: **Passed** (`pingnative-cli` 22 passed / 1 ignored live Razorpay network test, `pingnative-compiler` 39 unit + **6/6 `aot_boundary`** incl. `aot_react_hook_and_closure_runtime_parity`, `pingnative-renderer` 22, `pingnative-router` 2, `pingnative-runtime` 38)
  - `npm run build --workspaces --if-present`: **11/11** TS packages + `examples/my-app` Next.js `16.5.0` (`13/13` routes) **Passed**
  - `cargo tree --workspace`: **0** JS engine or WebView dependencies.
