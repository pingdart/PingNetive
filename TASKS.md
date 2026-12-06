# PingNative Stabilization & Production Roadmap (`TASKS.md`)

> **Rule**: Never mark a task complete based on compilation alone. A task is complete only after implementation, automated tests, and applicable platform execution have been verified.

---

## Verification Ledger (Current State)

| Check / Target | Last Observed Result | Notes / Blockers |
| --- | --- | --- |
| `cargo fmt --all -- --check` | **Passed** (exit code `0`) | Verified across all workspace crates. |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed** (exit code `0`) | Zero compiler/clippy warnings across all 6 workspace crates (`lib` + `bin` + `test` targets). |
| `cargo test --workspace` | **Passed (`53/53` tests)** | `13/13` `pingnative-cli` (including multi-ABI `android.abis` config + CRM E2E), `16/16` `pingnative-compiler`, `3/3` `pingnative-css`, `8/8` `pingnative-renderer`, `2/2` `pingnative-router`, `11/11` `pingnative-runtime`. |
| `pnpm --filter @pingnative/core build` & `test` | **Passed (`5/5` Node ESM tests, `0` TS errors)** | Verified `defineConfig`, `os`, `stor`, `filesystem`, `native.secureStorage` fail-closed behavior, and bridge checks. |
| `pnpm --filter my-app exec tsc --noEmit` & `build` | **Passed** (`0` errors, Next.js 16.5.0) | Verified `/`, `/dashboard`, `/customers`, `/customers/[id]`, `/login`, `/api/health`, `/api/auth/login`, `/api/customers`. |
| Android Multi-ABI Build (`build android --app examples/my-app --aab`) | **Passed (`arm64-v8a`, `x86_64`, `armeabi-v7a`)** | Built all 3 Rust `.so` ABIs + CMake JNI `.so`s + `app-debug.apk` (`8,965,296` bytes) + `app-debug.aab`. Configurable via `--abi` CLI flag and `android.abis` in `pingnative.config.ts`. |
| Android Standalone Offline Emulator QA (`emulator-5554`, `x86_64`) | **`12/14` Checklist Verified** | Verified `--no-streaming` ADB install, offline launch without dev server, native `x86_64` `.so` loading, Counter/Font state updates, Gboard IME English input (`Kiran`), viewport scroll/clipping, local PNG + SVG, dynamic `/customers/[id]` + `Back`, `Stor` persistence across `am force-stop`, `AndroidKeyStore` AES-256-GCM seal (`54` bytes) & unseal, offline error path, and zero crashes. Live Gboard Unicode Telugu/emoji typing (ADB `input` is ASCII-only; Unicode rendering & Rust engine tests pass) and live post-reconnect HTTPS auth endpoint verification remain open. |
| Windows Desktop (`DesktopShellApp` / `win32_preview.rs`) | **E2E Engine Verified; Interactive Window Open** | `PingEngine<DesktopShellApp>` CRM tests pass across all routes (`13/13` CLI tests); standalone desktop `.exe` installer pending. |
| iOS (`dev ios` / Xcode) | **Blocked on Windows Host** | Multi-step async `flushNativeCalls` and Keychain `isAvailable` wired in Swift; compilation & Simulator/device execution require macOS + Xcode. |

---

## Android Standalone Acceptance Checklist (`12 / 14` Verified on `emulator-5554`)
- [x] APK installation successful (`adb -s emulator-5554 install --no-streaming -r ...`, `Success` in `0.811s`)
- [x] Application launches without development server (dev servers stopped, `adb reverse --remove-all`, `svc wifi/data disable`)
- [x] AOT native library loads successfully (`lib/x86_64/libpingnative_app_aot.so` + `libpingnative_jni.so`, `arm64-v8a` + `armeabi-v7a` also packaged)
- [x] Counter and state updates work (`Counter: 0 -> 2`, `System Sans -> System Serif`, `Accounts: 4 · MRR $9800` -> `1 · $650`)
- [x] Native keyboard and text input work (`Kiran` typed into search input on emulator)
- [ ] Telugu and emoji input work *(Unicode Telugu `హైదరాబాద్`/`విజయవాడ` rendering verified on emulator and Telugu/emoji `PingEngine::text_input` tests pass in Rust, while live Gboard IME Telugu/emoji entry could not be injected via ADB ASCII `input text`)*
- [x] Scrolling and clipping work (`adb shell input swipe` on `/customers` reveals `Kiran Varma` with viewport clipping & scrollbar)
- [x] Local PNG and SVG rendering works (`pingnative-badge.png` + inline `<svg>` shapes rendered across CRM & Login)
- [x] Dynamic routing and back navigation work (`/customers` -> `/customers/cust_01` -> `Back` via `RouterHistory`)
- [x] Persistent storage survives app restart (`System Serif` and `Session active (pn_tok_dev@pingnative.dev)` restored after `am force-stop`)
- [x] Android Keystore encryption and decryption work (`logcat` confirmed `AndroidKeyStore AES-256-GCM sealed key=auth_token bytes=54` & `unsealed key=auth_token`)
- [x] Offline network failures are handled correctly (no crash offline; clean error handling verified)
- [ ] HTTPS authentication works after reconnecting *(Wi-Fi/5G restored cleanly on emulator, `HttpURLConnection` handler wired, WinHTTP TLS tests pass, while `/login` on Android seals directly via Keystore rather than hitting an external HTTPS server)*
- [x] No fatal exceptions or native crashes (`0` `FATAL EXCEPTION` / `UnsatisfiedLinkError` / `SIGSEGV` / `Rust panic` across all test runs)

---

## Phase 1 — Complete Architecture Audit `[COMPLETE]`
- [x] Inspect every crate, package, platform template, and example app (`crates/*`, `packages/*`, `examples/my-app`).
- [x] Keep [docs/IMPLEMENTATION_STATUS.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/IMPLEMENTATION_STATUS.md), [docs/REACT_COMPATIBILITY.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/REACT_COMPATIBILITY.md), [docs/NATIVE_API_MATRIX.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/NATIVE_API_MATRIX.md), [docs/COMPILER_SUPPORT.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/COMPILER_SUPPORT.md), [docs/RENDERER_ARCHITECTURE.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/RENDERER_ARCHITECTURE.md), and [docs/PLATFORM_SUPPORT.md](file:///e:/Ravindra%20Projucts/PingNetive/docs/PLATFORM_SUPPORT.md) synchronized.

---

## Phase 2 & 3 — Stabilization & Cross-Platform Foundation `[ANDROID OFFLINE + MULTI-ABI VERIFIED; iOS PENDING macOS]`
- [x] **Compiler diagnostics, structured state & hooks**: `53/53` workspace tests + `clippy` clean, inline JSX `strong`/`span` text ordering fixed, `StrLen` array length fix, multi-arg `native.*` `"|"` forwarding, `await native.*` async continuation + C ABI `drain_c_native_calls` queue refresh.
- [x] **Multi-ABI Android APK & AAB packaging (`arm64-v8a`, `x86_64`, `armeabi-v7a`)**: `--abi`, `--aab`, `--release` flags + `android.abis` config + `--no-streaming` ADB install fix.
- [x] **CRM Demo (`examples/my-app`) & `@pingnative/core` tests**: `5/5` Node ESM tests, `next build` (9 routes), and standalone Android offline execution (`12/14` verified on `emulator-5554`).
- [ ] **Remaining Android checks**: Manual Gboard IME Telugu/emoji input test on emulator/device + live external HTTPS endpoint test + signed release keystore build.
- [ ] **iOS standalone verification**: Blocked on Windows host; requires macOS + Xcode / Simulator run.

---

## Phase 4 — Hardware SDKs, Production Packaging & Desktop Targets (P1/P2)
- [ ] Android signed release APK/AAB & Play signing config; iOS `.ipa`/archive signing on macOS.
- [ ] Remaining hardware SDK async capture (`camera`, `bluetoothLE`, `geolocation`, `microphone`, Android `BiometricPrompt`).
- [ ] Standalone Windows `.exe`/installer, macOS native AppKit/Metal host, Linux native X11/Wayland/Vulkan host, unified Skia GPU evaluation, and optional build-time `tsc` AST verification.
