# PingNative `v0.1.0-alpha.3` Release Notes (Developer Preview)

**Universal Native Hardware SDK, Performance Regression Protection & Reversible Next.js Migration**

---

## Highlights in `v0.1.0-alpha.3`

### 1. Universal Native Hardware SDK (`macOS`, `iOS`, `@pingnative/core`, `native.rs`)
- Linked Apple system frameworks (`AVFoundation`, `CoreLocation`, `LocalAuthentication`, `CoreBluetooth`, `Contacts`, alongside `AppKit`, `Security`, `Network`, `IOKit`, `UserNotifications`) in `crates/pingnative-runtime/build.rs` and added ARC warning-free Objective-C (`macos_services.m`) and Swift (`PingNativeNative.swift`) implementations:
  - **Media & Audio (`P0`)**: `camera` (`capture` JPEG via `AVCaptureSession`/`UIImagePickerController`, `hasFlash`), `microphone` (`record`/`stop` AAC `.m4a` via `AVAudioRecorder`), and `audioPlayer` (`play`/`pause`/`stop`/`seek`/`setVolume` via `AVAudioPlayer`).
  - **Connectivity & Location (`P0`)**: `geolocation` (`CLLocationManager` real coordinates with OS permission checks and timeouts) and `bluetoothLE` (`CBCentralManager` power/auth check and real peripheral scan).
  - **Biometrics, Contacts, Files, Share & Background Tasks (`P0`/`P1`)**: `biometrics` (`LAContext` `getBiometryType` + `authenticate`), `contacts` (`CNContactStore`), `filePicker` (`pickFile`, `pickSaveFile`, `pickMultiple`, `pickDirectory`, `pick`), `share` (`NSSharingServicePicker` / `UIActivityViewController`), `notifications` (`schedule`/`register`/`cancel`), and `backgroundTask` (`NSProcessInfo` activity / `UIApplication.beginBackgroundTask`).
  - **Honest Permissions & Error Semantics**: `permissions.check` queries live Apple TCC authorization status; unavailable/unpermitted operations fail cleanly with structured `NativeApiError` codes (`UNAVAILABLE`, `PERMISSION_DENIED`, `CANCELLED`, `TIMEOUT`, `INVALID_ARGUMENT`, `HARDWARE_ERROR`) instead of returning fabricated data.

### 2. Performance Regression Protection, Startup Diagnostics & Synthetic Stress Suite
- **10x Launch Variance Diagnosis**: Profiled 10 clean `env -i` spawns of universal `PingNative.app` with opt-in `PINGNATIVE_PERF_LOG=1` AppKit instrumentation — Run #1 cold launch measured **`1,991.1 ms` (`690.02 ms` `ttff_ms`)**, while warm OS-cached spawns #2–#10 settled cleanly at **`300.8 ms` P50 wall (`149.18 ms` P50 `ttff_ms`, `12.54 ms` min CoreGraphics draw pass)**.
- **Apples-to-Apples Uncached Baseline & Stress Benchmarks (`pingnative bench`)**: Added `compute_layout_uncached_for_bench` (`0.558 ms` uncached vs `0.220 ms` warm `compute_layout` / `0.428 ms` warm `state->frame`), plus synthetic `500`-row list (`3.966 ms` warm), `12×16` (`192`-card) grid (`1.506 ms` warm), and `60`-tick animation (`0.567 ms` mean) stress benchmarks and bounded cache/eviction tests (`text_and_wrap_caches_stay_bounded_and_clear_on_invalidation`).

### 3. React Callback Prop Forwarding & Reversible `pingnative migrate`
- **Compiler Callback Props & Stress Parity**: Added `on*` callback prop forwarding into extracted/imported custom child components (`<ActionCard onSelect={() => ...} />`) inside `expand_imported_component`, plus 6-target verification covering batched state setters, keyed item reordering, and `useEffect` unmount cleanup (`19/19` compiler tests).
- **Reversible Next.js Migration Assistant**: Extended `pingnative migrate` with `--apply --yes` (creating `.pingnative/migrate-backup/manifest.json` + safe `localStorage` -> `@pingnative/core` `stor` rewrites + starter `pingnative.config.ts`) and `--revert` to restore every modified file verbatim and remove newly scaffolded config.

---

## Verified Build & Test Matrix (`0.1.0-alpha.3`)
- **Rust Workspace**: `cargo fmt --all -- --check` passed; `cargo clippy --workspace --all-targets -- -D warnings` passed (`0` warnings); **`76/76` active tests + `1/1` live `NSURLSession` HTTPS TLS test** passed.
- **TypeScript & Web**: `11/11` packages built at `0.1.0-alpha.3`; `@pingnative/core` passed `6/6`; `@pingnative/compiler` passed `2/2`; `examples/my-app` passed `tsc --noEmit` & `next build` (`9/9` routes).
- **macOS Universal `.app` & `.dmg`**: Built `3,279,296 B` universal (`arm64` + `x86_64`) binary, `4,080,934 B` `.app`, and `2,226,320 B` `.dmg`.
- **iOS Simulator (`iPhone Duo`, `iOS 27.1`)**: **`6/6` `PingNativeIosTests` passed in `1.904s`**.
- **Outside-Repo Tarball Verification (`/tmp/pn_alpha3_ext/app`)**: Verified standalone macOS `.app` (`992,448 B` + smoke exit `0`), iOS Simulator `.app`, Android project sync, and Next.js `5/5` Web build with `PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`.
- **CI / Other OS Targets**: Linux ELF (`ubuntu-latest`), Windows EXE (`windows-latest`), and Android multi-ABI APK/AAB (`ubuntu-latest`) remain host-dependent outside this macOS workstation and target GitHub Actions CI.
