# PingNative Stabilization & Production Roadmap (`TASKS.md`)

> **Rule**: Never mark a task complete based on compilation alone. A task is complete only after implementation, automated tests, and applicable platform execution have been verified.

---

## Verification Ledger (Current State)

| Check / Target | Last Observed Result | Notes / Blockers |
| --- | --- | --- |
| `cargo fmt --all -- --check` | **Passed** (exit code `0`) | Verified across all workspace crates after final edits. |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed** (exit code `0`) | Zero compiler/clippy warnings across all 6 workspace crates (`lib` + `bin` + `test` targets). |
| `cargo test --workspace` | **Passed (`55/55` tests)** | `13/13` `pingnative-cli`, `16/16` `pingnative-compiler`, `3/3` `pingnative-css`, `8/8` `pingnative-renderer`, `2/2` `pingnative-router`, `13/13` `pingnative-runtime`. |
| `pnpm --filter @pingnative/core build` & `test` | **Passed (`5/5` Node ESM tests, `0` TS errors)** | Verified `defineConfig`, `os`, `stor`, `filesystem`, `native.secureStorage` fail-closed behavior, and bridge checks. |
| `pnpm --filter my-app exec tsc --noEmit` & `build` | **Passed** (`0` errors, Next.js 16.5.0) | Verified `/`, `/dashboard`, `/customers`, `/customers/[id]`, `/login`, `/api/health`, `/api/auth/login`, `/api/customers`. |
| Android Multi-ABI Debug + Release Build (`--aab` / `--release --aab`) | **Passed (`arm64-v8a`, `x86_64`, `armeabi-v7a`)** | Built debug (`app-debug.apk`: `10,178,036` bytes; `app-debug.aab`: `4,797,201` bytes) and release (`app-release-unsigned.apk`: `6,075,056` bytes; `app-release.aab`: `5,909,318` bytes). External `PINGNATIVE_ANDROID_KEYSTORE*` env-var signing supported; release signing awaits external keystore credentials. |
| Android Instrumentation Tests (`PingNativeInstrumentedTest` on `emulator-5554`, `x86_64`) | **Passed (`3/3` tests, `238.96s`)** | Executed via `am instrument -w` on API 37 `emulator-5554`: live Android `InputConnection` Telugu/ZWJ-emoji/skin-tone/flag composition & single-grapheme deletion (`liveTeluguAndEmojiImeCompositionDeletesWholeGraphemeClusters`), `AndroidKeyStore` AES-256-GCM sealing of pipe-containing values & UI token redaction (`androidKeystoreSealsPipeContainingTokensAndCleanUiRedactsToken`), and live TLS HTTPS `POST` to `https://httpbin.org/post` + DNS error handling (`liveHttpsPostSucceedsAndInvalidHostReturnsStructuredError`). |
| Windows Desktop (`DesktopShellApp` / `win32_preview.rs`) | **E2E Engine Verified; Interactive Window Open** | `PingEngine<DesktopShellApp>` CRM tests pass across all routes (`13/13` CLI tests); standalone `.exe` installer pending. |
| iOS (`dev ios` / Xcode) & Physical Mobile Hardware | **Blocked on Windows Host / Pending Hardware** | Structured JSON arg parsing & bounded (`depth < 32`) async drain wired in Swift; compilation & Simulator/device execution require macOS + Xcode, and physical ARM64/ARMv7 device verification requires attached phones. |

---

## Android Standalone & Instrumented Acceptance Checklist (`14 / 14` Verified on `emulator-5554`)
- [x] APK installation successful (`adb -s emulator-5554 install --no-streaming -r ...`, debug & `androidTest` APKs installed cleanly)
- [x] Application launches without development server (standalone offline execution + `nativeCreate` verified)
- [x] AOT native library loads successfully (`lib/x86_64/libpingnative_app_aot.so` + `libpingnative_jni.so`, `arm64-v8a` + `armeabi-v7a` also packaged)
- [x] Counter and state updates work (`Counter: 0 -> 2`, `System Sans -> System Serif`, reactive filters)
- [x] Native keyboard and text input work (`InputConnection` & English search input verified on emulator)
- [x] Telugu and emoji input work (`PingNativeInstrumentedTest`: live `InputConnection` `setComposingText`/`commitText` `"హైదరాబాద్"` + `" 🚀👨‍👩‍👧👍🏽🇮🇳"` & single-grapheme `KEYCODE_DEL` deletion verified on `emulator-5554`)
- [x] Scrolling and clipping work (viewport scrolling & `overflow-hidden` clip stack verified on `/customers`)
- [x] Local PNG and SVG rendering works (`pingnative-badge.png` + inline `<svg>` shapes rendered across CRM & Login)
- [x] Dynamic routing and back navigation work (`/customers` -> `/customers/cust_01` -> `Back` via `RouterHistory`)
- [x] Persistent storage survives app restart (`Stor` values restored cleanly across `am force-stop`)
- [x] Android Keystore encryption and decryption work (`PingNativeInstrumentedTest`: `AndroidKeyStore` AES-256-GCM seals & unseals pipe-containing tokens `"pn_tok|alpha|β🚀"` and `auth_token` without UI/log exposure)
- [x] Offline network failures are handled correctly (`liveHttpsPostSucceedsAndInvalidHostReturnsStructuredError` verified non-empty structured error on unreachable host; UI shows explicit unverified/offline notice)
- [x] HTTPS authentication works over live TLS (`liveHttpsPostSucceedsAndInvalidHostReturnsStructuredError` verified live TLS HTTPS `POST` JSON roundtrip on `emulator-5554`; `/login` adds explicit `"Verify HTTPS Session"` check)
- [x] No fatal exceptions or native crashes (`0` `FATAL EXCEPTION` / `UnsatisfiedLinkError` / `SIGSEGV` / `Rust panic` across PingNative app/test runs)

---

## Phase 4 Stabilization & Hardening Ledger (`PN-401` – `PN-420`)
- [x] `PN-401`: UAX #29-aligned grapheme cluster cursor/deletion boundaries in Rust `pingnative-renderer` (`Backspace`, `Delete`, `ArrowLeft`, `ArrowRight`) + Android `BaseInputConnection` (`setComposingText`/`finishComposingText`/`commitText`/`BreakIterator`) verified by Rust unit tests & `PingNativeInstrumentedTest`.
- [x] `PN-402`: Redact raw `pn_tok_*` session tokens from `/login` UI & `PingNativeNativeFeatures.kt` logs (`argLen` only); stop plaintext `stor` token duplication when `secureStorage` is active; add explicit TLS `"Verify HTTPS Session"` button & test live HTTPS `POST` on `emulator-5554`.
- [x] `PN-403`: Structured JSON arg payloads (`{"key": ..., "value": ..., "args": [...]}`) replace compiler/runtime `"|"` splitting across `parser.rs`, `native.rs`, Kotlin, and Swift (`json_kv_preserves_pipes_and_unicode_across_fs_and_secure_storage` + Android KeyStore instrumentation pass).
- [x] `PN-404`: Async lifecycle hardening — single-completion guarantee (`in_flight.remove`), `cancel_all_async()` teardown cancellation, `sweep_expired_async()` deadline timeouts (`TIMEOUT: ...`), and bounded (`<= 32`) iterative async drain loops on Android (`PingNativeSurfaceView.kt`) & iOS (`PingNativeView.swift`).
- [x] `PN-405`: External env-var Android release signing config (`PINGNATIVE_ANDROID_KEYSTORE*` in `build.gradle.kts` template + CLI generator) & verified `--release --aab` build (`app-release-unsigned.apk` + `app-release.aab`, zero secrets in Git).
- [x] `PN-406`–`PN-408`: Android `androidTest` instrumentation suite (`PingNativeInstrumentedTest.kt`) + documentation & audit sync across `TASKS.md` and `docs/*.md`.
- [ ] `PN-409`–`PN-412` (**Remaining / External Host Hardware**): iOS Xcode/Simulator build & XCTest suite (`macOS` required); physical `arm64-v8a`/`armeabi-v7a` Android & iOS hardware QA; Google Play Upload Keystore signed AAB smoke install.
- [ ] `PN-413`–`PN-420` (**Phase 5 Feature & Platform Roadmap**): Hardware SDK async capture (`camera`, `bluetoothLE`, `geolocation`, `microphone`, Android `BiometricPrompt`), standalone Windows `.exe` / macOS / Linux desktop packaging, nested scroll containers & Skia GPU evaluation, accessibility trees (`AccessibilityNodeProvider` / `UIAccessibility` / `UIA`), and optional build-time `tsc` AST verification.
