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

After replacing the relative per-frame sleep loop with `MonotonicFrameScheduler` (`crates/pingnative-renderer/src/lib.rs`), wiring Win32 `GetProcessTimes` / `K32GetProcessMemoryInfo` telemetry (`crates/pingnative-cli/src/scanner.rs`), adding thread-local GDI `HDC`/`HFONT` caching (`CachedMeasureGdi` in `win32_font.rs`), and instrumenting real Win32 `WM_PAINT` HWND presentation (`win32_preview.rs`), direct release benchmarks on Windows (`x86_64`) measured:

#### CLI Microbenchmarks (`pingnative bench --app examples/my-app --json`, `Windows`)
- **Engine Init & Layout**: `shellInitMs=21.992 ms`, `firstFrameMs=4.706 ms` (`46` cmds), `identicalUncachedUs` mean **`417.6 us`** (cut from `3,177.7 us`, **`7.6×`** faster after `CachedMeasureGdi`).
- **Flat List Optimization (`CachedMeasureGdi`)**: Flat non-virtualized `5,000`-row first frame dropped from **`1,587.267 ms` -> `90.790 ms`** (**`17.5×` faster**), and warm mean dropped from **`976.989 ms` -> `89.859 ms`** (**`10.9×` faster**); `list500` first frame dropped `54.715 ms` -> `8.422 ms` (`6.5×`), `grid192` first frame `21.709 ms` -> `3.688 ms`, `imageHeavy` first frame `12.651 ms` -> `1.875 ms`.
- **Virtualization Scaling**:
  - `VirtualList` (`500` items): `0.505 ms` first / `438.6 us` warm (`P95 704.8 us`).
  - `VirtualList` (`5,000` items): `0.260 ms` first / **`390.5 us`** warm (`P95 432.1 us`) — **`230×` faster** than optimized `89.859 ms` flat list.
  - `VirtualList` (`50,000` items): `0.242 ms` first / **`390.3 us`** warm (`P95 418.4 us`).
  - `VirtualList` (`100,000` items): `0.240 ms` first / **`390.0 us`** warm (`P95 399.2 us`).
  - `VirtualGrid` (`50,000` tiles): `1.054 ms` first / `2,163.0 us` warm (`P95 2,855.2 us`).

#### Real Display Presentation (`60s` Win32 HWND & `2s` Android Emulator Choreographer)
- **Windows Win32 HWND (`60 Hz`, `60s`, `PINGNATIVE_PERF_FPS=1`)**: `ttff_ms=14.48 ms`, `first_draw_ms=3.74 ms`, **`3,601` presented `WM_PAINT` frames in `60,000.00 ms`** -> **`actual_fps=60.02`**, `avg_draw_ms=3.07 ms`, `p50_draw_ms=2.85 ms`, `p95_draw_ms=4.08 ms`, `p99_draw_ms=6.20 ms`, **`deadline_misses=0`**, **`compute_overruns=0`**.
- **Windows Win32 HWND (`120 Hz`, `60s`, `PINGNATIVE_PERF_FPS=1 PINGNATIVE_TARGET_FPS=120`)**: `ttff_ms=13.76 ms`, `first_draw_ms=3.55 ms`, **`7,202` presented `WM_PAINT` frames in `60,008.33 ms`** -> **`actual_fps=120.02`**, `avg_draw_ms=3.03 ms`, `p50_draw_ms=2.75 ms`, `p95_draw_ms=4.36 ms`, `p99_draw_ms=5.34 ms`, **`deadline_misses=22`**, **`compute_overruns=11`**.
- **Android Emulator Choreographer (`Medium_Phone_API_37.0`, `2s`)**: **`121` frames / `121` vsyncs in `2,016.67 ms`** -> **`actual_fps=60.00`**, `avg_draw_ms=0.49 ms`, `p95_draw_ms=0.77 ms`, **`dropped_frames=0`**.

#### Sustained `60s`-per-Workload Monotonic Pacing (`60 Hz` & `120 Hz`, Windows CLI)
| Workload (`60s` each) | `60 Hz` Pace / Frames / Dropped | `60 Hz` Mean (`P95` / `P99`) | `60 Hz` CPU / RSS | `120 Hz` Pace / Frames / Dropped | `120 Hz` Mean (`P95` / `P99`) | `120 Hz` CPU / RSS |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`large_list_scroll`** | **`60.00 FPS` / `3,600` / `0`** | `159.8 us` (`274.1` / `417.5`) | `7,500.00 ms` / `10,432 KiB` | **`120.00 FPS` / `7,200` / `0`** | `141.6 us` (`255.1` / `408.0`) | `14,828.12 ms` / `10,700 KiB` |
| **`complex_dashboard`** | **`60.00 FPS` / `3,600` / `0`** | `269.4 us` (`461.6` / `747.3`) | `9,156.25 ms` / `11,228 KiB` | **`120.00 FPS` / `7,201` / `0`** | `253.5 us` (`431.1` / `659.6`) | `13,625.00 ms` / `11,568 KiB` |
| **`text_editing`** | **`60.00 FPS` / `3,600` / `0`** | `2,309.4 us` (`5,791.0` / `6,601.3`) | `14,343.75 ms` / `34,400 KiB` | **`101.19 FPS` / `6,072` / `1,783`** *(note below)* | `6,023.7 us` (`17,935.4` / `25,325.0`) | `42,718.75 ms` / `53,500 KiB` |
| **`animation`** | **`60.00 FPS` / `3,600` / `0`** | `731.7 us` (`1,274.2` / `2,431.1`) | `8,609.38 ms` / `17,864 KiB` | **`120.00 FPS` / `7,201` / `0`** | `557.9 us` (`752.1` / `1,017.8`) | `15,031.25 ms` / `18,432 KiB` |
| **`image_heavy`** | **`60.00 FPS` / `3,600` / `0`** | `161.1 us` (`248.7` / `335.3`) | `5,265.62 ms` / `16,652 KiB` | **`120.00 FPS` / `7,201` / `0`** | `162.1 us` (`247.1` / `321.9`) | `14,203.12 ms` / `18,128 KiB` |
| **`navigation_transitions`** | **`60.00 FPS` / `3,600` / `0`** | `378.0 us` (`643.2` / `904.4`) | `7,671.88 ms` / `18,904 KiB` | **`120.00 FPS` / `7,201` / `0`** | `329.5 us` (`492.6` / `592.0`) | `14,953.12 ms` / `20,796 KiB` |

*(Note: At `120 Hz` over `60s`, the synthetic `text_editing` benchmark appends a character on every frame into a single unspaced text buffer, crossing the `8.33 ms` `120 Hz` budget once the single-line input exceeds several thousand characters -> `101.19 FPS`, `1,783` dropped frames; all 5 other workloads locked `120.00 FPS` with `0` dropped frames.)*

## 4. Standalone Artifact & Bundle Sizes (`0.1.0-alpha.5`)

| Platform / Artifact | Size / Timing | Status & Source |
| :--- | :---: | :--- |
| **macOS Universal Executable** (`arm64` + `x86_64`) | **3.36 MiB** (`3,519,760 B`) | Built & verified in `0.1.0-alpha.5` (`PingNative.app/Contents/MacOS/PingNative`) |
| **macOS Universal `.app` Bundle** (`PingNative.app/`) | **4.12 MiB** (`4,322,071 B`) | Includes `Info.plist` (TCC privacy keys), `AppIcon.icns`, fonts, `public/` assets |
| **macOS Universal DMG** (`PingNative.dmg`) | **2.24 MiB** (`2,344,144 B`) | Built & verified via `hdiutil` in `0.1.0-alpha.5` |
| **External `.tgz` App (macOS `arm64`)** | **1.05 MiB** (`1,100,672 B`) | Built cleanly outside repo via packed `0.1.0-alpha.5` tarballs (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`, includes `<VirtualList>` `/virtual` route) |
| **Windows Standalone EXE** (`examples/my-app/.pingnative/windows/pingnative.exe`) | **2.11 MiB** (`2,217,472 B`) | Verified on Windows `x86_64` w/ embedded multi-size PE `.res` icon, DirectWrite + Direct2D ClearType (`₹` fallback), and `800×200` `GdipSetClipPath` images; `60s` `60.02/120.02 FPS` measured in Phase 11 |
| **External `.tgz` App (Windows `x86_64`)** | **1.78 MiB** (`1,869,312 B`) | Built cleanly outside repo via 11 packed `0.1.0-alpha.5` tarballs (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`, smoke exit `0`) |
| **Linux Standalone ELF / `.deb` / `.rpm` (`x86_64`)** | **1.83 MiB** (`1,915,496 B`) / `1,007,190 B` / `980,017 B` | Verified on Ubuntu 24.04 WSL2 `x86_64` (`82/82` Rust tests, live WSLg Wayland, X11, `xvfb-run`, headless `weston`, `shellInitMs=5.451 ms`, `firstFrameMs=12.982 ms`, `warmFrameUs=229.7 us`, `VirtualList 5K/100K=339.0/339.3 us`) |
| **External `.tgz` Linux App + `.deb` (`x86_64`)** | **1.26 MiB** (`1,324,360 B`) / **571.6 KiB** (`585,350 B`) | Built outside repo via 11 packed `0.1.0-alpha.5` tarballs (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`, CLI SHA-256 `a106f44678da...`, live Wayland & `xvfb-run` X11 verified) |
| **Android Multi-ABI Release APK / AAB** (`arm64-v8a`, `x86_64`) | **4.57 MiB** (`4,796,879 B`) / **4.34 MiB** (`4,547,693 B`) | Verified on Windows host + `Medium_Phone_API_37.0` emulator (`5/5` `PingNativeInstrumentedTest` in `10.19 s`, Choreographer `60.00 FPS`, cold launch `WaitTime 354 ms`) |
| **External `.tgz` Android Multi-ABI APK / AAB (Windows `x86_64`)** | **4.58 MiB** (`4,797,951 B`) / **4.34 MiB** (`4,554,352 B`) | Built cleanly outside repo via 11 packed `0.1.0-alpha.5` tarballs (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`, CLI SHA-256 `2007f3672803...`, `testDebugUnitTest compileDebugAndroidTestSources` passed) |
| **iOS Simulator XCTest Suite** (`PingNativeIosTests`, `7/7`) | **2.408 s** | Verified in `0.1.0-alpha.5` on `iPhone Duo`, `iOS 27.1` (`0` failures, `0` skipped; includes live HTTPS POST, WAV `AVAudioPlayer` lifecycle, `testMediaLockReentrancyRegression` & `UIAccessibilityElement`) |
