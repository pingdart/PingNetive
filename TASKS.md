# PingNative Stabilization & Production Roadmap (`TASKS.md`)

> **Rule**: Never mark a task complete based on compilation alone. A task is complete only after implementation, automated tests, and applicable platform execution have been verified.

---

## Verification Ledger (Current State)

| Check / Target | Last Observed Result | Notes / Blockers |
| --- | --- | --- |
| `cargo fmt --all -- --check` | **Passed** (exit code `0`) | Verified across all workspace crates after all Phase 2 continuation edits. |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed** (exit code `0`) | Zero compiler/clippy warnings across `pingnative-css`, `pingnative-router`, `pingnative-runtime`, `pingnative-compiler`, `pingnative-renderer`, `pingnative-cli` (lib + bin + test targets). |
| `cargo check --workspace --all-targets` | **Passed** (exit code `0`) | Verified across all crates and targets. |
| `cargo test --workspace` | **Partial (`11/11` `pingnative-cli`, `12/13` `pingnative-compiler` -> fixed + hardened; re-run pending)** | Local run passed `11/11` `pingnative-cli` and `12/13` `pingnative-compiler`; fixed `codegen.rs` `native_call_async` emission, added WinHTTP HTTPS support (`winhttp.dll`), symlink-escape `filesystem` checks, `PushClip`/`PopClip` drawing commands, and Unicode/Telugu/emoji input tests; awaits full local `cargo test --workspace`. |
| `pnpm --filter @pingnative/core build` & `tsc` | **Passed** (`0` errors) | Both `pnpm --filter @pingnative/core build` and `pnpm --filter my-app exec tsc --noEmit` exited cleanly locally (`0` errors). |
| Android APK (`dev android` / `build android`) | **Pending Device Re-test** | Wired `pingnative_jni.c` (`nativeScrollBy`, `nativeHasFocusedInput`, `nativeTextInput`, `nativeKeyDown`, `nativeCallId`, `nativeResolveCall`), `PingNativeSurfaceView.kt` (IME keyboard, drag scroll, disconnect fallback), `PingNativeNativeFeatures.kt` (`clipboard`, `battery`, `network`, `filesystem`, `fetch`), and `android_dev_server.rs` (`/text`, `/key`, `/scroll`); awaits local APK rebuild + physical device test. |
| Windows Desktop (`dev desktop`) | **Pending Visual Re-test** | Upgraded `win32_preview.rs` with HiDPI, double buffering, `gdiplus.dll`, `WM_CHAR`/`WM_KEYDOWN` `<input>` editing, `WM_MOUSEWHEEL` scrolling; awaits `Stop-Process -Name pingnative` + `cargo run` locally. |
| iOS (`dev ios` / Xcode) | **Blocked on Windows Host** | Updated `pingnative_engine.h`, `PingNativeView.swift` (`UIKeyInput`, drag scroll, async `request_id`), and `PingNativeNative.swift` (`NWPathMonitor`, `URLSession` `fetch`); requires macOS + Xcode / iOS Simulator to compile and test. |
| `@pingnative/core` JS/TS Unit Tests | **Missing** | No Vitest/Jest/Node test suite yet. |

---

## Phase 1 — Complete Architecture Audit `[DOCS SYNCED — AWAITING BASELINE EXEC]`
- [x] Inspect every crate, package, platform template, and example app (`crates/*`, `packages/*`, `examples/my-app`).
- [x] Create and update [docs/IMPLEMENTATION_STATUS.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/IMPLEMENTATION_STATUS.md), [docs/REACT_COMPATIBILITY.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/REACT_COMPATIBILITY.md), [docs/NATIVE_API_MATRIX.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/NATIVE_API_MATRIX.md), [docs/COMPILER_SUPPORT.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/COMPILER_SUPPORT.md), [docs/RENDERER_ARCHITECTURE.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/RENDERER_ARCHITECTURE.md), [docs/PLATFORM_SUPPORT.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/PLATFORM_SUPPORT.md).
- [ ] Run local `pnpm --filter @pingnative/core build`, `pnpm --filter my-app exec tsc --noEmit`, `cargo test --workspace`, `dev desktop`, and `build android` checks to confirm all tests pass.

---

## Phase 2 — Compiler, Runtime, Input, Scroll & Network Stabilization (P0)
> None of the tasks below are marked `[x]` until local `cargo test`, `tsc`, and target device runs pass.
- [ ] **Task 1 — Compiler correctness (`P0-001`..`P0-002`)** *(Partial: strict `PING-E1001..E1007`, `<`/`<=`/`>`/`>=`/`%`/`.length` implemented & `clippy` clean; official `tsc` compiler API AST/type checking, dynamic objects/arrays, loops, closures, spread still pending)*.
- [ ] **Task 2 — Async runtime & `fetch` (`P0-003`)** *(Partial: `request_id`/`on_reject_event`/`cancel_async`, HTTP/HTTPS `fetch` (`winhttp.dll` OS TLS on Windows, `HttpURLConnection` on Android, `URLSession` on iOS), `.json()`, and `try/catch` around `fetch` implemented & `clippy` clean; general JS Promise state machines, timeouts/headers config, and shared `reqwest`+`rustls` evaluation still pending)*.
- [ ] **Task 3 — React compatibility** *(Pending: scalar `useState` + controlled `<input onChange>` + `<form onSubmit>` implemented; object/array `useState`, `useEffect`/`useRef`/`useContext`/`useMemo`/`useCallback`/`useReducer`, and dynamic list rendering remain open)*.
- [ ] **Task 4 — Native API correctness (`P0-004`, `P0-005`)** *(Partial: `NativeCapabilities` method-level honesty (`get_method_capabilities`), `Windows` `haptics`/`toast` honest disablement, `filesystem` `std::fs` sandbox separation from `Stor`, iOS `NWPathMonitor`, and Web `secureStorage` disablement implemented; real Keystore/Keychain/DPAPI, `camera`, `bluetoothLE`, `geolocation`, `microphone`, and Android `BiometricPrompt` remain pending)*.
- [ ] **Task 5 — Functional Native UI** *(Partial: `<input>` focus/caret/password masking/keyboard/IME & vertical viewport scrolling/`overflow-hidden` culling implemented; image/SVG decoding, nested/horizontal scroll, gradients/animations, text range selection, and accessibility semantics remain pending)*.
- [ ] **Task 6 — Verification** *(Pending: `cargo fmt` & `cargo clippy` pass; `cargo test --workspace`, `tsc`, Android APK, desktop UI, and iOS Xcode builds await execution verification)*.

---

## Phase 3 — Functional Cross-Platform Application Foundation (`0 / 10 Complete`)
- [ ] **All Rust workspace tests passing** (`cargo test -p pingnative-compiler compiles_native_device_api_calls_and_runtime_availability` + full `cargo test --workspace`).
- [ ] **HTTPS and production networking**: Evaluate shared `reqwest` + `rustls` (or complete headers/auth/redirects/timeouts across OS backends).
- [ ] **React object and array state**: Structured reactive state beyond scalar slots.
- [ ] **React lifecycle hooks**: `useEffect` + cleanup, `useRef`, `useContext`, `useMemo`, `useCallback`, `useReducer`.
- [ ] **Dynamic list rendering**: Runtime `.map()`, filtering, and stable keys over fetched arrays.
- [ ] **Secure storage**: Real Android Keystore / EncryptedSharedPreferences, Apple Keychain, and Windows DPAPI.
- [ ] **Image rendering**: PNG, JPEG, WebP, and SVG decoding + `DrawCommand::DrawImage`.
- [ ] **Dynamic routing**: `[param]` route matching, `useRouter`/`useParams`/`useSearchParams`, navigation history stack, and deep linking.
- [ ] **Android standalone release verification**: Multi-ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`) APK build + physical device verification (offline & online).
- [ ] **iOS standalone release verification**: Xcode build + Simulator/device execution verification on macOS.

---

## Phase 3B — Unified Rendering Engine & PingCSS (P0/P1)
- [ ] **Vertical Scroll & Drawing Clipping (Base)** *(Implemented & clippy clean; awaiting `cargo test` & device check)*: Viewport `scroll_y`/`scroll_by` + `PushClip`/`PopClip` implemented (`overflow-hidden` bounds + canvas/DC clip stack); nested `overflow-y-auto` / `overflow-x-auto` containers & inertial fling remain open.
- [ ] **Images & Icons**: Add image decoding (`<img>`, `next/image` subset, SVG/PNG/JPEG) and `DrawCommand::DrawImage`.
- [ ] **Visual Fidelity**: Add box shadows, gradients, opacity layers, transforms (`translate`/`scale`/`rotate`), and frame-based transitions/animations (`PingCSS`).
- [ ] **Text Input & Accessibility**: Add interactive text field caret/selection/IME bridge and semantic accessibility nodes (TalkBack / VoiceOver / UIA).
- [ ] **Unified Skia Evaluation**: Prototype a shared Skia GPU surface (`Vulkan`/`GL` on Android & Linux, `Metal` on iOS & macOS, `Direct3D`/`GL` on Windows) while keeping existing Skia/UIKit/GDI+ backends until integration tests pass.

---

## Phase 4 — Native Platform Services & Async Hardware Bridge (P1)
- [ ] **`P0-004` Honest Capability Reporting** *(Code implemented, `cargo check` passed; awaiting `cargo test` & `tsc`)*: Separated `supported`, `implemented`, `hardwareAvailable`, and `available` in [native.rs](file:///e:/Ravindra%20Projucts/PingNetive/crates/pingnative-runtime/src/native.rs) and [types.ts](file:///e:/Ravindra%20Projucts/PingNetive/packages/core/src/native/types.ts), stopped folding unverified hardware presence at compile time (`is_compile_time_unavailable`), and updated Web `secureStorage` in [storage_device.ts](file:///e:/Ravindra%20Projucts/PingNetive/packages/core/src/native/storage_device.ts) to honestly report `isAvailable: false`.
- [ ] **`P0-005` Async Hardware Result Bridge** *(Core bridge implemented & `cargo check` passed; awaiting hardware SDK handlers & device test)*: Added `request_id`/`target_slot`, `PendingAsyncCall`, `resolve_async`, `cancel_async` in [native.rs](file:///e:/Ravindra%20Projucts/PingNetive/crates/pingnative-runtime/src/native.rs), C ABI (`pingnative_engine_native_call_id`/`pingnative_engine_resolve_native_call`), JNI, Swift, and Android callbacks (wired for `clipboard`/`battery`/`network`; remaining sensors/camera/BLE/location pending).
- [ ] **`P0-006` Complete Primary Mobile Bindings**: Finish real Android (`CameraX`/`Camera2`, `BluetoothLeScanner`, `FusedLocationProvider`, `BiometricPrompt`, `NotificationManager`, `EncryptedSharedPreferences`) and iOS (`AVFoundation`, `CoreBluetooth`, `CoreLocation`, `LocalAuthentication`, `Keychain`, `UNUserNotificationCenter`) handlers.
- [ ] **OS Networking Stack**: Add native HTTP/HTTPS `fetch`, WebSocket, and streaming client in Rust runtime (`rustls`/native TLS) without relying on JS/WebView.

---

## Phase 5 — Router, Multi-ABI Builds & Developer Experience (P1/P2)
- [ ] **Nested Layouts & Dynamic Routing**: Render nested `layout.tsx` wrappers, resolve `[param]` routes, maintain navigation history (`back()`), and wire OS deep links in `codegen.rs` / `desktop_shell.rs`.
- [ ] **Multi-ABI Android Release Builds**: Compile `arm64-v8a`, `armeabi-v7a`, and `x86_64` native `.so` libraries in `build_android_apk` so standalone APKs run on all phones and emulators without a dev server.
- [ ] **Desktop Targets**: Add standalone Windows `.exe` bundler and evaluate macOS (AppKit/Metal) and Linux (X11/Wayland + D-Bus) backends.

---

## Phase 6 — Comprehensive Testing & Verification (P0/P1)
- [ ] Add automated TypeScript tests (`@pingnative/core` Web adapters, `stor`, `os`, `native.camera/bluetoothLE/geolocation/clipboard/getCapabilities`).
- [ ] Expand Rust integration tests covering compiler error diagnostics, `eval_expr` / `codegen` parity, scroll/clipping layout, and offline AOT state persistence.
- [ ] Set up Android instrumented / Gradle build verification tests and macOS XCTest / Simulator smoke tests for `examples/my-app`.
- [ ] Verify Web vs Android vs Desktop parity for `examples/my-app` routes (`/`, `/dashboard`, `/login`) including offline standalone execution with dev terminal closed.
