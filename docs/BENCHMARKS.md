# PingNative Benchmarks (`docs/BENCHMARKS.md`)

All `0.1.0-alpha.5` timings below were measured directly on this Apple Silicon (`arm64`) macOS host against `examples/my-app` (5 routes, `31,765 B` TSX source, `158,237 B` generated Rust IR) using the release CLI harness (`./target/release/pingnative bench --app examples/my-app --with-aot-build --json`), the sustained multi-workload runner (`./target/release/pingnative bench --app examples/my-app --sustained --sustained-secs 60 --json`), clean `env -i` AppKit launches (`PINGNATIVE_PERF_LOG=1` / `PINGNATIVE_PERF_FPS=1`), and synthetic scaling suites inside `pingnative bench`.

## 1. Reproducing Locally

```bash
cargo run --release -p pingnative-cli -- bench --app examples/my-app --with-aot-build
cargo run --release -p pingnative-cli -- bench --app examples/my-app --sustained --sustained-secs 60
cargo run --release -p pingnative-cli -- build macos --app examples/my-app --release --arch universal --dmg
env -i HOME="$HOME" PATH=/usr/bin:/bin PINGNATIVE_SMOKE_TEST=1 PINGNATIVE_SMOKE_EXIT_MS=800 \
  PINGNATIVE_PERF_LOG=1 PINGNATIVE_PERF_FPS=1 \
  ./examples/my-app/.pingnative/macos/PingNative.app/Contents/MacOS/PingNative
```

## 2. Compilation, Initialization, Layout & Virtualized Scaling (`0.1.0-alpha.5`, Release)

> TSX-to-IR lowering, Rust codegen, complete `cargo build --release` compilation, identical-workload uncached layout (`identicalUncachedUs`), cached `compute_layout`, incremental `state->frame` (`warmFrameUs`), flat non-virtualized vs lazy virtualized lists (`VirtualList` / `VirtualGrid`), real window `ttff_ms`, and presented CoreGraphics FPS are reported separately so no metric is conflated.

| Phase / Metric | `0.1.0-alpha.5` Measured | Reference / Baseline | Measurement Scope |
| :--- | :---: | :---: | :--- |
| **Route Scan + TSX-to-IR Lowering** | **23.601 ms** | `8.661 ms` (`alpha.4`) | All 5 TSX routes (`31,765 B` source) parsed & lowered for `MacOS` |
| **Rust AOT Code Generation** | **1.132 ms** | `0.786 ms` (`alpha.4`) | Emits `158,237 B` of Rust `NativeApp` & router code |
| **Complete Native AOT Build** (`cargo build --release`) | **8,288.511 ms** (`8.29 s`) | `8,194.591 ms` (`alpha.4`) | Full incremental release compilation & linking of `PingNative` |
| **Shell Initialization** (`DesktopShellApp`) | **10.540 ms** | `11.031 ms` (`alpha.4`) | Multi-route AOT IR + PingCSS style resolution |
| **First Frame Layout** (`PingEngine::new`) | **60.457 ms** (`46` cmds) | `85.990 ms` (`alpha.4`) | Cold CoreText font resolution + initial flexbox layout + draw list |
| **Warm State/Resize -> Frame (`100x`)** | **0.441 ms** mean / **0.369 ms** P95 | `0.430 ms` (`alpha.4`), `31.68 ms` (`alpha.1`) | Min `91.7 us`, P50 `304.1 us`, P99 `481.5 us` |
| **Warm `compute_layout` (`100x`)** | **0.242 ms** mean / **0.261 ms** P95 | **0.656 ms** (`identicalUncachedUs`) | Min `214.4 us`, P50 `242.3 us`, P99 `330.7 us` (**2.71×** cache speedup on identical tree) |
| **Flat Non-Virtualized 500-Row List** | **10.381 ms** / **3.712 ms** warm (`4.207 ms` P95) | `9.540 ms` / `3.839 ms` (`alpha.4`) | Full 500-row flex tree without virtualization |
| **Flat Non-Virtualized 5,000-Row List** | **169.317 ms** / **131.518 ms** warm (`169.447 ms` P95) | `185.527 ms` / `174.187 ms` (`alpha.4`) | Bounded FIFO caches + clone removal cut `alpha.4` warm latency; remains superlinear without virtualization |
| **`VirtualList` (`500` items)** (`first` / `warm`) | **0.464 ms** / **0.418 ms** mean (`0.491 ms` P95) | — | Lazy viewport materialization + overscan window |
| **`VirtualList` (`5,000` items)** (`first` / `warm`) | **0.255 ms** / **0.373 ms** mean (`0.398 ms` P95) | `131.518 ms` flat | **`~353×` faster** than non-virtualized `5,000`-row flat list |
| **`VirtualList` (`50,000` items)** (`first` / `warm`) | **0.201 ms** / **0.387 ms** mean (`0.440 ms` P95) | — | Constant `O(1)`/`O(#deltas)` viewport window |
| **`VirtualList` (`100,000` items)** (`first` / `warm`) | **0.305 ms** / **0.367 ms** mean (`0.394 ms` P95) | — | Sub-0.4 ms warm frame processing even at `100,000` items |
| **`VirtualGrid` (`50,000` tiles)** (`first` / `warm`) | **0.949 ms** / **1.799 ms** mean (`1.940 ms` P95) | — | Multi-column virtualized grid viewport window |
| **Synthetic 12×16 Grid (192 Cards)** (`first` / `warm`) | **4.575 ms** / **1.523 ms** mean (`1.607 ms` P95) | `5.448 ms` / `1.657 ms` (`alpha.4`) | 192 nested wrapped cards (`20x` dynamic mutations) |
| **Synthetic 200-Node Animated Tick (`60x`)** | **0.543 ms** mean / **0.588 ms** P95 | `0.615 ms` (`alpha.4`) | Consecutive counter frame ticks inside `PingEngine` |
| **Synthetic Text Input + Viewport Scroll** | **0.169 ms** mean / **0.371 ms** P95 | `0.225 ms` (`alpha.4`) | Rapid text edits & scroll offset mutations inside `PingEngine` |
| **Synthetic 120-Image/SVG Heavy Tree** (`first` / `warm`) | **2.211 ms** / **0.780 ms** mean | `1.948 ms` / `0.832 ms` (`alpha.4`) | 120 vector image/SVG draw command frames |
| **1,000-Cycle Session RSS Growth** (`session1000RssDeltaKiB`) | **`+96 KiB`** | `-864 KiB` (`alpha.4`) | Process RSS delta over 1,000 consecutive `PingEngine` state+frame ticks |

## 3. Sustained 60-Second Benchmarks (`0.1.0-alpha.5`)

### Live Cocoa / CoreGraphics Window (`60s` Presentation Run, `PINGNATIVE_PERF_FPS=1`)
Measured on the Phase 10 `PingNative.app` cocoa host with `PINGNATIVE_SUSTAINED_SECS=60`:
- **First Presentation**: `ttff_ms=664.00 ms`, `first_draw_ms=50.22 ms`
- **Sustained `60.004 s` Window**: **`3,582` presented frames**, **`actual_fps=59.70 FPS`**, `avg_draw_ms=0.62 ms`, `p50_draw_ms=0.36 ms`, `p95_draw_ms=2.40 ms`, `p99_draw_ms=2.63 ms`, `dropped_frames=8`, `cpu_ms=3408.31 ms`, `max_rss_kib=108000 KiB` (`~105.5 MiB`).
- **Clean `800ms` `env -i` Smoke Runs (`0.1.0-alpha.5`)**:
  - Cold post-build #1: `ttff_ms=862.46 ms`, `first_draw_ms=53.63 ms`, `p50_draw_ms=0.50 ms`, `p95_draw_ms=0.55 ms`, `0` dropped frames (`max_rss_kib=107488`).
  - Warm #2: `ttff_ms=611.28 ms`, `first_draw_ms=52.08 ms`, `p50_draw_ms=0.48 ms`, `p95_draw_ms=0.69 ms`, `0` dropped frames (`max_rss_kib=107792`).

### Six-Workload `pingnative bench --sustained --sustained-secs 60` (`60s` per Workload)
| Workload (`60s` each) | Frames | Elapsed (ms) | Mean Pace (FPS) | Mean Compute | P50 Compute | P95 Compute | P99 Compute | Dropped Frames | CPU Time (ms) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`large_list_scroll`** | `3,068` | `60,011.16` | `51.12` | **`111.7 us`** | `96.4 us` | `150.8 us` | `297.6 us` | **`0`** | `347.18` |
| **`complex_dashboard`** | `3,083` | `60,003.05` | `51.38` | **`224.1 us`** | `199.3 us` | `295.5 us` | `575.6 us` | **`1`** | `675.07` |
| **`text_editing`** | `3,119` | `60,017.33` | `51.97` | **`1,996.4 us`** | `1,433.3 us` | `4,975.5 us` | `7,335.4 us` | **`5`** | `5,997.53` |
| **`animation`** | `3,095` | `60,012.60` | `51.57` | **`946.1 us`** | `723.2 us` | `1,893.7 us` | `3,401.2 us` | **`3`** | `2,620.10` |
| **`image_heavy`** | `3,054` | `60,016.99` | `50.89` | **`244.8 us`** | `156.8 us` | `412.6 us` | `889.6 us` | **`3`** | `608.43` |
| **`navigation_transitions`** | `3,073` | `60,013.57` | `51.21` | **`343.6 us`** | `375.1 us` | `569.5 us` | `749.1 us` | **`1`** | `1,046.12` |

*(Note: CLI sustained pacing uses fixed-interval sleep between ticks, reporting engine compute + dropped frame count; live Cocoa display presentation runs on `CVDisplayLink`/`NSTimer` at `59.70 FPS`.)*

### Windows (`x86_64`) Phase 11 Verification (`0.1.0-alpha.5`)

After replacing the relative per-frame sleep loop with `MonotonicFrameScheduler` (`crates/pingnative-renderer/src/lib.rs`) and wiring Win32 `GetProcessTimes` / `K32GetProcessMemoryInfo` telemetry in `crates/pingnative-cli/src/scanner.rs`, direct release benchmarks on Windows (`x86_64`) measured:

#### CLI Microbenchmarks (`pingnative bench --app examples/my-app --json`, `Windows`)
- **Route Scan + TSX-to-IR Lowering / Codegen**: **`12.369 ms`** (`5` routes, `32,399 B` TSX) / **`1.660 ms`** Rust codegen (`158,237 B`).
- **Engine Init & Layout**: `shellInitMs=12.777 ms`, `firstFrameMs=4.496 ms` (`46` cmds), `warmFrameUs` mean **`343.3 us`** (`P95 583.4 us`), `warmColdTreeLayoutUs` mean **`270.0 us`** (`P95 401.4 us`) vs **`3,377.0 us`** `identicalUncachedUs`.
- **Virtualization Scaling**:
  - `VirtualList` (`500` items): `0.732 ms` first / `803.0 us` warm (`P95 1,023.9 us`) vs flat `54.943 ms` first / `5,042.7 us` warm.
  - `VirtualList` (`5,000` items): `0.328 ms` first / **`383.7 us`** warm (`P95 414.0 us`) vs flat `1,383.549 ms` first / **`978,821.5 us`** warm.
  - `VirtualList` (`50,000` items): `0.310 ms` first / **`386.8 us`** warm (`P95 405.0 us`).
  - `VirtualList` (`100,000` items): `0.264 ms` first / **`429.7 us`** warm (`P95 421.0 us`).
  - `VirtualGrid` (`50,000` tiles): `1.104 ms` first / `3,160.2 us` warm (`P95 3,927.6 us`).

#### Sustained Monotonic Pacing (`60 Hz` `5s` & `120 Hz` `3s` per Workload)
| Workload | `60 Hz` Pace / Dropped | `60 Hz` Mean (`P95`) | `60 Hz` CPU / RSS | `120 Hz` Pace / Dropped | `120 Hz` Mean (`P95`) | `120 Hz` CPU / RSS |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`large_list_scroll`** | **`60.00 FPS` / `0`** | `223.2 us` (`382.0 us`) | `625.00 ms` / `9,784 KiB` | **`120.00 FPS` / `0`** | `255.0 us` (`870.0 us`) | `656.25 ms` / `9,916 KiB` |
| **`complex_dashboard`** | **`60.00 FPS` / `0`** | `221.0 us` (`273.2 us`) | `468.75 ms` / `10,564 KiB` | **`120.00 FPS` / `0`** | `236.5 us` (`462.3 us`) | `750.00 ms` / `10,500 KiB` |
| **`text_editing`** | **`60.00 FPS` / `0`** | `243.5 us` (`439.6 us`) | `609.38 ms` / `11,124 KiB` | **`120.00 FPS` / `0`** | `325.4 us` (`1,084.9 us`) | `734.38 ms` / `11,244 KiB` |
| **`animation`** | **`60.00 FPS` / `0`** | `981.7 us` (`1,136.8 us`) | `687.50 ms` / `12,140 KiB` | **`120.00 FPS` / `0`** | `967.3 us` (`1,730.6 us`) | `1,125.00 ms` / `12,896 KiB` |
| **`image_heavy`** | **`60.00 FPS` / `0`** | `333.5 us` (`556.1 us`) | `609.38 ms` / `12,824 KiB` | **`120.00 FPS` / `0`** | `335.4 us` (`905.3 us`) | `640.62 ms` / `13,144 KiB` |
| **`navigation_transitions`** | **`60.00 FPS` / `0`** | `689.6 us` (`1,742.0 us`) | `718.75 ms` / `14,536 KiB` | **`120.00 FPS` / `0`** | `472.3 us` (`691.3 us`) | `765.62 ms` / `15,368 KiB` |

## 4. Standalone Artifact & Bundle Sizes (`0.1.0-alpha.5`)

| Platform / Artifact | Size / Timing | Status & Source |
| :--- | :---: | :--- |
| **macOS Universal Executable** (`arm64` + `x86_64`) | **3.36 MiB** (`3,519,760 B`) | Built & verified in `0.1.0-alpha.5` (`PingNative.app/Contents/MacOS/PingNative`) |
| **macOS Universal `.app` Bundle** (`PingNative.app/`) | **4.12 MiB** (`4,322,071 B`) | Includes `Info.plist` (TCC privacy keys), `AppIcon.icns`, fonts, `public/` assets |
| **macOS Universal DMG** (`PingNative.dmg`) | **2.24 MiB** (`2,344,144 B`) | Built & verified via `hdiutil` in `0.1.0-alpha.5` |
| **External `.tgz` App (macOS `arm64`)** | **1.05 MiB** (`1,100,672 B`) | Built cleanly outside repo via packed `0.1.0-alpha.5` tarballs (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`, includes `<VirtualList>` `/virtual` route) |
| **Windows Standalone EXE** (`examples/my-app/.pingnative/windows/pingnative.exe`) | **1.78 MiB** (`1,868,800 B`) | Verified on Windows `x86_64` host (`PINGNATIVE_SMOKE_TEST=1` `PINGNATIVE_SMOKE_EXIT_MS=700` exited `0`) |
| **External `.tgz` App (Windows `x86_64`)** | **1.78 MiB** (`1,869,312 B`) | Built cleanly outside repo via 11 packed `0.1.0-alpha.5` tarballs (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`, smoke exit `0`) |
| **Android Multi-ABI Release APK / AAB** (`arm64-v8a`, `x86_64`) | **4.57 MiB** (`4,796,879 B`) / **4.34 MiB** (`4,547,693 B`) | Verified on Windows host + `Medium_Phone_API_37.0` emulator (`4/4` `PingNativeInstrumentedTest` in `7.037 s`, cold launch `WaitTime 354 ms`) |
| **iOS Simulator XCTest Suite** (`PingNativeIosTests`, `7/7`) | **2.408 s** | Verified in `0.1.0-alpha.5` on `iPhone Duo`, `iOS 27.1` (`0` failures, `0` skipped; includes live HTTPS POST, WAV `AVAudioPlayer` lifecycle, `testMediaLockReentrancyRegression` & `UIAccessibilityElement`) |
| **Linux Native Binary / `.deb` / `.rpm`** | **CI verification pending** | Configured on `ubuntu-latest` CI (`xvfb-run` + headless `weston` + `--sustained --sustained-secs 1`); Linux ELF execution unavailable locally |
