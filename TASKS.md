# PingNative Stabilization & Production Roadmap (`TASKS.md`)

> **Rule**: Never mark a task complete based on compilation alone. A task is complete only after implementation, automated tests, and applicable platform execution have been verified.

---

## Verification Ledger (Current State)

| Check / Target | Last Observed Result | Notes / Blockers |
| --- | --- | --- |
| `cargo fmt --all -- --check` | **Passed** (exit code `0`) | Verified across all workspace crates after final edits. |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed** (exit code `0`) | Zero compiler/clippy/ObjC (`-Wall -Wextra -Werror`) warnings across all 6 workspace crates (`lib` + `bin` + `test` targets). |
| `cargo test --workspace` (macOS `arm64`) | **Passed (`59/59` active tests + `1` live TLS check)** | `15/15` `pingnative-cli`, `16/16` `pingnative-compiler`, `3/3` `pingnative-css`, `9/9` `pingnative-renderer` (including `macos_preview_bridge_handles_hidpi_resize_click_and_unicode_input`), `2/2` `pingnative-router`, `14/14` `pingnative-runtime` (plus `macos_live_https_urlsession_post` live `NSURLSession` `POST https://httpbin.org/post` passed via `--ignored`). |
| `pnpm --filter @pingnative/core build` & `test` | **Passed (`5/5` Node ESM tests, `0` TS errors)** | Verified `defineConfig`, `os`, `stor`, `filesystem`, `native.secureStorage` fail-closed behavior, and bridge checks. |
| `pnpm --filter my-app exec tsc --noEmit` & `build` | **Passed** (`0` errors, Next.js 16.5.0) | Verified `/`, `/dashboard`, `/customers`, `/customers/[id]`, `/login`, `/api/health`, `/api/auth/login`, `/api/customers`. |
| Android Multi-ABI Debug + Release Build (`--aab` / `--release --aab`) | **Passed (`arm64-v8a`, `x86_64`, `armeabi-v7a`)** | Preceding Android report (`4068f3a` / `36ce7e5`): debug (`app-debug.apk`: `10,146,849` bytes), release (`app-release-unsigned.apk`: `5,156,919` bytes; `app-release.aab`: `5,071,201` bytes). External `PINGNATIVE_ANDROID_KEYSTORE*` env-var signing supported; release signing awaits external keystore credentials. |
| Android Instrumentation Tests & Cold Launch (`emulator-5554`, `x86_64`) | **Passed (`3/3` in `5.44s`, `358ms`–`518ms` cold launch)** | Preceding Android report (`36ce7e5`): `am instrument -w` passed `3/3` (`liveTeluguAndEmojiImeCompositionDeletesWholeGraphemeClusters`, `androidKeystoreSealsPipeContainingTokensAndCleanUiRedactsToken`, `liveHttpsPostSucceedsAndInvalidHostReturnsStructuredError`). |
| Windows Desktop (`build desktop` / `build windows` & `dev desktop`) | **Passed (`1,594,368` byte EXE + `56/56` Windows tests)** | Preceding Windows report (`4068f3a`): standalone Win32 EXE (`pingnative.exe`), DPAPI `secureStorage`, WinHTTP TLS, `WM_CHAR` UTF-16 surrogates, and `WM_PAINT` smoke runs verified on Windows. Interactive mouse/IME walkthrough, MSI/MSIX installer, and UIA accessibility remain pending. |
| macOS Native (`build macos --release --arch universal --dmg` & `dev macos`) | **Passed (`1,406,288` B `arm64` / `2,880,848` B universal `.app` + `2,061,697` B `.dmg`)** | Verified standalone offline launch (`env -i HOME=... PATH=/usr/bin:/bin`, `STANDALONE_MACOS_EXIT=0`), `dev macos` & `dev desktop` auto-detected AppKit window smoke runs (`DEV_MACOS_EXIT=0`, `DEV_DESKTOP_AUTO=0`), `AppIcon.icns`, `Info.plist`, custom `Magettas` OTF font registration, Apple Keychain isolation, `NSURLSession` TLS POST, and `macos_crm_keychain_emoji_scroll_resize_and_restart_e2e`. Developer ID signing (`--sign`) and notarization (`--notarize`) await external Apple Developer credentials. |
| iOS Xcode Compilation & Simulator Execution (`iPhone Duo`, iOS `27.1`) | **Passed (`5/5` XCTests in `1.241s` + Simulator & Device builds)** | Compiled Rust AOT staticlibs for `aarch64-apple-ios`, `aarch64-apple-ios-sim`, and `x86_64-apple-ios`; generated `PingNative.xcodeproj` + `UIScene` lifecycle (`PingNativeSceneDelegate`) + Simulator Keychain entitlements (`PingNative.entitlements`); verified `Release` `iphonesimulator` (`3,264,368` B) & `iphoneos` (`1,571,144` B) builds; installed & launched on `iPhone Duo` (`dev.pingnative.myapp`, PID `15602`); `xcodebuild test` passed `5/5` (`PingNativeIosTests`). Physical iPhone execution and `.ipa` export await attached device & `PINGNATIVE_IOS_TEAM_ID`. |
| Linux Native Host (`dev linux` / `build linux`) | **Pending** | CLI emits explicit diagnostic; Wayland/X11 host & Secret Service bindings remain planned. |

---

## Android Standalone & Instrumented Acceptance Checklist (`14 / 14` Verified on `emulator-5554`)
- [x] APK installation successful (`adb -s emulator-5554 install --no-streaming -r ...`, debug & `androidTest` APKs installed cleanly)
- [x] Application launches without development server (`358ms`–`518ms` cold launch past splash screen to Home with off-thread `.so`/font init, `nativeCreate`, zero frame-skip stalls)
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

## macOS Standalone & AppKit Acceptance Checklist (`14 / 15` Verified; Signing/Notarization External)
- [x] Standalone `.app` bundle & `.dmg` installer generation (`PingNative.app` with `Info.plist`, `AppIcon.icns`, `public/`, `fonts/`, `arm64`, `x86_64`, and universal `lipo` executable + `PingNative.dmg`)
- [x] Application launches offline without Node.js, Cargo, or dev server (`env -i HOME=... PATH=/usr/bin:/bin` smoke launch exited `0`)
- [x] Native AppKit `NSWindow` + `NSView` CoreGraphics/CoreText rendering & custom fonts (`Magettas DEMO` registered via `CTFontManagerRegisterFontsForURL`, CoreText `CTLine` text measurement)
- [x] Retina/HiDPI display scale & window resizing (`backingScaleFactor` + `viewDidChangeBackingProperties` + `windowDidResize:`)
- [x] Counter and reactive state updates work (`Counter: 0 -> 1`, dynamic route switching across `/`, `/dashboard`, `/customers`, `/login`)
- [x] Native keyboard & `NSTextInputClient` IME input work (Telugu `"హైదరాబాద్"` + emoji `"🚀👨‍👩‍👧👍🏽🇮🇳"` + grapheme-cluster `Backspace` verified via `macos_crm_keychain_emoji_scroll_resize_and_restart_e2e`)
- [x] Scrolling and clipping work (`scrollWheel:` + `CGContextClipToRect` + `overflow-hidden`)
- [x] Local PNG and SVG rendering work (`NSImage` bundle/asset resolution + `CGPath` SVG primitives)
- [x] Dynamic routing and back navigation work (`/customers` -> `/customers/cust_01` -> `Back`)
- [x] Persistent storage survives app restart (`~/Library/Application Support/PingNative/<pkg>` + `Stor` verified across engine recreation)
- [x] Apple Keychain encryption and decryption work (`Security.framework` `kSecClassGenericPassword` scoped per app vault, zero plaintext vault files, verified by `macos_keychain_secure_storage_seals_isolates_and_clears` & CRM E2E)
- [x] Sandboxed `std::fs` filesystem & traversal/symlink defense work (`14/14` runtime tests)
- [x] Live HTTPS TLS networking works (`NSURLSession` `POST https://httpbin.org/post` verified by `macos_live_https_urlsession_post`)
- [x] Clean shutdown and native resource cleanup (`windowWillClose:` invalidates timers, frees `MacWindowState`, terminates `NSApp`)
- [ ] Developer ID code signing (`--sign`) & Apple notarization (`--notarize`) verified on distribution artifacts (requires external Developer ID certificate & notary credentials)

---

## iOS Xcode & Simulator Acceptance Checklist (`12 / 14` Verified on `iPhone Duo`; Physical iPhone & Signed IPA Pending)
- [x] Rust AOT static libraries compile for `aarch64-apple-ios`, `aarch64-apple-ios-sim`, and `x86_64-apple-ios` (merged into fat simulator `.a`)
- [x] Xcode project (`PingNative.xcodeproj`) builds cleanly for both `iphonesimulator` and `iphoneos` (`CODE_SIGNING_ALLOWED=NO` when unsigned) in Debug and Release
- [x] `PingNative.app` installs and launches on iOS Simulator (`iPhone Duo`, `F8E16FF0-4849-4410-8771-B6EE1D61AC2D`, `UIScene` lifecycle, PID `15602`, rendered Home screen verified)
- [x] AOT C ABI lifecycle & state updates (`testAotEngineLifecycleAndDrawCommands`: `Counter: 0 -> 1`, `pingnative_engine_destroy`)
- [x] UIKit & CoreGraphics rendering (`testPingNativeViewRendersTeluguEmojiImeRoutingImagesAndSvg` via `UIGraphicsImageRenderer`)
- [x] Telugu & emoji IME input and grapheme deletion (`insertText("హైదరాబాద్ 🚀🇮🇳")` + `deleteBackward()`)
- [x] Local PNG & SVG rendering (`pingnative-badge.png` + `<svg>` in `PingNativeView`)
- [x] Dynamic routing and back navigation (`/customers` -> `/customers/cust_01` -> `Back`)
- [x] Apple Keychain `secureStorage` seals, unseals, and removes pipe-containing Unicode tokens (`testKeychainSecureStorageSealsUnsealsAndRemoves` with `PingNative.entitlements`)
- [x] Offline/invalid-host fetch returns structured error (`testAsyncFetchInvalidHostAndSafeArea` verified `NSURLErrorDomain -1004` propagation)
- [x] Live HTTPS TLS `POST` works (`testLiveHttpsUrlSessionPost` verified `POST https://httpbin.org/post` on Simulator)
- [x] Safe area & system bar updates (`safeAreaTop`, `safeAreaBottom`, `preferredStatusBarStyle`)
- [ ] Physical iPhone `arm64` execution & on-device biometrics/camera/torch QA (requires attached physical iPhone + Apple Developer signing team)
- [ ] Signed `.ipa` archive/export (`build ios --release --ipa` requires `PINGNATIVE_IOS_TEAM_ID` & provisioning profile)

---

## Phase 4–5 Stabilization & Platform Ledger (`PN-401` – `PN-420`)
- [x] `PN-401`–`PN-408`: UAX #29 grapheme boundaries, token redaction, structured JSON native args, async lifecycle hardening, Android release signing & instrumentation, initial Windows standalone EXE.
- [x] `PN-409`: iOS Xcode project generation (`PingNative.xcodeproj` + `UIScene` + Simulator Keychain entitlements), `arm64`/`arm64-sim`/`x86_64-sim` AOT staticlibs, `iPhone Duo` Simulator launch, and `5/5` `PingNativeTests` XCTest verification.
- [x] `PN-410`: macOS native AppKit/CoreGraphics/CoreText host (`NSTextInputClient`, `NSAccessibility`), Apple Keychain/URLSession/NSPasteboard/NSAlert/IOKit/NWPathMonitor/NSOpenPanel/UserNotifications adapters, unified CLI (`dev/build macos|windows|linux|desktop`), and `.app` / universal / `.dmg` packaging.
- [ ] `PN-411`–`PN-412` (**External Hardware / Signing Credentials**): Physical iPhone `arm64` & physical ARM64 Android QA; Developer ID macOS notarized DMG, Apple `PINGNATIVE_IOS_TEAM_ID` signed IPA, and Google Play keystore-signed AAB upload smoke tests.
- [ ] `PN-413`–`PN-420` (**Phase 5 Feature & Platform Roadmap**): Linux native host (`Wayland`/`X11` + Secret Service), Windows MSI/MSIX installer & interactive UIA QA, hardware SDK async capture (`camera`, `bluetoothLE`, `geolocation`, `microphone`), nested scroll containers & Skia GPU evaluation, and optional build-time `tsc` AST verification.
