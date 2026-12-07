# Changelog

All notable changes to **PingNative** are documented in this file.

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
