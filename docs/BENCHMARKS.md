# PingNative Benchmarks (`docs/BENCHMARKS.md`)

All metrics below are directly measured against `examples/my-app` (5 routes, `18,858 bytes` of TSX source) using the built-in Rust release CLI benchmark command (`./target/release/pingnative bench --app examples/my-app`) and macOS `/usr/bin/time -l`. Historical cross-OS artifact sizes from prior reports are labeled explicitly by platform commit.

## 1. Reproducing Locally

```bash
cargo run --release -p pingnative-cli -- bench --app examples/my-app
cargo run --release -p pingnative-cli -- build macos --app examples/my-app --release --dmg
env -i HOME="$HOME" PATH=/usr/bin:/bin PINGNATIVE_SMOKE_TEST=1 PINGNATIVE_SMOKE_EXIT_MS=1 \
  /usr/bin/time -l ./examples/my-app/.pingnative/macos/PingNative.app/Contents/MacOS/PingNative
```

## 2. Measured Compile, Boot & Warm Frame Timings (macOS `arm64`, Release Profile)

| Metric | Observed Result | Measurement Scope |
| :--- | :---: | :--- |
| **AOT Route Scan + TSX-to-IR Compilation** | **5.022 ms** | All 5 routes in `examples/my-app` (`18,858 bytes` TSX source) lowered for `MacOS` target |
| **Engine Boot + First Frame** | **34.577 ms** | `DesktopShellApp` construction, IR loading, CSS parsing, initial flexbox layout & `19` `DrawCommand`s |
| **Warm Frame Re-layout & Display List (`100x`)** | **31.68 ms** mean / **31.00 ms** p50 | Min `30.21 ms`, p95 `32.98 ms`, max `82.28 ms` across 100 state/resize `relayout()` iterations |
| **Standalone `.app` Cold Launch + First Draw + Exit** | **1.16 s** real (`0.14 s` user / `0.19 s` sys) | Clean `env -i` AppKit launch of `PingNative.app` (`PINGNATIVE_SMOKE_EXIT_MS=1`) via `/usr/bin/time -l` |
| **macOS Process Memory (Smoke Launch)** | **36.66 MiB** (`38,439,232 B`) peak footprint | Maximum RSS `106.67 MiB` (`111,853,568 B` including macOS AppKit/CoreGraphics shared frameworks) |

> **Honest Bottleneck Note**: Warm `relayout()` latency (`~31 ms`) is currently dominated by uncached per-node `CoreText` text-measurement calls across multi-pass flexbox sizing. Adding a shape/text-metrics cache and dirty-subtree layout invalidation is tracked for post-alpha optimization.

## 3. Standalone Artifact Sizes (`examples/my-app`)

| Platform / Artifact | Size | Status & Source |
| :--- | :---: | :--- |
| **macOS ARM64 Executable** (`PingNative.app/Contents/MacOS/PingNative`) | **1.36 MiB** (`1,426,096 B`) | Built & verified in this release on `aarch64-apple-darwin` |
| **macOS Compressed DMG** (`PingNative.dmg`) | **1.38 MiB** (`1,449,771 B`) | Built & verified via `hdiutil` in this release |
| **iOS Simulator XCTest Suite** (`PingNativeIosTests`, `5/5`) | `1.85 s` (`1.847 s` XCTest) | Observed in Phase 5 (`iPhone Duo`, `iOS 27.1`); re-verified in Phase 6 |
| **macOS Universal Executable** (`arm64` + `x86_64`) | **2.75 MiB** (`2,880,848 B`) | Observed in prior universal `lipo` build |
| **Windows Native EXE** (excluding external assets) | **1.52 MiB** | Reported from standalone Windows host build (`4068f3a`) |
| **Android Release APK / AAB** (`arm64-v8a`, `x86_64`) | **4.92 MiB** / **4.84 MiB** | Reported from prior Android emulator-verified build (`36ce7e5`) |
| **Linux Native Binary / `.deb` / `.rpm`** | Built on Linux CI | ELF + `.deb`/`.rpm` packaging runs on `ubuntu-latest` CI (cannot run Linux ELF natively on macOS host) |
