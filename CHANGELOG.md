# Changelog

All notable changes to **PingNative** are documented in this file.

## [`0.1.0-alpha.5` — Phase 13.8] — Real-World React UI Behavioural Parity, CSS-in-JS & W3C Event System (`macOS arm64`)

### Repository Stability, CSS-in-JS & W3C Events (`crates/pingnative-css`, `crates/pingnative-runtime`, `crates/pingnative-compiler`, `crates/pingnative-renderer`)
- **Zero-WebView Core Reconciliation (`eb6d9ba`)**: Preserved embedded WebView experiments on `exp/webview-checkout`, kept external OS browser checkout handoff (`checkout_server.rs`) and `fetch` `Response` parity on `main`, and verified zero `WebKit` / `JavaScriptCore` binary linkage via `otool -L`.
- **CSS-in-JS & PingCSS Cascade (`crates/pingnative-css/src/stylesheet.rs`, `dom.rs`, `browser.rs`, `parser.rs`)**: Added `CssStyleSheet` (`new CSSStyleSheet()`, `<style>.sheet`, `document.styleSheets`, `document.adoptedStyleSheets`, `insertRule`, `deleteRule`, `replaceSync`), CSS specificity + `!important` cascade, inherited `--var` / `var(--name, fallback)`, `@media` rules, pseudo-states (`:root`, `:hover`, `:focus`, `:focus-within`, `:active`, `:disabled`), transition interpolation & `@keyframes`, and `@emotion/styled` `styled.<tag>\`...\`` component lowering.
- **W3C 3-Phase Events & Compiler Parity (`dom.rs`, `browser.rs`, `js_aot.rs`, `parser.rs`, `renderer`)**: Added lock-free `Window -> Document -> ... -> target` capture/target/bubble propagation, `stopPropagation()`, `stopImmediatePropagation()`, `preventDefault()`, `composedPath()`, `{ capture, once, passive }`, constructors (`Event`, `CustomEvent`, `KeyboardEvent`, `MouseEvent`, `PointerEvent`, `TouchEvent`, `FocusEvent`, `InputEvent`), shared `__ping_js_call_method` dispatch (`push`/`pop`/`shift`/`unshift`/`reverse` & `Object.assign` writeback, `JSON`, `Promise`), compound `*.Root`/`*.Trigger`/`*.Portal`/`*.Close` lifecycle lowering, and `react-hook-form` `reset()` handler dispatch.
- **Empirical Verification (`darwin-arm64`, [docs/PHASE_13_8_REPORT.md](docs/PHASE_13_8_REPORT.md))**: `cargo fmt --all -- --check`, strict `clippy` (0 warnings), `cargo test --workspace` (**128 passed, 0 failed, 2 ignored** incl. 2,000-cycle DOM/CSS/event stress and AOT 5,000-closure portal/animation GC stress), **11/11** TS builds, **10/10** TS tests, Next.js **13/13** routes, `pingnative check --app examples/my-app` (`unsupported=0`), and `benchmarks/phase13_8/run_phase13_8.mjs` (**3/3** core parity, **9/9** UI binaries compiled & mounted, **7/9** interactive passed; `@floating-ui/react` and `react-select` partial; Windows/Linux/Android/iOS Phase 13.8 CI runs pending).

---

## [`0.1.0-alpha.5` — Phase 13.4 Baseline Audit] — 100-Package Unmodified Pilot & 120-Package Report (`macOS arm64`)

### Baseline Measurement Integrity & Results (`benchmarks/phase13_4/`, `docs/PHASE_13_4_BASELINE_REPORT.md`)
- **Zero-Modification Baseline (`commit ef26c6a`)**: Installed **100 additional pinned unmodified NPM packages** (`package.json` + `package-lock.json`) across 12 categories (excluding Phase 13.3's 20 packages) with zero compiler changes or new adapters, testing `pingnative deps check`, `tsc --noEmit`, unmodified `pingnative_compiler` compilation (`aot_worker`), and live `node v26.13.1` runtime parity on macOS `arm64`.
- **100-Package Honest Results**: `99/100` passed TypeScript, `55/100` (`55.0%`) compiled cleanly in AOT, while honest runtime classification yielded **`2/100` (`2.0%`) `Supported`** (`lucide-react`, `react-icons` via existing SVG extractor), **`34/100` (`34.0%`) `Partial`** (`29` JS output mismatches vs `node`, `3` unbridged external React hooks, `2` `typeof`-only HTTP `fetch` clients), **`30/100` (`30.0%`) `WebOnly`**, and **`34/100` (`34.0%`) `Unsupported`** (`33` compile diagnostics + `1` stack overflow on `semver`; `@headlessui/react` also crashed with stack overflow under `WebOnly`). Direct AOT runtime match was `0/60` (`0.0%`); existing adapter pass rate was `2/2` (`100.0%`).
- **Combined 120-Package Rollup & Prioritized Phase 13.5 Plan**: Across all **120 packages** (`20` Phase 13.3 + `100` Phase 13.4): **`13/120` (`10.8%`) `Supported`**, `38/120` (`31.7%`) `Partial`, `34/120` (`28.3%`) `WebOnly`, and `35/120` (`29.2%`) `Unsupported` (`4/68 = 5.9%` Direct AOT candidates / `3.3%` overall; `9/9 = 100%` existing adapters). Clustered failure root causes (`js_aot.rs` stack overflows, `parser.rs` TSX gaps, UMD/CJS exports, JS eval semantics, browser DOM/`fetch`/`Proxy`/external hooks) and prioritized Phase 13.5 plan (`P0`–`P2`, **pending review — not yet started**) are published in [docs/PHASE_13_4_BASELINE_REPORT.md](docs/PHASE_13_4_BASELINE_REPORT.md). Windows/Linux/Android/iOS Phase 13.4 runs remain pending.

---

## [`0.1.0-alpha.5` — Phase 13.3 Update] — Universal 20-Package NPM Pilot & Core AOT Hardening (macOS `arm64`)

### Core Compiler, Resolver & Runtime Improvements (`crates/pingnative-compiler`, `crates/pingnative-runtime`)
- **Pure-Rust `Date` & OS CSPRNG (`web_apis.rs`)**: Added `js_date_new`, `js_date_now_ms`, `js_date_parse_ms`, `js_date_utc_ms`, `js_date_call` (`get*`/`set*`/`toISOString`/`getTimezoneOffset`), `is_js_date_object`, and `js_crypto_get_random_values` backed by `fill_os_csprng_bytes` (`date_and_csprng_helpers_match_ecmascript_utc_calendar`). Fixed missing macOS `BTreeMap` import in `native.rs`.
- **Resolver Honesty & Infinite-Loop Fixes (`resolver.rs`, `js_aot.rs`)**: Fixed `probe_source_file` truncating dotted `.esm`/`.legacy-esm` stems, suppressed false `process.binding` addon error on `lodash`'s `freeProcess.binding` guard, added recursive intra-package DOM/`react-dom` scan (`scan_pkg_dom_and_hazards`) accurately flagging `@radix-ui/react-dialog`/`@react-spring/web`/`react-select`/`react-use` as `web-only`, and added monotonic progress guards + selective barrel loading (`compile_module_file_filtered`).
- **General JS/TS & TSX AOT Upgrades (`js_aot.rs`, `parser.rs`, `ir.rs`, `interpreter.rs`, `codegen.rs`)**: Added module `captures` seeding inside functions (`uuid` `REGEX`), shared mutable closure scopes, `arguments`, `Function.prototype.bind`/`.call`/`.apply`, `UnaryPlus`, `instanceof`/`in`, `?.` optional chaining, comma sequences & multi-var declarations, deep member assignments (`Chain`), ES5 `new Ctor()` + `Ctor.prototype.*`, TSX `typeof`/`new Date`/`Date.*`/`JsMethodCall`/module-level const fallback, and fixed Rust codegen `E0499`/`E0308`/`E0268` (`verifies_closures_bind_date_regex_and_ctor_prototype_js_aot`).
- **20-Package Pilot & Combined Zero-JS Audit (`docs/NPM_COMPATIBILITY.md`)**: Tested 20 pinned unmodified packages against `node` ground truth (`11` supported across 7 adapters + 4 direct AOT [`date-fns`, `uuid`, `eventemitter3`, `@tanstack/react-table` column helpers; stateful `useTable()` hook explicitly tested and marked partial `Rows: -1`], `4` partial [`yup`, `marked`, `ky`, `readable-stream`], `4` `web-only`, `1` rejected [`@reduxjs/toolkit` `PING-E1301` Proxy]), fixed `codegen.rs` `emit_expr_display`/`emit_bool_expr`/`emit_int_or_bool_expr` lowering so compiled binaries emit real JS/TS/Zod calls rather than `(0)`, verified 9-package combined full-typecheck `tsc`/`pingnative check`/`next build` (`3/3`), standalone debug & `--release` macOS `arm64` `.app` (`9,585,488 B`, zero WebView/JS engines via `otool -L` & `strings`), interactive `RuntimeHost` transitions (Motion `0->1`, Zustand `2->3`, RHF empty/valid submit, Zod `true->false->true`), and `102/102` active workspace Rust tests (`clippy` 0 warnings), `11/11` TypeScript packages, `8/8` core, `2/2` compiler, and `examples/my-app` `next build`. Windows/Linux/Android Phase 13.3 CI runs remain pending.

---

## [`0.1.0-alpha.5` — Phase 13.2 Update] — Standard NPM Dependency Compatibility Engine & Linux/Windows Parallel Verification

### Direct JS/TS Package AOT, Native Adapters & Security (`crates/pingnative-compiler`, `crates/pingnative-runtime`, `crates/pingnative-renderer`)
- **Direct Package AOT (`js_aot.rs`, `resolver.rs`)**: Added `JsCompilerSession`, `JsParser`, `emit_rust_js_bundle`, and `extract_icon_svg_from_file` compiling installed ESM/CJS/TS `node_modules` libraries and `GenIcon`/`createLucideIcon` SVG definitions directly to Rust without V8/Hermes/WebView (`compiles_arbitrary_node_modules_js_and_cjs_packages_with_node_parity`), plus lockfile resolution (`pnpm-lock.yaml`, `package-lock.json`, `yarn.lock`).
- **Expanded Protocol & UI Adapters (`web_apis.rs`, `native.rs`, `socketio.rs`, `parser.rs`, `lib.rs`)**: Added `HttpResponseDetails` / `http_fetch_detailed` headers, interceptors, `AxiosError` (4xx/5xx/`ERR_CANCELED`); Zod `array`/`enum`/`literal`/`union`/`nullable`/`default`/`url`/`uuid`/`regex`/`issues` via pure-Rust `RegExp`; Zustand partial merge & `BinOp::Sub`; Lodash helpers; React Hook Form `{...register}` + `watch` + `errors` + deferred `<form>` `handleSubmit`; `ActiveMotion` frame-scheduled transitions; pure-Rust `SocketIoClient` (RFC-6455 + Engine.IO v4 + Linux OpenSSL `pn_linux_tls_*`); and `PING-E1306` secret guards (`firebase-admin`, Razorpay `key_secret`).
- **OS CSPRNG & Parallel Isolation (`web_apis.rs`, `linux_services.c`, `pingnative-renderer`)**: Switched `crypto.randomUUID()` to `fill_os_csprng_bytes` (`BCryptGenRandom` on Windows, `/dev/urandom` on Unix), guarded renderer cache tests with `layout_test_guard()`, and fixed `PnSecretSchema` trailing `reserved` fields. Verified `101/101` Windows parallel tests (`2,903,552 B` release EXE) and `96/96` Linux WSL2 parallel tests under `dbus-run-session` (`20,624,232 B` ELF, `ldd` & `xvfb-run` clean).

---

## [`0.1.0-alpha.5`] — Virtualized Rendering, Sustained 60s Benchmarks & Six-Platform Accessibility

### Lazy Virtualized Rendering & Layout Optimization (`packages/core`, `crates/pingnative-compiler`, `crates/pingnative-runtime`, `crates/pingnative-renderer`, `crates/pingnative-css`)
- **Cache Thrashing & Clone Elimination (`layout.rs`, `lib.rs`, `pingnative-css`)**: Replaced clear-all thrashing at `TEXT_MEASURE_CACHE` (`4096`) / `WRAP_TEXT_CACHE` (`2048`) capacity with zero-alloc lookup + FIFO ring eviction, removed recursive `LayoutNode::clone()` inside `collect_commands` paired with leaf viewport culling, and added bounded thread-local `STYLE_PARSE_CACHE` (`512` cap).
- **Universal `VirtualList`, `VirtualGrid` & `SectionList`**: Added semantic Web virtual components + pure `computeVirtualWindow` in `@pingnative/core` (`8/8` tests), lazy IR lowering without pre-instantiation in `pingnative-compiler` (`20/20` tests), and `O(1)`/`O(#deltas)` variable-height materialization, overscan, coordinate-targeted nested scrolling, `onEndReached`, and keyboard navigation in `pingnative-renderer` (`14/14` tests).
- **Scaling & 60s Sustained Telemetry (`crates/pingnative-cli`, `macos_host.m`)**: `VirtualList` `500`/`5,000`/`50,000`/`100,000` items measure `0.418`/`0.373`/`0.387`/`0.367 ms` warm mean (`~353×` speedup on `5,000` items vs `131.518 ms` flat) and `VirtualGrid` `50,000` measures `1.799 ms`; live `60s` Cocoa presentation ran **`59.70 FPS`** (`3,582` frames, `avg_draw_ms=0.62`, `p95=2.40 ms`, `max_rss_kib=108000`); `pingnative bench --sustained --sustained-secs 60` verified `60s` each across 6 workloads (`0–5` dropped frames).

### Native SDK Honesty, Cancellation, Lock Regression & Six-Platform Accessibility
- **Request Cancellation & Probe vs Capture Audit (`packages/core`, `crates/pingnative-runtime`, `docs/NATIVE_API_MATRIX.md`)**: Propagated `_requestId` cancellation to native bridges on `AbortSignal`/`TIMEOUT`, handled `method == "cancel"` inside `NativeRuntime::call_module`, made `win32::notify` fail closed (`UNSUPPORTED`) rather than calling modal `alert()`, and marked probe-only / partial capabilities honestly (`Pending`: Windows `notifications`, `biometrics.authenticate`, `bluetooth.scan`/`bluetoothLE.scan`, Linux `camera.capture`).
- **iOS Re-Entrancy Test & Cross-Target Accessibility**: Verified **`7/7` iOS Simulator XCTests (`0` skipped, `2.408s`)** incl. `testMediaLockReentrancyRegression`, wired unified `AccessibilityNode` / `pingnative_engine_accessibility_json` across macOS `NSAccessibilityChildren`, iOS `UIAccessibilityElement`, Android `AccessibilityNodeProvider` (`PingNativeSurfaceView.kt` / `pingnative_jni.c`), Win32 `UiaNode`, Linux `collect_atspi_tree` (`list`/`table`/`list-item`/`heading`), and `.github/workflows/ci.yml` `--sustained --sustained-secs 1` check.

---

## [`0.1.0-alpha.4`] — Universal Hardware SDK Parity, FPS Telemetry & Atomic Migration

### Native Hardware SDK & Lock Safety (`packages/android`, `packages/ios`, `crates/pingnative-runtime`, `crates/pingnative-renderer`, `packages/core`)
- **Android Hardware SDK (`packages/android/template/`)**: Wired official Android SDK modules inside `PingNativeNativeFeatures.kt`, `MainActivity.kt` (`onActivityResult`, `onRequestPermissionsResult`, `onDestroy` cleanup), and `PingNativeSurfaceView.kt` (`onDetachedFromWindow` cleanup) for `camera`, `videoRecorder`, `microphone`, `audioPlayer`, `geolocation`, `bluetooth`, `bluetoothLE`, `biometrics`, `contacts`, `filePicker` (SAF), `notifications`, `backgroundTask`, `accelerometer`, `gyroscope`, `magnetometer`, `orientation`, and `permissions`, plus optional `<uses-feature android:required="false">` declarations (awaiting Android SDK/emulator CI).
- **Windows Hardware DLLs & UIA (`native.rs`, `win32_preview.rs`, `lib.rs`)**: Added dynamic `LoadLibraryW` bindings (`winmm.dll` audio, `comdlg32.dll`/`shell32.dll` file dialogs, `bthprops.cpl` Bluetooth, `winbio.dll` Windows Hello, `kernel32.dll` `SetThreadExecutionState`), portable `UiaNode` accessibility tree extraction + `WM_GETOBJECT` bridge, and honest capability unit tests (`13/13` renderer, `21/21` runtime on macOS; `windows-latest` CI configured).
- **Linux Hardware Probes (`linux_services.c`, `native.rs`)**: Added V4L2 camera probe (`VIDIOC_QUERYCAP`) and `libdbus-1.so.3` BlueZ/fprintd probes (ELF execution targets `ubuntu-latest` CI).
- **Apple Deadlock Fix & Real Audio Playback Verification (`PingNativeNative.swift`, `native.rs`, `main.rs`)**: Fixed a non-reentrant `mediaLock` deadlock in iOS `handleAudioPlayer` / `handleMicrophone` stop where synchronous callbacks fired before lock release, verified real PCM WAV `AVAudioPlayer` playback (`play -> seek -> setVolume -> pause -> stop`) on both macOS and iOS Simulator (`6/6` XCTests in `1.801s`), and added default TCC privacy keys to generated macOS/iOS `Info.plist` files.
- **Universal `@pingnative/core` Contract (`packages/core`)**: Added `AbortSignal` `CANCELLED` cancellation, `TIMEOUT` rejection, and bridge-forwarded `permissions.{check,request}` (`7/7` tests).

### Performance Telemetry & Migration Security (`crates/pingnative-renderer`, `crates/pingnative-cli`, `.github/workflows/ci.yml`)
- **Presented FPS & Expanded Benchmarks**: Added `PINGNATIVE_PERF_FPS=1` in `macos_host.m` (`55.04 FPS` presented over 20 frames, `0.96 ms` `avg_draw_ms`), plus `5,000`-row flat list (`174.19 ms` — highlighting list virtualization), text-input/scroll, `120`-image/SVG tree, and `1,000`-cycle RSS growth (`-864 KiB`) in `pingnative bench`.
- **Atomic & Conflict-Guarded Migration (`scanner.rs`, `cli`)**: Added atomic temp+rename writes, SHA-256 original/migrated/created checksum tracking in `.pingnative/migration-report.json`, and `--revert` conflict rejection requiring `--force` (`20/20` CLI tests).
- **CI Artifact & Matrix Expansion**: Expanded `pingnative docs-matrix` to 27 modules and added Linux benchmarks, macOS FPS/XCResult, Windows smoke run, and Android test compilation artifacts in `.github/workflows/ci.yml`.

---

## [`0.1.0-alpha.3`] — Universal Native Hardware SDK & Cross-Platform Release Stabilization

### Native Hardware SDK (`crates/pingnative-runtime`, `packages/ios/template`, `packages/core`)
- **Apple Hardware Framework Integrations (`macOS` & `iOS`)**: Linked `AVFoundation`, `CoreLocation`, `LocalAuthentication`, `CoreBluetooth`, and `Contacts` in `crates/pingnative-runtime/build.rs` and implemented native adapters in `macos_services.m` & `PingNativeNative.swift` for `camera` (`capture`/`hasFlash`), `microphone` (`record`/`stop`), `audioPlayer` (`play`/`pause`/`stop`/`seek`/`setVolume`), `geolocation` (`getCurrentPosition`), `bluetoothLE` (`isEnabled`/`scan`), `biometrics` (`authenticate`/`getBiometryType`), `contacts` (`getAll`), `filePicker` (`pickFile`/`pickSaveFile`/`pickMultiple`/`pickDirectory`/`pick`), `share`, `notifications` (`schedule`/`register`/`cancel`), `backgroundTask` (`register`/`finish`), and live Apple TCC `permissions.check` (`76/76` active workspace tests + `1/1` live TLS test; `6/6` iOS Simulator XCTests; `6/6` `@pingnative/core` tests).

### Performance Protection & Startup Telemetry (`crates/pingnative-renderer`, `crates/pingnative-cli`)
- Bounded macOS `NSCache.countLimit = 128`, added `text_and_wrap_caches_stay_bounded_and_clear_on_invalidation` + `layout_test_guard`, added `PINGNATIVE_PERF_LOG=1` AppKit first-frame presentation instrumentation (`ttff_ms` / `first_draw_ms`), ran `10x` launch variance profiling (`300.8 ms` P50 wall / `149.18 ms` P50 TTFF), and added `identicalUncachedUs` + synthetic `500`-list, `192`-grid, and `60`-tick benchmarks to `pingnative bench`.

### Compiler & Reversible Migration (`crates/pingnative-compiler`, `crates/pingnative-cli`)
- Added `on*` callback prop forwarding into custom child components (`<ActionCard onSelect={() => ...} />`), verified batched state, keyed reordering, `useEffect` unmount cleanup (`19/19` compiler tests), and nested layout ordering.
- Upgraded `pingnative migrate` with reversible `--apply --yes` / `--revert` backup manifests (`.pingnative/migrate-backup/`) and safe `localStorage` -> `@pingnative/core` `stor` rewrites (`--dry-run` default).

---

## [`0.1.0-alpha.2`] — Performance & Independent Packaging Stabilization

### Performance (`crates/pingnative-renderer`, `crates/pingnative-runtime`, `crates/pingnative-css`)
- Eliminated `31.68 ms` warm layout bottleneck -> `0.224 ms` warm `compute_layout` mean / `0.434 ms` warm `state->frame` mean on `examples/my-app` via bounded text/wrap caches (`TEXT_MEASURE_CACHE`/`WRAP_TEXT_CACHE`), CoreText `CTFontRef`/`NSFont` caches (`256` cap), intrinsic memoization, `LayoutFrameCache`, display-list skip, and `StateStore` batching.
- Bundled standalone `@pingnative/{css,router,runtime,renderer}/crate` Rust sources and SHA-256 checksummed host CLI binary inside `@pingnative/cli/native-bin`, added initial `pingnative migrate`, and verified clean outside-repo `.tgz` macOS/iOS/Web/Android-sync builds.

---

## [`0.1.0-alpha.1`] — Initial Developer Preview

- Added `pingnative info`, `doctor`, `check`, `inspect`, `bench`, `clean`, Wayland client + X11 XIM + AT-SPI D-Bus registration + opt-in `PINGNATIVE_HEADLESS=1`, NIST CAVP SHA-256 verification, `!os.isDebug` demo token guard, MIT `LICENSE`, and Developer Preview documentation suite (`7e5be42`).
