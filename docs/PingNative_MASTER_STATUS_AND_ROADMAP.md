# PingNative — Master Development Status & Future Roadmap

**Snapshot:** 9 December 2026  
**Version:** `0.1.0-alpha.5` (internal Developer Preview — Phase 13.8 on `darwin-arm64`)  
**Zero-WebView Core Base:** `eb6d9ba` (above `84dca81`; embedded WebView experiments isolated on `exp/webview-checkout` at `a1de978`)
**Repository:** https://github.com/pingdart/PingNetive  
**License:** MIT (reported package metadata)  
**Next milestone:** `0.1.0-beta.1`, conditional on release gates  
**Publication:** Public npm publication and GitHub release have not been performed according to the reports.

> This snapshot includes local source inspection and validation on macOS `aarch64` against `948ad48` plus uncommitted Phase 13.5F working-tree changes. It is not a remote CI run or six-platform package audit. Historical platform and package results are not latest-commit tests; implementation does not establish cross-platform behavior.

## 1. What is PingNative?

PingNative is a cross-platform application framework intended to let developers use one React-style TypeScript/TSX codebase with Next.js App Router conventions and PingCSS styling to build websites and native applications.

- Web: standard Next.js and React DOM, including SSR/SEO where supported by the application.
- Native: supported TypeScript/TSX subset compiled through IR and generated Rust into native machine code using LLVM.
- Native release architecture excludes WebView, Hermes, V8 and embedded JavaScript execution engines. This is the architectural requirement; binary dependency audits remain a release check.
- OS-specific hosts provide rendering, input and native services. Application developers should not need to write Kotlin, Swift or platform C code for supported features.
- Full JavaScript, TypeScript, React, Next.js and npm ecosystem compatibility is **not** claimed.

### Architecture

```mermaid
flowchart TD
    A[React-style TSX + Next.js conventions + PingCSS] --> B[CLI / TypeScript semantic validation]
    B --> C[Next.js web pipeline]
    B --> D[TSX parser and IR]
    C --> E[React DOM / SSR / SEO]
    D --> F[Rust AOT code generation / LLVM]
    F --> G[PingRuntime + PingEngine]
    G --> H[State / routing / layout / virtualization / native bridge]
    H --> I[Android / iOS / Windows / macOS / Linux hosts]
```

## 2. Status terminology

| Status | Meaning |
|---|---|
| Verified (reported) | A supplied report describes a successful build or test on the stated host. |
| Historical | Verified at an earlier commit, not necessarily current HEAD. |
| Implemented | Code is reported present; execution evidence may be missing. |
| Partial | Only a subset, probe, fallback or limited operation exists. |
| Pending / blocked | Required work or evidence is missing. |

## 3. Development history

| Milestone / commit | Reported achievements |
|---|---|
| Phase 1–2 / `d7948bd` | Compiler diagnostics, typed IR, runtime and native capability checks, input, filesystem and HTTP groundwork. |
| Phase 3 / `b620687` | Structured state, hooks, array operations, async, dynamic routing, CRM demo, native secure storage. |
| Android / `c0c2de5`, `3fdda87`, `36ce7e5` | Multi-ABI builds, JSON bridge, IME, TLS and Keystore tests, request timeouts, startup/threading fixes. |
| Windows / `4068f3a` | Standalone GUI EXE, Win32 rendering, UTF-16 input, DPAPI/WinHTTP verification. |
| Apple / `2c53515` | AppKit/CoreGraphics macOS host, universal app/DMG, iOS Xcode and simulator builds. |
| Phase 5 / `21d07b7` | Linux host and native services groundwork, packaging, TS semantic validation, capability docs and CI configuration. |
| Alpha.1 / `7e5be42` | Wayland/X11 code, CLI doctor/check/inspect/bench, npm tarball Web tests, initial release docs. |
| Alpha.2 / `69e5d0f` | Bounded layout caches, incremental layout, batching, Context providers, independent macOS/iOS SDK builds. |
| Alpha.3 / `df3844e` | Apple hardware adapters, reversible migration, callback props, stress benchmarks. |
| Alpha.4 / `42031b5` | Android hardware SDK expansion, Windows bindings, Linux probes, cancellation contract, accessibility groundwork, iOS media lock fix. |
| Alpha.5 / `970a51d` | Lazy VirtualList/VirtualGrid/SectionList, cache complexity fixes, sustained macOS benchmark, migration/security regressions. |
| Phase 11 / `b789488` | Windows and Android regression builds, monotonic scheduler, virtualization filter/sort/removal fixes, independent Windows SDK build. |
| Latest / `32e8a3d` | GDI font/DC cache, Windows 60/120 Hz telemetry, Android JNI UTF-16 conversion, independent Android SDK builds, enterprise workload regression. |

## 4. What has been completed

### 4.1 Core compiler and developer programming model

- [x] TSX lexer/parser, IR lowering, Rust code generation and native AOT entrypoints.
- [x] TypeScript compiler API semantic validation and unsupported-feature diagnostics.
- [x] Function components, props, supported custom hooks, conditional JSX and supported array operations.
- [x] Structured state (scalars, objects, arrays), functional state updates and batching.
- [x] Supported `useState`, `useEffect`, `useReducer`, `useRef`, `useMemo`, `useCallback`, dynamic/nested Context providers and forwarded callback props.
- [x] Supported sequential async/await, error handling and native asynchronous bridge.
- [x] Next.js-style file routing, dynamic routes, route params/query/history and nested layout groundwork/tests.
- [x] Compatibility scanner for existing Next.js applications.
- [ ] Full React/TypeScript semantic parity, arbitrary npm dependencies, complex JavaScript constructs and DOM-dependent libraries are not established. Server API routes remain server-side.

### 4.2 PingCSS, PingEngine and rendering

- [x] Tailwind-style utility parser, typed styles, flex/grid layout, responsive utilities within supported subset.
- [x] Draw command pipeline for rectangles, text, images, SVG and clipping.
- [x] Native input, focus, scroll and custom fonts; Telugu/emoji handling added with platform-specific verification levels.
- [x] Bounded text/wrap/font/style/subtree caches, incremental layout, display-list reuse and leaf viewport culling.
- [x] Windows GDI cached memory DC, bounded HFONT cache and reusable UTF-16 buffer.
- [x] Lazy VirtualList, VirtualGrid and SectionList; fixed/variable heights, overscan, keys, nested scroll and onEndReached support reported.
- [x] Virtualization stale-row delta pruning for filtering/sorting/removal and keyboard focus regression test.
- [x] Monotonic 60/120 Hz benchmark scheduler, idle-frame skipping, deadline/compute overrun counters.
- [x] Native drawing telemetry on macOS, Windows and Android emulator.
- [ ] Long-text editing optimization, complete screen-reader QA, full CSS fidelity, advanced animation and optional GPU compositor improvements remain.

### 4.3 Native platform hosts

| Target | Host/backend | Latest reported evidence | Remaining |
|---|---|---|---|
| Web | Next.js / React DOM | Latest report: production build, 9 routes; TypeScript checks pass | Browser compatibility and application E2E QA |
| Windows | Win32/GDI/GDI+/ClearType | Latest report: standalone EXE, smoke, 60/120 Hz drawing and Rust tests | Full UIA, installer, hardware QA |
| Android | Kotlin Canvas/JNI + AOT libraries | Latest report: ARM64/x86_64 APK/AAB builds, 5/5 emulator tests | Physical ARM64 tests, signed distribution, hardware QA |
| macOS | AppKit/CoreGraphics/CoreText | Historical Alpha.5 `970a51d`: universal app/DMG and 60s drawing | Latest `32e8a3d` regression, signing/notarization |
| iOS | UIKit/CoreGraphics/Swift | Historical Alpha.5 `970a51d`: device compilation, simulator 7/7 | Latest regression, physical iPhone, signed IPA |
| Linux | X11/Wayland/Cairo/Pango | Host code and packaging reported implemented | Actual ELF compile, live X11 and Wayland, native services and package tests |

Five of six targets have current or historical execution/build verification. Linux is the only target without reported native execution. Only Windows, Android and Web have the latest reported local verification; do not label all six latest-commit verified.

### 4.4 Native SDK and security

The last reported capability inventory covers 27 modules. That number describes API surface, not 27 fully verified hardware implementations per platform.

| Area | Implemented/reported progress | Remaining evidence |
|---|---|---|
| Device, battery, network | Platform adapters and capability detection | Runtime availability/permission accuracy across hosts |
| Filesystem / persistent storage | Isolated storage roots, traversal/symlink checks, structured values | Race-condition and lifecycle audit |
| Secure storage | Android Keystore, Apple Keychain, Windows DPAPI; Linux Secret Service code | Linux real keyring; app isolation and signed-device tests |
| HTTPS | Android HTTP, Apple URLSession, WinHTTP; Linux OpenSSL code | Linux TLS verification, failure/cancellation matrix |
| Camera/video/microphone/audio | Android and Apple adapters expanded; Windows bindings and Linux probes | Physical capture/playback/recording and platform parity |
| Bluetooth/BLE, GPS, biometrics, contacts | Platform-specific adapters/probes and permission handling | Actual hardware operations and unsupported methods clearly classified |
| File picker, clipboard, share, notifications, background tasks, sensors | Platform-specific implementations/partial coverage | Delivery, OS lifecycle, capability and permissions QA |
| Request lifecycle | JSON bridge, request IDs, AbortSignal, timeout/cancel and safe error paths | Verify underlying OS operation actually stops, exactly-once completion and late callbacks |
| Accessibility | Shared accessibility tree, Apple elements, Android node provider, Win32 UIA groundwork, Linux AT-SPI code | Actual screen-reader navigation, focus/actions and virtualized content |

Security work already reported: SHA-256 vault namespace derivation and standard test vectors, log token redaction, Keychain identity/access controls, fail-closed secure storage, TLS checks, production demo-token guard, iOS media lock regression fix and JNI astral Unicode output conversion. Hashing a namespace does not itself enforce access control. Probe-only APIs must remain partial/pending; no fabricated data or plaintext fallback.

### 4.5 CLI, migration and independent SDK

- [x] Project generator and 11 versioned workspace npm packages.
- [x] CLI commands: `info`, `doctor`, `devices`, `routes`, `compile`, `check`, `inspect`, `dev`, `build`, `bench`, `clean`, `docs-matrix`, `migrate`.
- [x] Migration dry-run, explicit apply approval, backup manifest, SHA-256 conflict detection and rollback.
- [x] Staged native SDK crates/templates, host CLI checksum verification and external tarball installation.
- [x] Outside-repository Web, Windows, Android native build verification; historical macOS and iOS independent builds verified.
- [ ] Outside-repository Linux native build; latest Apple external regression.
- [ ] Public npm distribution and GitHub release require approval.

Build commands (host toolchains required; flags should be confirmed against `--help`):

```bash
pingnative doctor
pingnative check --app examples/my-app
pingnative migrate --app examples/my-app --dry-run
pingnative build windows --app examples/my-app --release
pingnative build android --app examples/my-app --release --abi arm64-v8a,x86_64 --aab
pingnative build macos --app examples/my-app --release --arch universal --dmg
pingnative build ios --app examples/my-app --release
pingnative build linux --app examples/my-app --release --deb
pingnative bench --app examples/my-app --json
```

## 5. Latest verification and benchmark baseline

### Independent audit and Phase 13.9A recovery (`darwin-arm64`, `recovery/phase13-9a` @ `4777a9b`, based on `26abb01`; not pushed)

Current defensible status: **Phase 13.8 Advanced Alpha.** Commit `b666254` (reported Phase 13.9 / Windows `9/9` interactive) is not in this checkout and its results are **unverified**.

| Check | Measured result |
|---|---|
| `cargo fmt --all -- --check` | Pass (failed on `26abb01`) |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass, 0 warnings (failed on `26abb01` with 5 warnings) |
| `cargo test --workspace` | **131 passed, 0 failed, 2 ignored** (CLI 23+1, compiler 39 + `aot_boundary` 5, CSS 4, renderer 19, router 2, runtime 39+1) |
| Phase 13.7 production binary differential | **7/7** parity, **1/1** diagnostic |
| Phase 13.8 core parity | **3/3** |
| Phase 13.8 UI matrix | **9/9** compiled, **9/9** mounted, **7/9** interactive (`react-select` keyboard selection fails; `@floating-ui/react` reference probe invalid in plain Node) |
| Release macOS `.app` binary audit | `3,374,160 B`; Apple system frameworks only; 0 WebKit/JavaScriptCore/V8/Hermes/QuickJS/compiler-evaluator strings; 0 `.js` files |
| TypeScript / Web | 11/11 builds, 10/10 tests, Next.js 13/13 routes |
| Windows, Linux, Android, iOS | Not re-run in this audit |

Open correctness gaps (not implemented): `Map`/`Set` object-identity semantics, `WeakMap`/`WeakSet`, silent `Null` on some unknown-call paths, `Proxy` (rejected with `PING-E1301`). The Rust-test count differed from earlier reports (`128`/`134`); earlier Windows/macOS figures are historical and not reproduced here. Package-specific adapters (`axios`, `zod`, `zustand`, `react-hook-form`, `framer-motion`, etc. in `adapters.rs`) are distinct from direct `node_modules` source AOT and should be reported separately.

### Latest macOS (`darwin-arm64`) Phase 13.8 report (`eb6d9ba` + Phase 13.8)

| Check | Measured result (`darwin-arm64`) |
|---|---|
| Rust formatting (`cargo fmt --all -- --check`) | Pass |
| Strict Clippy (`-D warnings`) | Pass, zero warnings |
| Rust workspace (`cargo test --workspace`) | **128 passed, 0 failed, 2 ignored** (CLI `23`+`1`, compiler `37` + `aot_boundary` `5`, CSS `4`, renderer `19`, router `2`, runtime `38`+`1`) |
| TypeScript package builds | **11/11** |
| TypeScript tests | Core `8/8` + compiler `2/2` (`10/10`) |
| Next.js `my-app` production build | **13/13** routes (`Next.js 16.5.0`) |
| Phase 13.8 Core Parity (`benchmarks/phase13_8/run_phase13_8.mjs`) | **3/3** passed (CSSStyleSheet/cascade, W3C 3-phase events, Promise/JSON/Object.assign AOT) |
| Phase 13.8 UI Behavioral Matrix (unmodified NPM packages) | **9/9 compiled**, **9/9 mounted**, **7/9 interactive passed** (`react-hook-form`, `@radix-ui/react-dialog`, `@radix-ui/react-popover`, `@emotion/styled`, `framer-motion`, `@tanstack/react-virtual`, `@mui/material`), **2/9 partial** (`@floating-ui/react`, `react-select`) |
| Native binary audit (`otool -L`) | `ZERO_WEBVIEW_ZERO_JS_ENGINE_VERIFIED` (no WebKit / JavaScriptCore / V8 / Hermes) |
| Windows / Linux (X11 & Wayland) / Android / iOS Phase 13.8 | Pending native CI / cross-host runs |

### Prior Windows-host report (`32e8a3d`)

| Check | Reported result |
|---|---|
| Rust formatting | Pass |
| Strict Clippy | Pass, zero warnings |
| Rust workspace | 82/82 (CLI 20, compiler 20, CSS 3, renderer 17, router 2, runtime 20) |
| TypeScript package builds | 11/11 |
| TypeScript tests | Core 8/8 + compiler 2/2 |
| Next.js example | Typecheck and 9/9 routes built |
| Android emulator | 5/5 instrumentation tests, 11.145 s |
| Total latest explicitly counted passing tests | 97 (82 + 10 + 5; not a cross-host aggregate) |
| Remote GitHub CI | Unverified; unauthenticated API returned 404 |

### Rendering and performance

| Metric | Reported value | Scope |
|---|---:|---|
| Windows 5,000 flat rows, first layout | 90.790 ms (previously 1,587.267 ms) | Latest Windows |
| Windows 5,000 flat rows, warm | 89.859 ms (previously 976.989 ms) | Latest Windows |
| Windows identical uncached layout | 0.4176 ms (previously 3.1777 ms) | Latest Windows |
| Windows 100,000-item VirtualList | 0.381 ms warm | Previous Phase 11 `b789488` |
| macOS 100,000-item VirtualList | 0.367 ms warm | Historical Alpha.5 |
| macOS 50,000-tile VirtualGrid | 1.799 ms warm | Historical Alpha.5 |
| Windows 60 Hz native drawing | 60.02 FPS, 60 s; P95 draw 4.08 ms | Latest Win32 callback telemetry |
| Windows 120 Hz native drawing | 120.02 FPS, 60 s; 22 deadline misses, 11 compute overruns | Latest Win32 callback telemetry |
| Windows CLI 60 Hz workloads | 6/6 at 60.00 FPS, 60 s each, zero reported drops | Latest scheduler benchmark |
| Windows CLI 120 Hz workloads | 5/6 at 120 FPS; text editing 101.19 FPS | Latest scheduler benchmark |
| Text editing 120 Hz P95 | 17.9354 ms; 1,783 reported drops | Latest; accounting requires review |
| Android emulator drawing | 60 FPS over ~2.017 s, 121 frames | Latest Choreographer/Canvas test |
| macOS native drawing | 59.70 FPS over 60 s | Historical Alpha.5 |
| Android cold launch | 351 ms | Previous Phase 11 `b789488`, am start measurement |

**Interpretation:** Warm virtual layout excludes initial dataset creation and may not include physical display presentation. Win32 paint and Android frame callbacks do not prove compositor presentation. Different hosts and benchmark implementations cannot be used for direct competitive speed claims. At 120 Hz the total frame budget is 8.33 ms; the reported text-editing P95 exceeds that budget. Investigate dropped-frame accounting: 7,200 expected vs 6,072 completed is roughly 1,128 missing slots, not 1,783; metrics may describe overlapping events.

### Artifact sizes

| Artifact | Bytes | Approx. MiB | Scope |
|---|---:|---:|---|
| Windows example EXE | 1,897,984 | 1.81 | Latest report |
| Android independent APK | 4,797,951 | 4.58 | Latest report |
| Android independent AAB | 4,554,352 | 4.34 | Latest report |
| macOS universal executable | 3,519,760 | 3.36 | Historical Alpha.5 |
| macOS universal app bundle | 4,322,071 | 4.12 | Historical Alpha.5 |
| macOS DMG | 2,344,144 | 2.24 | Historical Alpha.5 |
| Linux | Not verified | — | Pending |

Executables, bundles and compressed packages have different contents. These are not comparable installed application sizes.

### Enterprise workload coverage

Reported engine regression: 25,000-row CRM filter/sort, 10,000-thread email navigation, 120 chat append operations, 5,000-tile HRM grid, accessibility roles and cache bounds. These are synthetic workloads, not completed production business applications.

## 6. Immediate next work — beta blockers

Keep the current version at Alpha.5 until the following release gates have evidence. Priority and acceptance targets below are proposed, not completed work.

| ID | Priority | Task | Acceptance evidence | Status |
|---|---|---|---|---|
| B01 | P0 | Linux toolchain and native host | Rust build/tests/Clippy, real ELF, X11/Xvfb and Wayland/Weston runs, no silent headless fallback | Pending |
| B02 | P0 | Linux services and packaging | TLS valid/invalid tests, real keyring Secret Service, native input, accessibility, DEB/RPM/AppImage install where supported | Pending |
| B03 | P0 | Linux independent SDK | Fresh external tarball project builds and launches without framework checkout | Pending |
| B04 | P0 | Latest Apple regression | Current commit macOS native bundle + iOS simulator tests, external SDK builds, Keychain/TLS/media-lock checks | Pending |
| B05 | P0 | Authenticated six-platform CI | Workflow run IDs, exact commit, green required jobs, logs and downloadable artifacts | Pending |
| B06 | P0 | Text editing optimization | Profile long text, incremental wrapping/shaping/layout, Unicode/IME tests, target P95 below 8.33 ms on same 120 Hz benchmark | Pending |
| B07 | P0 | Accurate frame telemetry | Separate scheduled/completed/drawn/presented/deadline misses/overruns/idle skips; no duplicate drop counts | Partial |
| B08 | P0 | Native lifecycle/security audit | FFI ownership, bidirectional JNI Unicode, underlying cancellation, timeouts, GDI cleanup, storage isolation, migration conflict protection | Partial |
| B09 | P0 | Physical mobile hardware | Android/iPhone capture, audio, BLE, GPS, biometrics, permissions, secure storage and lifecycle tests | Blocked: devices not attached |
| B10 | P1 | Production packaging/signing | Signed Android APK/AAB, iOS IPA, notarized macOS DMG, Windows MSI/MSIX, Linux packages | Blocked/partial: credentials/tooling |
| B11 | P1 | Accessibility QA | Real platform screen readers, focus, virtual-list semantics and actions | Partial |
| B12 | P1 | Enterprise application QA | Real reference apps with networking, data, navigation, scrolling, memory and accessibility | Partial: synthetic coverage |

### 6.1 Linux execution plan

Use Ubuntu 24.04 on WSL2, a VM, real Linux desktop or authenticated CI. A dedicated Linux checkout is preferable to building on a mounted Windows drive. WSL/Xvfb/Weston can verify protocol paths, but also test an actual desktop session for integration.

1. Install/check Linux Rust, C compiler, required X11/Wayland/Cairo/Pango/Fontconfig/GdkPixbuf/OpenSSL/Secret Service libraries, Node/pnpm and packagers.
2. Check out the same source commit; run workspace tests and strict Clippy.
3. Build Linux ELF; inspect dependencies and verify actual X11 and Wayland windows separately.
4. Verify rendering/input/IME, TLS, real keyring, clipboard/dialogs, native capabilities and accessibility.
5. Install and launch generated packages on a clean environment; repeat using external npm tarballs.
6. Record exact commands, logs, package sizes, environment and failures in documentation.

### 6.2 Text engine optimization plan

Do not replace the renderer merely because the growing-string stress test is slow. Profile first. Evaluate efficient text storage, incremental paragraph/line layout, bounded shaping caches, visible-line rendering and caret-only redraws. Test normal multiline editing separately from adversarial unspaced strings. Preserve Unicode grapheme behavior, IME composition, selection, cursor, deletion and undo. Repeat the 60-second 60/120 Hz workloads on identical hardware with P50/P95/P99, CPU, RSS and separate presentation metrics. A proposed 120 Hz processing target is P95 below 8.33 ms, with enough headroom for drawing.

### 6.3 CI verification plan

Repository Actions: https://github.com/pingdart/PingNetive/actions

Authenticate locally using authorized repository access; do not place credentials in docs or logs. Confirm all required jobs on the release candidate SHA (Linux/Web, Windows, Android, macOS/iOS). Configured jobs are not passing jobs. A 404 without authentication does not establish a workflow failure or success.

## 7. Release roadmap after beta blockers

| Stage | Planned work | Release condition |
|---|---|---|
| Alpha.5 stabilization (now) | B01–B12, bug fixes, regression and documentation | Keep alpha while required evidence is missing |
| Internal Beta.1 | Feature freeze, verified six targets and independent build paths, known limitations | Required CI/runtime/security gates pass; explicitly document hardware/signing exclusions if beta scope is restricted |
| Beta updates | Hardware SDK parity, accessibility, installation experience, real app QA and performance fixes | Stable compatibility contract and reproducible tests |
| Release candidate | Signing/installer verification, clean machine tests, API freeze, security review | No known release-blocking defects within supported scope |
| v1.0 | Stable documented supported subset, SDK/CLI distribution, support policy and release process | Explicit release approval and all production gates for advertised targets |

### Later feature work (not current beta scope)

- **Phase 13 — Standard NPM Compatibility (Selected APIs; Phase 13.7 Standard React DOM, Closure GC & X11 Verified)**:
  - `PingResolver` (`crates/pingnative-compiler/src/resolver.rs`), `PingAOT` (`crates/pingnative-compiler/src/js_aot.rs` direct ESM/CJS/TS compilation + `__PingJsEnv` lexical closures + `__PingClosureTable` slot reuse & BFS mark-and-sweep GC + differential `node` parity + real `node_modules` `GenIcon`/`createLucideIcon` SVG extraction), `PingBridge` (`adapters.rs`, Axios headers/interceptors/4xx/5xx `AxiosError`/cancel, Zod extended schemas & pure-Rust `RegExp`, Zustand merge/`subscribe`/`BinOp::Sub`, Lodash helpers, React Hook Form `{...register}`/`watch`/`errors`/`handleSubmit`, Framer Motion `ActiveMotion` transitions, live RFC-6455 + Engine.IO v4 `SocketIoClient` in `socketio.rs`, Firebase/Razorpay + `PING-E1306` secret guards), OS CSPRNG `crypto.randomUUID()` (`BCryptGenRandom` / `/dev/urandom`), and `pingnative deps check|list|inspect|report`.
  - **Phase 13.6 & 13.7 Production AOT DOM, Observer, React Hook & Portal Engine**: Replaced preview-only 13.5F shims with production Rust AOT lowerings (`crates/pingnative-runtime/src/{dom,browser}.rs` `DomTree`, `MutationObserverEngine`, `aot_*`, `StateRootsScope`) and live `PingEngine` overlay portals (`PortalSpec` in `crates/pingnative-renderer/src/{layout,lib}.rs`: z-order stacking, click isolation & outside dismissal, focus save/trap/restore, `Tab` trap, topmost `Escape` dismissal, `Dialog`/`Menu`/`Tooltip` accessibility roles) for `requestAnimationFrame`, `cancelAnimationFrame`, `performance.now()`, `ResizeObserver`, `IntersectionObserver`, `MutationObserver`, `matchMedia`, `getComputedStyle`, `getBoundingClientRect`, `getSelection()`, `document.createElement`/`createElementNS`/`getElementById`/`querySelector`/`querySelectorAll`, Element attributes/`classList`/`style`/`focus`/`blur`, `useLayoutEffect`, `forwardRef` (`try_parse_const_component`), and `createPortal`/`<Portal>`.
  - **Linux X11 `xvfb-run` Fix (`P0-006`)**: Replaced drift-prone `elapsed_ms += 16` loop accounting with `pn_monotonic_ms()`, added `XSetLocaleModifiers("@im=none")` before `XOpenIM` to prevent headless Xvfb XIM stalls, and bounded `XPending` drain in `crates/pingnative-renderer/src/linux_host.c`.
  - **Production Binary Differential & Real UI Audit (`benchmarks/phase13_7/run_phase13_7_diff.mjs` + `crates/pingnative-compiler/tests/aot_boundary.rs`)**: Executed standalone generated native binaries (zero compiler/IR crate dependency) vs live `node` / DOM semantics: **7/7** differential cases passed (`lodash-es`, `zod`, Document/Element hierarchy/selectors/styles, `MutationObserver`, closure GC + rAF across 1,000 frames with `mid <= 32` & `end <= mid`, Portal/ResizeObserver/IntersectionObserver/matchMedia, `getSelection()`), plus **1/1** expected compile-time rejection (`alert` -> `PING-E1301`). All **8/8** pinned UI NPM packages (`react-hook-form@7.93.0`, `framer-motion@15.0.2`, `@tanstack/react-virtual@3.14.32`, `@radix-ui/react-dialog@1.3.4`, `@radix-ui/react-popover@1.3.4`, `@floating-ui/react@0.27.20`, `react-select@5.10.2`, `@mui/material@9.6.0`) now compile to native binaries (`react-hook-form` interactive form submit verified end-to-end -> `Watch:ada@ping.dev:Sent:ok:ada@ping.dev`, while full widget CSS-in-JS / DOM layout fidelity across Radix/Select/MUI/Floating UI remains partial).
  - **Platform Verification (Phase 13.7)**: Windows `cargo fmt`, strict `clippy`, and `cargo test --workspace` **119/119 passed, 0 failed, 0 ignored**, release EXE `3,108,352 B` (0 JS/WebView symbols, `WIN_SMOKE_EXIT=0`); Linux WSL2 `Ubuntu-24.04` `cargo fmt`, strict `clippy`, and `dbus-run-session` `cargo test --workspace` **114/114 passed, 0 failed, 0 ignored**, ELF `2,863,144 B` (`ldd` clean, `FORBIDDEN_HITS=NONE`, Wayland smoke `0`, X11 `xvfb-run` smoke `0`, X11 window teardown `0`); Android multi-ABI APK `6,955,669 B` (`ANDROID_FORBIDDEN_HITS=0` across all 6 `.so` libs) and `connectedDebugAndroidTest` **5/5 passed (45s)** on `emulator-5554`; TypeScript **11/11** packages + Next.js `16.5.0` **11/11** static pages + TS tests **10/10** (`compiler` 2/2, `core` 8/8). Only `macos_live_https_urlsession_post` (`#[cfg(target_os = "macos")]`) has `#[ignore = "live external HTTPS check"]`. Live macOS/iOS binary re-verification awaits an Apple host (`P13-10`).
- Broaden TypeScript and React compatibility without introducing a native JS VM; improve module resolution, supported hooks and third-party adapters.
- Expand PingCSS layout/style fidelity, transitions, transformations and optional GPU compositor after profiling.
- Complete real hardware operations and platform parity; add NFC/USB/advanced sensors only where appropriate.
- Improve existing Next.js migration, dependency adapters and reversible transformations.
- Expand application targets to TV/wearables after desktop/mobile stabilization; these are roadmap ideas, not verified platforms.
- Developer documentation website, examples, debugging tooling, compatibility checker, plugin ecosystem and public SDK release after approval.
- Reproducible equivalent-workload benchmarks against other frameworks; do not claim superiority from the current data.

## 8. Documentation maintenance guide

| Document | Update when |
|---|---|
| `TASKS.md` | Every task changes status; include acceptance evidence and blocker |
| `README.md`, `QUICKSTART.md` | Developer workflow, supported targets or installation changes |
| `COMPATIBILITY.md`, `docs/COMPILER_SUPPORT.md`, `docs/REACT_COMPATIBILITY.md` | Supported syntax/hooks/Next.js features or diagnostic changes |
| `docs/NATIVE_API_MATRIX.md` | Native method implementation/capability changes; regenerate from metadata |
| `docs/PLATFORM_SUPPORT.md` | Platform build, runtime, hardware or signing verification changes |
| `docs/IMPLEMENTATION_STATUS.md` | Latest commit and actual test results |
| `docs/RENDERER_ARCHITECTURE.md` | Layout, scheduler, rendering, virtualization or accessibility changes |
| `docs/BENCHMARKS.md` | Reproducible measurements with commit, host, scope and historical comparison |
| `SECURITY.md` | Security guarantees, limitations or reporting policy change |
| `CHANGELOG.md`, release notes | Version or release milestone changes |
| This master status document | End of each phase; consolidate the verified state and next tasks |

### Recommended status record for every future update

```text
Task ID:
Status: Not started / In progress / Implemented / Verified / Blocked
Commit SHA:
Host / OS / architecture / toolchain:
Commands executed:
Test counts (passed / failed / skipped):
Artifact paths, sizes and checksums:
Benchmark workload and measurement scope:
CI run ID / evidence:
Remaining limitations:
Next action:
```

Do not overwrite previous host results with new host results. Label historical numbers. Mark CI, physical hardware and signing independently. Do not mark a task complete merely because its implementation exists.

## 9. Final release decision for this snapshot

**Current version: `0.1.0-alpha.5` (Phase 13.9 verified on `win32-x64`).**

Phase 13.9 on `win32-x64` verified `3/3` core parity, `9/9` UI packages compiled/mounted/interactive (including `@floating-ui/react@0.27.20` and `react-select@5.10.2`), `7/7` `aot_boundary` tests, `39/39` compiler unit tests, `4/4` CSS, `22/22` renderer, `2/2` router, `38/38` runtime, `22` CLI (`1` ignored), `11/11` TS builds, Next.js `13/13` routes, strict Clippy, `cargo fmt`, and `dumpbin /dependents` release binary audit (`0` WebView/JS engine deps). See `docs/PHASE_13_9_REPORT.md`. Cross-platform re-verification on Linux, macOS, Android, and iOS remains pending their respective target hosts/runners before bumping to `0.1.0-beta.1`.

No repository files have been modified by this consolidation. No build, commit, push, publication or CI execution has been performed here. The proposed priorities and beta acceptance criteria should be reviewed by the project owner.
