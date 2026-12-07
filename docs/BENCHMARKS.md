# PingNative Benchmarks (`docs/BENCHMARKS.md`)

All `0.1.0-alpha.3` timings below were measured directly on this Apple Silicon (`arm64`) macOS host against `examples/my-app` (5 routes, `31,765 bytes` TSX source, `158,237 bytes` generated Rust IR) using the release CLI benchmark harness (`./target/release/pingnative bench --app examples/my-app --with-aot-build --json`), macOS `/usr/bin/time -l`, `PINGNATIVE_PERF_LOG=1` AppKit instrumentation, and synthetic stress trees inside `pingnative bench`.

## 1. Reproducing Locally

```bash
cargo run --release -p pingnative-cli -- bench --app examples/my-app --with-aot-build
cargo run --release -p pingnative-cli -- build macos --app examples/my-app --release --arch universal --dmg
env -i HOME="$HOME" PATH=/usr/bin:/bin PINGNATIVE_SMOKE_TEST=1 PINGNATIVE_SMOKE_EXIT_MS=1 PINGNATIVE_PERF_LOG=1 \
  /usr/bin/time -l ./examples/my-app/.pingnative/macos/PingNative.app/Contents/MacOS/PingNative
```

## 2. Compilation, Initialization, Layout & Stress Benchmarks (`0.1.0-alpha.3`, Release)

> TSX-to-IR lowering, Rust codegen, complete `cargo build --release` compilation, identical-workload uncached layout (`identicalUncachedUs`), cached `compute_layout`, incremental `state->frame` (`warmFrameUs`), and real window first-frame presentation (`ttff_ms`) are separated explicitly so no metric is conflated.

| Phase / Metric | `0.1.0-alpha.3` Measured | Uncached / Historical Reference | Measurement Scope |
| :--- | :---: | :---: | :--- |
| **Route Scan + TSX-to-IR Lowering** | **8.240 ms** | `35.194 ms` (`alpha.2` run) | All 5 TSX routes (`31,765 B` source) parsed & lowered for `MacOS` |
| **Rust AOT Code Generation** | **0.663 ms** | `2.362 ms` (`alpha.2` run) | Emits `158,237 B` of Rust `NativeApp` & router code |
| **Complete Native AOT Build** (`cargo build --release`) | **6,743.133 ms** (`6.74 s`) | `5,380.271 ms` | Full incremental release compilation & linking of `PingNative` |
| **Shell Initialization** (`DesktopShellApp`) | **7.617 ms** | `7.517 ms` | Multi-route AOT IR + PingCSS style resolution |
| **First Frame Layout** (`PingEngine::new`) | **36.070 ms** (`46` cmds) | `17.313 ms` | Cold CoreText font resolution + initial flexbox layout + draw list |
| **Warm State/Resize -> Frame (`100x`)** | **0.428 ms** mean / **0.371 ms** P95 | `31.68 ms` (`alpha.1` relayout) | Min `92.7 us`, P50 `337.3 us`, P99 `397.0 us` (**74.0×** vs historical `31.68 ms`; incremental event + relayout + DL reuse) |
| **Warm `compute_layout` (`100x`)** | **0.220 ms** mean / **0.235 ms** P95 | **0.558 ms** (`identicalUncachedUs`) | Min `207.4 us`, P50 `217.1 us`, P99 `256.5 us` (**2.54×** speedup isolating text/wrap cache hit vs uncached `compute_layout_uncached_for_bench` on the exact same tree) |
| **Synthetic 500-Row List** (`first` / `warm`) | **9.688 ms** / **3.966 ms** mean (`4.234 ms` P95) | — | 500-row flex list (`20x` dynamic tick mutations via `PingEngine`) |
| **Synthetic 12×16 Grid (192 Cards)** (`first` / `warm`) | **3.974 ms** / **1.506 ms** mean (`1.578 ms` P95) | — | 192 nested wrapped cards (`20x` dynamic mutations) |
| **Synthetic 200-Node Animated Tick (`60x`)** | **0.567 ms** mean / **0.597 ms** P95 | — | Consecutive counter frame ticks inside `PingEngine` (~3.4% of a 16.67 ms 60 Hz engine budget) |

### Startup & Window Presentation Variance Investigation (`10x` Clean `env -i` Measurements)
Running 10 consecutive clean launches of the universal `PingNative.app` (`PINGNATIVE_SMOKE_TEST=1 PINGNATIVE_SMOKE_EXIT_MS=1 PINGNATIVE_PERF_LOG=1`) directly explains why earlier single-sample wall timings varied (`1.16 s` vs `1.47 s`):
- **Cold Launch #1 (First post-build run)**: **`1,991.1 ms` wall** / **`690.02 ms` `ttff_ms`** (macOS AMFI/XProtect verification, dyld shared-cache closure, and WindowServer registration on a newly linked executable).
- **Warm Launches #2–#10 (`9` consecutive spawns)**: `[300.2, 295.1, 288.0, 313.4, 334.4, 324.0, 281.7, 301.4, 300.0] ms` wall:
  - **Wall Clock (`env -i`, `10x` overall)**: Min **`281.7 ms`**, **P50 `300.8 ms` (`0.301 s`)**, Mean `472.9 ms`, Max `1,991.1 ms`.
  - **AppKit Window Init -> First `drawRect:` Completion (`ttff_ms`)**: Min **`142.27 ms`**, **P50 `149.18 ms`**, Mean `205.81 ms`, Max `690.02 ms` (first cold launch).
  - **First `CoreGraphics` Paint Pass (`first_draw_ms`)**: Min **`12.54 ms`**, Mean **`16.78 ms`**.
  - **Maximum RSS Mean (`10x`)**: **`105.45 MiB`** (includes shared macOS AppKit / CoreGraphics dyld mappings).

## 3. Standalone Artifact & Bundle Sizes (`0.1.0-alpha.3`)

| Platform / Artifact | Size / Timing | Status & Source |
| :--- | :---: | :--- |
| **macOS Universal Executable** (`arm64` + `x86_64`) | **3.13 MiB** (`3,279,296 B`) | Built & verified in `0.1.0-alpha.3` (`PingNative.app/Contents/MacOS/PingNative`) |
| **macOS Universal `.app` Bundle** (`PingNative.app/`) | **3.89 MiB** (`4,080,934 B`) | Includes `Info.plist`, `AppIcon.icns`, fonts, `public/` assets |
| **macOS Universal DMG** (`PingNative.dmg`) | **2.12 MiB** (`2,226,320 B`) | Built & verified via `hdiutil` in `0.1.0-alpha.3` |
| **External `.tgz` App (`tmppn_alpha3_extapp`, `arm64`)** | **0.95 MiB** (`992,448 B`) | Built cleanly outside repo via packed `0.1.0-alpha.3` tarballs (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`) |
| **iOS Simulator XCTest Suite** (`PingNativeIosTests`, `6/6`) | **1.904 s** | Re-verified in `0.1.0-alpha.3` on `iPhone Duo`, `iOS 27.1` (includes live HTTPS POST + P0/P1 hardware dispatch test) |
| **Windows Native EXE** (excluding external assets) | **1.52 MiB** | Reported from preceding Windows host build (`4068f3a`) |
| **Android Release APK / AAB** (`arm64-v8a`, `x86_64`, `armeabi-v7a`) | **4.92 MiB** / **4.84 MiB** | Reported from preceding Android emulator-verified build (`36ce7e5`) |
| **Linux Native Binary / `.deb` / `.rpm`** | **CI verification pending** | Configured on `ubuntu-latest` CI; Linux ELF execution unavailable on this macOS host |
