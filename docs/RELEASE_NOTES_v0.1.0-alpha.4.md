# PingNative `v0.1.0-alpha.4` Release Notes (Developer Preview)

**Version**: `0.1.0-alpha.4` (Internal Developer Preview)
**Scope**: Cross-platform Universal Hardware SDK parity (Android, Windows, Linux + Apple fix), CoreGraphics FPS & expanded benchmark telemetry, atomic/SHA-256 reversible migration, and external `.tgz` verification.

---

## Highlights & Measured Verification Results

1. **Universal Hardware SDK Parity Across All 5 Native Targets (`27` Modules)**
   - **Android (`packages/android/template/`)**: Added `PingNativeNativeFeatures.kt`, `MainActivity.kt` (`onActivityResult`, `onRequestPermissionsResult`, `onDestroy`), `PingNativeSurfaceView.kt` cleanup, optional `<uses-feature android:required="false">` manifest entries, and `PingNativeInstrumentedTest.kt` hardware capability checks (awaiting Android SDK/emulator CI).
   - **Windows (`crates/pingnative-runtime`, `crates/pingnative-renderer`)**: Added dynamic `LoadLibraryW` bindings (`winmm.dll`, `comdlg32.dll`/`shell32.dll`, `bthprops.cpl`, `winbio.dll`, `kernel32.dll`), portable `UiaNode` (`WM_GETOBJECT`) accessibility bridge, and unit capability tests (awaiting `windows-latest` CI compilation/run).
   - **Linux (`linux_services.c`, `native.rs`)**: Added V4L2 camera device probe (`VIDIOC_QUERYCAP`) and D-Bus (`libdbus-1.so.3`) BlueZ/fprintd service checks (awaiting `ubuntu-latest` CI ELF execution).
   - **iOS / macOS (`PingNativeNative.swift`, `native.rs`, `main.rs`)**: Fixed a non-reentrant `mediaLock` deadlock in iOS `handleAudioPlayer` / `handleMicrophone` stop where synchronous callbacks fired while holding `mediaLock`, added default TCC privacy keys in generated `Info.plist` files, and verified real PCM WAV `AVAudioPlayer` playback (`play -> seek -> setVolume -> pause -> stop`) across macOS Rust tests and iOS Simulator (`6/6` XCTests in `1.801s`).
   - **`@pingnative/core` (`7/7` tests)**: Added `AbortSignal` `CANCELLED`, `TIMEOUT` cancellation, and bridge-forwarded `permissions.{check,request}`.

2. **FPS Instrumentation, Expanded Stress Suites & Benchmark Transparency**
   - **`PINGNATIVE_PERF_FPS=1` (macOS AppKit)**: Measured **`55.04 FPS`** across 20 real presented `CoreGraphics` frames (`363.38 ms`, **`0.96 ms` `avg_draw_ms`**), alongside `162.35 ms` warm launch TTFF (`5` runs) and `531.24 ms` cold launch #1.
   - **Expanded `pingnative bench`**: Added `5,000`-row flat list (`174.187 ms` warm — confirming viewport virtualization as a priority next optimization), text-input/scroll (`0.225 ms` mean), `120`-image/SVG tree (`0.832 ms` warm), and `1,000`-cycle RSS growth (`-864 KiB`, zero leak).

3. **Atomic SHA-256 Migration & Independent Outside-Repo Verification**
   - **Conflict-Guarded Migration (`scanner.rs`, `cli`)**: Added atomic temp+rename writes, SHA-256 tracking (`originalSha256`/`migratedSha256`/`createdSha256`), and `--revert` conflict protection requiring `--force`.
   - **Outside-Repo `.tgz` Verification (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`)**: Verified `npx pingnative info`, `check`, `migrate` conflict guard + `--revert --force`, `next build` (`5/5` routes), standalone macOS `.app` (`993,936 B` + smoke exit `0`), standalone iOS Simulator & Device `.xcodeproj` build (`** BUILD SUCCEEDED **`), and Android Kotlin template sync cleanly.

## Verification Totals (macOS `arm64` Local Host)
- **Rust Workspace**: `cargo fmt --all -- --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` (`0` warnings), **`78/78` active tests + `1/1` live HTTPS TLS test**.
- **TypeScript & Web**: `11/11` packages built at `0.1.0-alpha.4`, **`7/7` `@pingnative/core`**, **`2/2` `@pingnative/compiler`**, `examples/my-app` `tsc --noEmit` + `next build` (`9/9` routes).
- **iOS Simulator**: **`6/6` `PingNativeIosTests` (`1.801s`)** on `iPhone Duo` (`iOS 27.1`).
- **Pending Multi-OS CI / Hardware**: Linux ELF (`ubuntu-latest`), Windows Win32 (`windows-latest`), Android Gradle/Instrumentation CI (`ubuntu-latest`), physical iPhone/Android hardware captures, and public NPM registry publishing remain outside local host scope.
