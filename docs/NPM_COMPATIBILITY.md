# Standard NPM Compatibility Matrix (Selected API Subsets)

Developers use standard `npm install <package>` and original imports. Packages fall into one of four classifications managed by `resolver.rs`, `js_aot.rs`, and `adapters.rs`.

Resolver classifications and implemented API subsets are not guarantees of complete behavior or generated-binary parity. Treat each package/version/target as verified only when its runtime path is explicitly stated below.

## Direct AOT execution boundary

`eval_compiled_js_fn` is used by `IrNativeApp` for development/preview execution and compiler tests. Native app generation instead emits package functions as Rust source (`__ping_js_fn_*` with `__PingJsEnv` lexical closures and `__PingClosureTable` mark-and-sweep GC) for compilation to machine code. The generated app manifest depends on the runtime, renderer, router, and CSS crates; it does not depend on `pingnative-compiler` or its IR evaluator. `generated_app_executes_package_aot_without_compiler_interpreter_dependency` verifies the generated source and manifest, while `aot_boundary` (`compiles_and_executes_real_native_binary_with_p0_browser_apis_and_node_parity`), `benchmarks/phase13_6/run_phase13_6_aot_diff.mjs`, and `benchmarks/phase13_7/run_phase13_7_diff.mjs` compile and execute standalone native binaries directly against `node` / DOM expectations.

Most historical Phase 13.3/13.4 package tables below used `IrNativeApp`/`RuntimeHost` and are labeled accordingly as preview-runtime baselines. Unsupported browser prompts/dynamic constructs (`alert`/`confirm`/`prompt`, `eval`, `new Function`, `new Proxy`) continue to fail compile-time validation explicitly with `PING-E1301`.

## Latest local verification snapshot

Based on Phase 13.9 General NPM Compatibility & Beta Stabilization (`win32-x64`, post-edit above `87763db`):

- **Windows Release & UI Matrix (`win32-x64`, post-edit)**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `pingnative-compiler` (`39/39` unit + `7/7` `aot_boundary`), `pingnative-css` (`4/4`), `pingnative-renderer` (`22/22`), `pingnative-router` (`2/2`), `pingnative-runtime` (`38/38`), `pingnative-cli` (`22` passed, `1` ignored live Razorpay); `benchmarks/phase13_8/run_phase13_8.mjs` **`3/3`** core parity, **`9/9`** UI packages compiled & mounted, **`9/9` interactive passed** (including `@floating-ui/react@0.27.20` and `react-select@5.10.2`); `dumpbin /dependents target/release/pingnative.exe` + `cargo tree --workspace` confirmed zero WebView/JS engine dependencies.
- **TypeScript & Web Next.js**: `npm run build --workspaces --if-present` (**11/11** TS packages + `examples/my-app` Next.js `16.5.0` **13/13** routes).
- **Pending Targets**: Linux, macOS, Android, and iOS re-verification on the latest changes remain pending their respective target hosts/runners. See [docs/PHASE_13_9_REPORT.md](PHASE_13_9_REPORT.md).

Historical Phase 13.7 multi-platform snapshot (on `phase-13-7` branched from `d7a4183`):

- **Windows Release & Production AOT Binary Diff (post-edit)**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` (**119 passed, 0 failed, 0 ignored**: `cli` 21, `compiler` 34 + `aot_boundary` 4, `css` 3, `renderer` 22, `router` 2, `runtime` 33); release `.exe` (`3,108,352 B`, zero JS/WebView symbols, `WIN_SMOKE_EXIT=0`); `benchmarks/phase13_7/run_phase13_7_diff.mjs` **7/7** standalone compiled-binary parity cases passed, **1/1** expected diagnostic case (`alert` -> `PING-E1301`) passed, and **8/8** pinned UI NPM packages compiled to native binaries (`react-hook-form@7.93.0` interactive form submit verified -> `Watch:ada@ping.dev:Sent:ok:ada@ping.dev`).
- **Linux WSL2 (`Ubuntu-24.04`, post-edit)**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `dbus-run-session` `cargo test --workspace` (**114 passed, 0 failed, 0 ignored**: `cli` 21, `compiler` 34 + `aot_boundary` 4, `css` 3, `renderer` 18, `router` 2, `runtime` 32); release ELF `2,863,144 B` (`ldd` clean, `FORBIDDEN_HITS=NONE`), `LINUX_WAYLAND_SMOKE_EXIT=0`, **`LINUX_X11_SMOKE_EXIT=0` (`xvfb-run` fixed)**, and `X11_WINDOW_WAIT_EXIT=0`.
- **Android (`emulator-5554`, post-edit)**: multi-ABI release APK (`6,955,669 B`, `arm64-v8a`/`x86_64`/`armeabi-v7a`) built (`ANDROID_FORBIDDEN_HITS=0` across all 6 `.so` binaries) and `connectedDebugAndroidTest` **5/5 passed (0 skipped, 0 failed) in 45s**.
- **TypeScript & Web Next.js**: `npm run build:ts` (**11/11** packages + `examples/my-app` Next.js `16.5.0` **11/11** static pages / 11 routes), `npm test --workspaces --if-present` (`@pingnative/compiler` **2/2**, `@pingnative/core` **8/8**).
- **Ignored Test Investigation**: only `crates/pingnative-runtime/src/native.rs` (`macos_live_https_urlsession_post`, `#[cfg(target_os = "macos")]`) has `#[ignore = "live external HTTPS check"]` for external `https://httpbin.org/post`; all offline localhost/TLS checks run unignored (`0` ignored on Windows and Linux).
- **Pending Targets**: live macOS and iOS native binary runs remain pending an Apple host.

| Package | Execution Path | Reported API Subset | Notes / Boundaries |
|---|---|---|---|
| `react` / `next` | Core Compiler & Runtime | Component IR, `useState`, `useEffect`, `useMemo`, `useRef`, `useRouter`, `<Link>`, `<img>` | Unsupported dynamic patterns rejected at compile time |
| `axios` | Native HTTP Adapter | `get`/`post`/`put`/`patch`/`delete`, custom instances, headers, interceptors, 4xx/5xx `AxiosError` (`ERR_BAD_REQUEST`/`ERR_BAD_RESPONSE`), cancellation (`ERR_CANCELED`) | Backed by `HttpResponseDetails` / `http_fetch_detailed` |
| `zustand` | Native State Adapter | Shared reactive stores, partial `set` merge, selectors, `subscribe`, updater arithmetic (`BinOp::Sub`) | Persisted in `StateStore` |
| `zod` | Validation Runtime + AOT | `string`, `number`, `boolean`, `object`, `array`, `enum`, `literal`, `union`, `nullable`, `default`, `min`/`max`, `email`/`url`/`uuid`/`regex`, `safeParse`, `error.issues` | Uses pure-Rust `RegExp` in `web_apis.rs` |
| `lodash` / `lodash-es` | Native Adapter + Direct AOT | `camelCase`, `kebabCase`, `snakeCase`, `truncate`, `pick`, `omit`, `groupBy`, `sortBy`, `get`, collection/string utilities | Custom lodash-style helpers also AOT-compiled |
| `react-icons` / `lucide-react` | `node_modules` SVG Extraction | `extract_icon_svg_from_file` reads real `GenIcon` / `createLucideIcon` SVG definitions from installed files | No static icon limit for standard packages |
| `react-hook-form` | Compiler + Runtime Adapter | `useForm`, `{...register(...)}` spread, `watch`, `formState.errors`, deferred `<form>` `handleSubmit` | Form fields synchronized into native inputs |
| `framer-motion` | Renderer Transition Engine | `ActiveMotion` frame-scheduled `initial` -> `animate` transitions (`advance_animations`) | Non-layout CSS transitions scheduled per frame |
| `socket.io-client` | Native Protocol Client | `SocketIoClient`: RFC-6455 WebSocket + Engine.IO v4 open/ping-pong heartbeat, namespaces, auth, ACKs, exponential backoff reconnect, `disconnect()` | TCP + Linux OpenSSL TLS (`pn_linux_tls_*`) |
| `firebase` | Native Auth/HTTP Bridge | Modular auth/firestore client configuration & REST/SDK bridging | `firebase-admin` blocked in client builds (`PING-E1306`) |
| `razorpay` | External Checkout Adapter | Client checkout options/session flow | Server `new Razorpay({ key_secret })` blocked in client builds (`PING-E1306`) |
| Pure JS/TS / CJS Libraries | Direct Package AOT (`js_aot.rs`) | Functions, closures, classes, loops/`switch`, `Map`/`Set`, pure-Rust `RegExp`, `Math`/`Object`/`Array`, transitive/circular modules | Differential parity tested vs `node` |
| `prisma`, `mongoose`, `pg`, `firebase-admin` | Server-Only | Explicitly rejected in native client UI (`PING-E1306` / server-only diagnostic) | Stays on Next.js backend API routes |
| DOM-only / `eval` Packages | `WebOnly` / Rejected | Classified by `resolver.rs` (including transitive `react-dom`/DOM scan); unsupported browser DOM APIs report clear compile-time diagnostics | Zero hidden WebView fallback |

## Phase 13.3 — Empirical 20-Package Pilot Matrix (Pinned Versions; Preview Runtime)

Installed unmodified via `npm install --save-exact` and compared against live `node` on macOS `arm64` (`Next.js 16.5.1` + `React 19.3.1`). The checked-in `aot_worker` executes `IrNativeApp`/`RuntimeHost`; these comparisons are preview-runtime evidence, not execution of emitted production Rust functions. Compilation alone is **never** counted as runtime compatibility.

| # | Package (`pinned`) | `deps check` Class | Phase 13.3 Empirical Status | Verified Behavior vs `node` & Notes |
|---|---|---|---|---|
| 1 | `lodash@4.18.1` | `native-adapter` | **Supported (Adapter)** | `_.camelCase("hello-world"):_.chunk(...,2).length` -> `"helloWorld:2"` matches `node`. Fixed `process.binding` false addon warning in `resolver.rs`. |
| 2 | `date-fns@4.4.0` | `aot-compatible` | **Supported (Direct AOT)** | Unmodified `addDays` + `differenceInDays` (`49` compiled JS fns) -> `"5"` matches `node`. Uses pure-Rust `Date`, `UnaryPlus`, `instanceof Date`, `new date.constructor`, `.bind`, `?.`. |
| 3 | `uuid@14.0.3` | `aot-compatible` | **Supported (Direct AOT)** | Unmodified `v4()` (`36`-char OS CSPRNG UUIDv4) + `validate(id)` (`REGEX.test`, `6` JS fns) -> `true` matches `node`. |
| 4 | `axios@1.22.0` | `native-adapter` | **Supported (Adapter)** | `axios.create` + `typeof c` -> `"function"` matches `node`; HTTP calls lowered to `PingRuntime::NativeHttp`. |
| 5 | `ky@2.2.0` | `aot-compatible` | **Partial (Compile + Typeof)** | Compiles (`131` JS fns), `typeof ky` -> `"function"`; browser `fetch`/`Request`/`Response` streaming semantics are not yet bridged. |
| 6 | `socket.io-client@4.8.4` | `native-adapter` | **Supported (Adapter)** | `typeof io` -> `"function"`; runtime protocol lowered to pure-Rust `SocketIoClient` (RFC-6455 + Engine.IO v4). |
| 7 | `react-hook-form@7.93.0` | `native-adapter` | **Supported (Adapter)** | `useForm`, `{...register("name")}`, `watch("name")` rendered `["ok", "ok"]`. |
| 8 | `react-use@17.6.1` | `web-only` | **Web-Only** | Accurately flagged `web-only`; selective barrel filtering + loop guards eliminated infinite parser hang (`2` JS fns), browser hook closures remain DOM/React-bound. |
| 9 | `zustand@5.1.0` | `native-adapter` | **Supported (Adapter)** | `create` + selector rendered `"2"` cleanly. |
| 10 | `@reduxjs/toolkit@2.16.0` | `unsupported` | **Unsupported (Rejected `PING-E1301`)** | Accurately rejected at `redux-toolkit.modern.mjs:1886` (`new Proxy()` meta-programming) and flagged `unsupported` by `deps check`. |
| 11 | `framer-motion@15.0.1` | `native-adapter` | **Supported (Adapter)** | `<motion.div initial={{opacity:0}} animate={{opacity:1}}>` rendered `["hi"]` via `ActiveMotion`. |
| 12 | `@react-spring/web@10.1.2` | `web-only` | **Web-Only** | Accurately flagged `web-only` (`react-dom` DOM dep); renders child `"spring"` statically without web spring DOM animation. |
| 13 | `zod@4.6.7` | `native-adapter` | **Supported (Adapter)** | `z.object({ a: z.string().min(2) }).safeParse({ a: "ok" }).success` -> `"true"` matches `node`. |
| 14 | `yup@1.7.1` | `aot-compatible` | **Partial** | Compiles unmodified (`223` JS fns, module-level `const S = yup.object(...)`); `S.isValidSync(...)` returns empty/`null` vs `node` `true` due to mutable CJS schema builder gaps. |
| 15 | `marked@18.4.0` | `aot-compatible` | **Partial** | Compiles unmodified (`47` JS fns); `marked.parse("# Hi")` returns empty/`null` vs `node` `"<h1>Hi</h1>\n"` (class fields / named class expressions / regex `.exec` groups). |
| 16 | `readable-stream@4.8.0` | `aot-compatible` | **Partial** | Compiles (`470` JS fns); `typeof PassThrough` evaluates `"object"` vs `node` `"function"`, Node stream runtime semantics remain unbridged. |
| 17 | `eventemitter3@5.0.4` | `aot-compatible` | **Supported (Direct AOT)** | Unmodified `new EventEmitter()`, `.on("inc", (n) => { x += n; })`, `.emit("inc", 3)` (`13` JS fns) -> `"3"` matches `node`. |
| 18 | `@radix-ui/react-dialog@1.3.4` | `web-only` | **Web-Only** | Accurately flagged `web-only` (`react-dom` / DOM portal deps); compiles only as passthrough elements without modal portal/focus/ESC dialog semantics. |
| 19 | `react-select@5.10.2` | `web-only` | **Web-Only** | Accurately flagged `web-only` (`react-dom` / DOM layout deps); compiles only as inert stub. |
| 20 | `@tanstack/react-table@9.3.1` | `aot-compatible` | **Supported (Headless Core) / Stateful Hook Partial** | Unmodified `createColumnHelper().accessor("firstName", { header: "First" })`, `typeof createCoreRowModel`, `typeof useTable` (`1,284` JS fns) match `node` (`function:function:function:firstName:First`). Stateful `useTable()` hook probe compiled cleanly and toggled local React `useState` sorting state, while `table.getRowModel` returned missing (`Rows: -1`) because `useTable` invokes React hooks/`@tanstack/react-store` `useSelector` inside external `node_modules` JS. |

**Combined Multi-Package Build & Acceptance Audit (`9` packages in 1 screen: `lodash`, `date-fns`, `uuid`, `eventemitter3`, `@tanstack/react-table`, `zod`, `zustand`, `react-hook-form`, `framer-motion`)**:
- Mandatory TypeScript validation & Web build: `tsc --noEmit` (`0` errors), `pingnative check` (without `--skip-typecheck`, `0` unsupported constructs), and `next build` (`3/3` static/app routes) all passed with `@types/node` installed.
- Standalone macOS `arm64` `.app` builds **without `--skip-typecheck`**: Debug & `--release` builds compiled cleanly (`executable: 9,585,488` bytes, generated `.pingnative/aot/src/lib.rs` lowers all 9 packages to real Rust calls after fixing `codegen.rs` `emit_expr_display` / `emit_bool_expr` / `emit_int_or_bool_expr`).
- Interactive Runtime Verification: `RuntimeHost` + `pingnative_app_aot` verified Framer Motion (`opacity 0 -> 1` at `350ms`), Zustand (`IncStore` `2 -> 3`), live Zod validation (`true -> false -> true`), RHF empty/valid submission (`Err: name is required` -> `Submitted: yes`), Lodash (`ping-native-engine`), `date-fns` (`5`), `uuid` (`true`), `eventemitter3` (`7`), and `@tanstack/react-table` `colHelper.accessor` (`customer`).
- `otool -L` + `strings` audit: links ONLY Apple system frameworks (`AppKit`, `CoreGraphics`, `CoreText`, `Foundation`, `Security`, `IOKit`, `Network`, `UserNotifications`, `AVFoundation`, `CoreLocation`, `LocalAuthentication`, `CoreBluetooth`, `Contacts`, `CoreFoundation`, `libSystem.B`, `libobjc.A`); **`0` WebKit / WKWebView / JavaScriptCore / V8 / Hermes / Node-API symbols or `.js` bundles**.

---

## Phase 13.4 — 100-Package Unmodified Baseline Pilot & 120-Package Summary (`macOS arm64`)

Measured against frozen commit `ef26c6a` with zero package-specific adapters or compiler fixes applied during measurement (`Next.js 16.5.1`, `React 19.3.1`, `TypeScript 7.0.2`, `Node v26.13.1`). Its `aot_worker` also uses `IrNativeApp`; results are a frozen compile/preview baseline, not generated executable package parity. Full 100-row table, failure clusters, and prioritized Phase 13.5 plan: [docs/PHASE_13_4_BASELINE_REPORT.md](PHASE_13_4_BASELINE_REPORT.md).

| Scope | Supported | Partial | WebOnly | ServerOnly | Unsupported | Direct AOT (% Candidates) | Existing Adapters |
|---|---:|---:|---:|---:|---:|---:|---:|
| **Phase 13.4 (`n = 100`)** | **2 (2.0%)** | 34 (34.0%) | 30 (30.0%) | 0 (0.0%) | 34 (34.0%) | **0 / 60 (0.0%)** (`31` compiled clean) | **2 / 2 (100.0%)** (`lucide-react`, `react-icons`) |
| **Combined (`n = 120`)** | **13 (10.8%)** | 38 (31.7%) | 34 (28.3%) | 0 (0.0%) | 35 (29.2%) | **4 / 68 (5.9%)** (`3.3%` of 120) | **9 / 9 (100.0%)** |

- **TS & Compile vs Runtime Gap (`100` pkgs)**: `99 / 100` passed `tsc --noEmit` and `55 / 100` (`55.0%`) compiled cleanly in AOT, yet only `2 / 100` (`2.0%`) achieved full verified native runtime support — proving compilation alone cannot be counted as compatibility.
- **Root-Cause Clusters**: `2` `js_aot.rs` stack overflows (`semver`, `@headlessui/react`), `24` `parser.rs` TSX syntax gaps (`const [x]`, hook destructuring, `as Type`), `18` UMD/CJS/barrel `Unknown identifier` misses, `29` pure-JS runtime evaluation mismatches (assignment-in-expr, `for...in`, mutable closure `Map`, `RegExp.exec` groups), plus `30` `WebOnly` DOM/Canvas/RAF libs, `2` unbridged `fetch` clients, `1` `new Proxy()` rejection (`mobx`), and `3` unbridged external React hook wrappers.
- **Phase 13.5 Status**: Committed through `e170682` (Phase 13.5F baseline). Preview-only shims and `PING-E1301` guards from 13.5F are superseded by Phase 13.6 below.

## Phase 13.6 — Production AOT Binary Differential & Real UI Library Audit

Verified by compiling standalone Rust binaries (`emit_full_app_crate` via `benchmarks/phase13_6/aot_worker` and `crates/pingnative-compiler/tests/aot_boundary.rs`, zero `pingnative-compiler` or `IrNativeApp` dependency) and executing them directly against live `node` (`benchmarks/phase13_6/run_phase13_6_aot_diff.mjs`, `phase13_6_results.json`).

### Production Binary Differential Suite (`7/7` Passed, `0` Failed)

| Case | Native Binary Output / Behavior | `node` Output / Result | Status |
|---|---|---|---|
| `lodash-es` (`camelCase`, `kebabCase`, `chunk`) | `helloWorld:foo-bar-baz:1,2,3` | `helloWorld:foo-bar-baz:1,2,3` | **Pass** |
| `zod` (`z.object({ name: z.string().min(2) }).safeParse`) | `true:false` | `true:false` | **Pass** |
| `requestAnimationFrame` + `cancelAnimationFrame` + `__PingJsEnv` closure | `raf:1:cancelled_skipped` | Parity (`rAF` callback 1 fires, cancelled ID 2 skipped) | **Pass** |
| `ResizeObserver` + `IntersectionObserver` + `matchMedia` + `getComputedStyle` + `getBoundingClientRect` + resize | `256\|true\|false\|16px\|256\|800` | Parity (`16px` style, live viewport resize triggers observers) | **Pass** |
| `<Portal onDismiss>` focus save/trap/restore & topmost `Escape` | `portals:0, State:false` | Parity (`Escape` dismisses portal & restores trigger focus) | **Pass** |
| Interactive button click state update | `Val:10` | Parity (`Val:10`) | **Pass** |
| `MutationObserver` unsupported DOM boundary | Compile error `PING-E1301` | — | **Pass** |

### Real Installed NPM UI Library Audit (`benchmarks/phase13_6/ui_matrix`, `130` NPM packages installed)

| Package (Pinned Installed Version) | Binary Compiled? | Diagnostic / Notes |
|---|---|---|
| `react-hook-form@7.93.0` | **Yes (`true`)** | Compiles cleanly to native AOT binary (`useForm`, `{...register}`, `watch`, `handleSubmit`) |
| `framer-motion@15.0.2` | **Yes (`true`)** | Compiles cleanly to native AOT binary (`ActiveMotion` frame-scheduled transitions) |
| `@tanstack/react-virtual@3.14.32` | **Yes (`true`)** | Compiles cleanly to native AOT binary alongside native `ResizeObserver`/`getBoundingClientRect` |
| `@radix-ui/react-dialog@1.3.4` | No (`false`) | Explicitly rejected with `PING-E1301` (`MutationObserver` not yet lowered in AOT) |
| `@radix-ui/react-popover@1.3.4` | No (`false`) | Explicitly rejected with `PING-E1301` (`document.createElement` unimplemented in AOT) |
| `@floating-ui/react@0.27.20` | No (`false`) | Explicitly rejected with `PING-E1301` (`document.createElement` unimplemented in AOT) |
| `react-select@5.10.2` | No (`false`) | Explicitly rejected with `PING-E1301` (`document.createElement` unimplemented in AOT) |
| `@mui/material@9.6.0` | No (`false`) | Explicitly rejected with `PING-E1301` (`document.createElement` unimplemented in AOT) |

---

## Phase 13.7 — Standard React DOM, Closure GC & UI Package Binary Verification

Verified by compiling standalone Rust binaries (`benchmarks/phase13_7/run_phase13_7_diff.mjs` + `crates/pingnative-compiler/tests/aot_boundary.rs`, zero `pingnative-compiler` or `IrNativeApp` dependency). Compilation alone is still **not** counted as complete UI widget parity.

### Compiled-Binary Parity & Diagnostic Suite (`7/7` Parity, `1/1` Diagnostic)

| Case | Category | Native Binary Output / Behavior | Status |
|---|---|---|---|
| `lodash_es_binary_parity` (`camelCase`, `kebabCase`, `uniq`) | Parity | `helloWorld:foo-bar-baz:1,2,3` (matches `node`) | **Pass** |
| `zod_validation_binary_parity` (`z.object`, `enum`, `safeParse`) | Parity | `true:false` (matches `node`) | **Pass** |
| `dom_document_element_model_binary` (`createElement`, `createElementNS`, `getElementById`, `querySelector`, `querySelectorAll`, `appendChild`, `insertBefore`, `removeChild`, `classList`, `style`, `focus`/`blur`) | Parity | `true\|true\|panel\|true\|1\|180px\|180\|true\|false\|0` | **Pass** |
| `mutation_observer_async_microtasks_binary` (`observe`, `takeRecords`, `disconnect`, async microtask delivery) | Parity | Observed childList/attribute mutation batching & cleanup (`DomTree`/`MutationObserverEngine`) | **Pass** |
| `closure_gc_and_raf_lifecycle_binary` (`requestAnimationFrame` + `cancelAnimationFrame` + `__PingClosureTable` GC) | Parity | rAF callback fires, canceled ID skipped, closure count bounded (`aot_boundary` `closure_gc_and_observer_lifecycle_stay_bounded_across_1000_frames` across 1,000 frames: `mid <= 32`, `end <= mid`) | **Pass** |
| `portal_and_observers_binary` (`<Portal>`, `ResizeObserver`, `IntersectionObserver`, `matchMedia`) | Parity | Portal focus/Escape dismissal + viewport resize observer parity | **Pass** |
| `get_selection_binary` (`getSelection()`) | Parity | Valid native Selection handle (`removeAllRanges`/`toString`) | **Pass** |
| `alert_unsupported_diagnostic` (`alert(...)`) | Diagnostic | Compile-time rejection with explicit `PING-E1301` | **Pass** |

### Updated Real Installed NPM UI Library Audit (`benchmarks/phase13_7/run_phase13_7_diff.mjs`, `8/8` Binary-Compiled)

| Package (Pinned Version) | Binary Compiled? | Observed Binary Execution & Honest Parity Boundary |
|---|---|---|
| `react-hook-form@7.93.0` | **Yes (`true`)** | Interactive submit verified in binary (`"Watch:ada@ping.dev:Sent:ok:ada@ping.dev"`). |
| `framer-motion@15.0.2` | **Yes (`true`)** | Mount/render verified (`"MotionBox"`); scheduled via `ActiveMotion`. |
| `@tanstack/react-virtual@3.14.32` | **Yes (`true`)** | Binary exports & runtime hooks verified (`"VirtualFn:function"`). |
| `@radix-ui/react-dialog@1.3.4` | **Yes (`true`)** | Unblocked by `MutationObserver` + `createElement`; button/label mount (`"OpenDlg"`, `"RadixDlg"`). Full interactive Radix portal focus/dismissal parity remains partial/ongoing. |
| `@radix-ui/react-popover@1.3.4` | **Yes (`true`)** | Unblocked by `DomTree`/`createElement`; button/label mount (`"OpenPop"`, `"RadixPop"`). Full popover positioning parity remains partial/ongoing. |
| `@floating-ui/react@0.27.20` | **Yes (`true`)** | Binary module & hook availability (`"Floating:function"`). Full DOM floating layout parity remains partial/ongoing. |
| `react-select@5.10.2` | **Yes (`true`)** | Binary module export (`"Select:object"`). Full complex dropdown/CSS-in-JS DOM layout parity remains partial/ongoing. |
| `@mui/material@9.6.0` | **Yes (`true`)** | Binary module export (`"MuiBtn:object"`). Full Emotion CSS-in-JS / DOM layout parity remains partial/ongoing. |

---

## Phase 13.8 — Real-World React UI Library Behavioural Parity (`darwin-arm64`)

Phase 13.8 (`benchmarks/phase13_8/run_phase13_8.mjs` -> `benchmarks/phase13_8/phase13_8_results_darwin.json`) verifies unmodified pinned NPM packages on `darwin-arm64` across three independent gates: **compiled (`9/9`)**, **mounted (`9/9`)**, and **interactive (`7/9` passed, `2/9` partial)**:

| Installed NPM Package | Compiled | Mounted | Interactive | Observed Result & Limitations (`darwin-arm64`) |
| :--- | :--- | :--- | :--- | :--- |
| `react-hook-form@7.93.0` | **Yes** | **Yes** | **Passed** | Validation, live typing, `handleSubmit`, and `reset()` all pass interactively. |
| `@radix-ui/react-dialog@1.3.4` | **Yes** | **Yes** | **Passed** | Initial closed state, trigger open (`portals:1`), `Escape` dismiss, outside click dismiss (`click_xy:5x5`), and `CloseBtn` click pass. |
| `@radix-ui/react-popover@1.3.4` | **Yes** | **Yes** | **Passed** | Initial closed state, trigger open (`RadixPopBody`), and `Escape` dismiss pass cleanly. |
| `@emotion/styled@11.14.1` | **Yes** | **Yes** | **Passed** | `ThemeProvider` + `styled.div\`...\`` compiles, mounts, and renders natively (`EmotionCard:ready:string`). |
| `framer-motion@15.0.2` | **Yes** | **Yes** | **Passed** | `motion.div` initial state -> trigger click + `step_frame` transition (`MotionState:false` -> `MotionState:true`) passes cleanly. |
| `@tanstack/react-virtual@3.14.32` | **Yes** | **Yes** | **Passed** | `useVirtualizer` + 500-row `<VirtualList>` materializes `VRow-0..VRow-17` and shifts to `VRow-7..VRow-27` after `scroll:400`. |
| `@mui/material@9.6.0` | **Yes** | **Yes** | **Passed** | `ThemeProvider`, `Tabs`, `TextField`, and `Button` compile, mount, and toggle interactively (`MuiCount:0` -> `1`); nested `createTheme` `palette.primary.main` deepmerge & full Emotion CSS-in-JS visual cascade remain partial. |
| `@floating-ui/react@0.27.20` | **Yes** | **Yes** | **Partial** | `useFloating()` mounts (`FloatingHook:object`); async `computePosition(...).then(...)` / DOM `offsetParent` geometry stays `pending`. |
| `react-select@5.10.2` | **Yes** | **Yes** | **Partial** | `Select` mounts with controlled `value` (`Selected:crm`); dropdown menu portal & keyboard `ArrowDown`+`Enter` rely on browser Select DOM menu elements. |

> **Platform boundary:** Phase 13.8 runtime results above were executed on `darwin-arm64` only. Windows, Linux (X11/Wayland), Android, and iOS Phase 13.8 behavioural verification remain pending native CI runs.
