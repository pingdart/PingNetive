# PingNative Benchmarks (`docs/BENCHMARKS.md`)

All `0.1.0-alpha.4` timings below were measured directly on this Apple Silicon (`arm64`) macOS host against `examples/my-app` (5 routes, `31,765 bytes` TSX source, `158,237 bytes` generated Rust IR) using the release CLI benchmark harness (`./target/release/pingnative bench --app examples/my-app --with-aot-build --json`), clean `env -i` launches with `PINGNATIVE_PERF_LOG=1` / `PINGNATIVE_PERF_FPS=1` AppKit CoreGraphics instrumentation, and expanded synthetic stress suites inside `pingnative bench`.

## 1. Reproducing Locally

```bash
cargo run --release -p pingnative-cli -- bench --app examples/my-app --with-aot-build
cargo run --release -p pingnative-cli -- build macos --app examples/my-app --release --arch universal --dmg
env -i HOME="$HOME" PATH=/usr/bin:/bin PINGNATIVE_SMOKE_TEST=1 PINGNATIVE_SMOKE_EXIT_MS=800 \
  PINGNATIVE_PERF_LOG=1 PINGNATIVE_PERF_FPS=1 \
  ./examples/my-app/.pingnative/macos/PingNative.app/Contents/MacOS/PingNative
```

## 2. Compilation, Initialization, Layout & Stress Benchmarks (`0.1.0-alpha.4`, Release)

> TSX-to-IR lowering, Rust codegen, complete `cargo build --release` compilation, identical-workload uncached layout (`identicalUncachedUs`), cached `compute_layout`, incremental `state->frame` (`warmFrameUs`), real window first-frame presentation (`ttff_ms`), and presented CoreGraphics FPS (`PINGNATIVE_PERF_FPS=1`) are reported separately so no metric is conflated.

| Phase / Metric | `0.1.0-alpha.4` Measured | Reference / Baseline | Measurement Scope |
| :--- | :---: | :---: | :--- |
| **Route Scan + TSX-to-IR Lowering** | **8.661 ms** | `8.240 ms` (`alpha.3`) | All 5 TSX routes (`31,765 B` source) parsed & lowered for `MacOS` |
| **Rust AOT Code Generation** | **0.786 ms** | `0.663 ms` (`alpha.3`) | Emits `158,237 B` of Rust `NativeApp` & router code |
| **Complete Native AOT Build** (`cargo build --release`) | **8,194.591 ms** (`8.19 s`) | `6,743.133 ms` (`alpha.3`) | Full incremental release compilation & linking of `PingNative` |
| **Shell Initialization** (`DesktopShellApp`) | **11.031 ms** | `7.617 ms` (`alpha.3`) | Multi-route AOT IR + PingCSS style resolution |
| **First Frame Layout** (`PingEngine::new`) | **85.990 ms** (`46` cmds) | `36.070 ms` (`alpha.3`) | Cold CoreText font resolution + initial flexbox layout + draw list |
| **Warm State/Resize -> Frame (`100x`)** | **0.430 ms** mean / **0.374 ms** P95 | `31.68 ms` (`alpha.1` relayout) | Min `94.0 us`, P50 `339.3 us`, P99 `404.3 us` |
| **Warm `compute_layout` (`100x`)** | **0.224 ms** mean / **0.232 ms** P95 | **0.554 ms** (`identicalUncachedUs`) | Min `208.7 us`, P50 `223.9 us`, P99 `266.5 us` (**2.47×** cache speedup on identical tree) |
| **Synthetic 500-Row List** (`first` / `warm`) | **9.540 ms** / **3.839 ms** mean (`3.987 ms` P95) | `9.688 ms` / `3.966 ms` (`alpha.3`) | 500-row flex list (`20x` dynamic tick mutations via `PingEngine`) |
| **Synthetic 5,000-Row Flat List** (`first` / `warm`) | **185.527 ms** / **174.187 ms** mean (`181.866 ms` P95) | — | Non-virtualized flat flex tree; exceeds 60 Hz budget and confirms list virtualization as a next priority |
| **Synthetic 12×16 Grid (192 Cards)** (`first` / `warm`) | **5.448 ms** / **1.657 ms** mean (`1.942 ms` P95) | `3.974 ms` / `1.506 ms` (`alpha.3`) | 192 nested wrapped cards (`20x` dynamic mutations) |
| **Synthetic 200-Node Animated Tick (`60x`)** | **0.615 ms** mean / **0.686 ms** P95 | `0.567 ms` (`alpha.3`) | Consecutive counter frame ticks inside `PingEngine` |
| **Synthetic Text Input + Viewport Scroll** | **0.225 ms** mean / **0.423 ms** P95 | — | Rapid text edits & scroll offset mutations inside `PingEngine` |
| **Synthetic 120-Image/SVG Heavy Tree** (`first` / `warm`) | **1.948 ms** / **0.832 ms** mean | — | 120 vector image/SVG draw command frames |
| **1,000-Cycle Session RSS Growth** (`session1000RssDeltaKiB`) | **`-864 KiB`** (`<= 0` net growth) | — | Process RSS delta over 1,000 consecutive `PingEngine` state+frame ticks |

### AppKit Startup & Real Displayed CoreGraphics FPS (`0.1.0-alpha.4`, `env -i`)
Measured on clean `env -i` launches of universal `PingNative.app` (`PINGNATIVE_PERF_LOG=1` & `PINGNATIVE_PERF_FPS=1`):
- **Cold Launch #1 (First post-build run)**: **`531.24 ms` `ttff_ms`**, **`48.00 ms` `first_draw_ms`** (macOS dyld/AMFI/WindowServer initialization).
- **Warm Launches (5 runs: #2–#5 + FPS run)**: `ttff_ms` = `[162.10, 186.61, 169.83, 150.18, 143.01] ms` (**mean `162.35 ms`**); `first_draw_ms` = `[13.44, 13.83, 13.30, 13.71, 12.74] ms` (**mean `13.40 ms`**).
- **Actual Presented CoreGraphics Repaints (`PINGNATIVE_PERF_FPS=1`)**: **`presented_frames=20`**, **`elapsed_ms=363.38 ms`**, **`actual_fps=55.04 FPS`**, **`avg_draw_ms=0.96 ms`** across 20 consecutive AppKit `drawRect:` presentations on the live Cocoa window.

## 3. Standalone Artifact & Bundle Sizes (`0.1.0-alpha.4`)

| Platform / Artifact | Size / Timing | Status & Source |
| :--- | :---: | :--- |
| **macOS Universal Executable** (`arm64` + `x86_64`) | **3.13 MiB** (`3,280,256 B`) | Built & verified in `0.1.0-alpha.4` (`PingNative.app/Contents/MacOS/PingNative`) |
| **macOS Universal `.app` Bundle** (`PingNative.app/`) | **3.89 MiB** (`4,082,567 B`) | Includes `Info.plist` (TCC privacy keys), `AppIcon.icns`, fonts, `public/` assets |
| **macOS Universal DMG** (`PingNative.dmg`) | **2.13 MiB** (`2,228,414 B`) | Built & verified via `hdiutil` in `0.1.0-alpha.4` |
| **External `.tgz` App (`/tmp/pn_alpha4_ext/app`, `arm64`)** | **0.95 MiB** (`993,936 B`) | Built cleanly outside repo via packed `0.1.0-alpha.4` tarballs (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`) |
| **iOS Simulator XCTest Suite** (`PingNativeIosTests`, `6/6`) | **1.801 s** | Re-verified in `0.1.0-alpha.4` on `iPhone Duo`, `iOS 27.1` (includes live HTTPS POST + real PCM WAV `AVAudioPlayer` lifecycle test) |
| **Windows Native EXE** (excluding external assets) | **1.52 MiB** | Reported from preceding Windows host build (`4068f3a`); `windows-latest` CI verifies Phase 9 updates |
| **Android Release APK / AAB** (`arm64-v8a`, `x86_64`, `armeabi-v7a`) | **4.92 MiB** / **4.84 MiB** | Reported from preceding Android emulator-verified build (`36ce7e5`); `ubuntu-latest` CI compiles Phase 9 Kotlin hardware modules |
| **Linux Native Binary / `.deb` / `.rpm`** | **CI verification pending** | Configured on `ubuntu-latest` CI (`xvfb-run` + headless `weston`); Linux ELF execution unavailable on this macOS host |
