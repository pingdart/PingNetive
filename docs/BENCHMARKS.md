# PingNative Benchmarks (`docs/BENCHMARKS.md`)

All current timings below were measured against `examples/my-app` (5 routes, `31,765 bytes` TSX source, `158,237 bytes` generated Rust IR) using the release CLI benchmark harness (`./target/release/pingnative bench --app examples/my-app --with-aot-build`) and macOS `/usr/bin/time -l`. Historical cross-OS artifact sizes and prior baseline timings are labeled explicitly by commit.

## 1. Reproducing Locally

```bash
cargo run --release -p pingnative-cli -- bench --app examples/my-app --with-aot-build
cargo run --release -p pingnative-cli -- build macos --app examples/my-app --release --dmg
env -i HOME="$HOME" PATH=/usr/bin:/bin PINGNATIVE_SMOKE_TEST=1 PINGNATIVE_SMOKE_EXIT_MS=1 \
  /usr/bin/time -l ./examples/my-app/.pingnative/macos/PingNative.app/Contents/MacOS/PingNative
```

## 2. Compilation, Initialization & Layout Performance (macOS `arm64`, Release Profile)

> Note: TSX-to-IR lowering, Rust codegen, and complete `cargo build --release` compilation are timed and reported separately so IR lowering is never equated with full native AOT binary compilation.

| Phase / Metric | `0.1.0-alpha.2` Measured | Baseline (`7e5be42`) | Measurement Scope |
| :--- | :---: | :---: | :--- |
| **Route Scan + TSX-to-IR Lowering** | **35.194 ms** | `5.022 ms` (18.8 KB app) | All 5 TSX routes (`31,765 B` source) parsed & lowered for `MacOS` |
| **Rust AOT Code Generation** | **2.362 ms** | — | Emits `158,237 B` of Rust `NativeApp` & router code |
| **Complete Native AOT Build** (`cargo build --release`) | **5,380.271 ms** (`5.38 s`) | — | Full release compilation & linking of `PingNative` binary |
| **Shell Initialization** (`DesktopShellApp`) | **7.517 ms** | — | Multi-route AOT IR + PingCSS style resolution |
| **First Frame Layout** (`PingEngine::new`) | **17.313 ms** (`46` cmds) | `34.577 ms` (`19` cmds) | Cold `CoreText` font resolution + initial flexbox layout + draw list |
| **Warm State/Resize -> Frame (`100x`)** | **0.434 ms** mean / **0.382 ms** P95 | **31.68 ms** mean / **32.98 ms** P95 | Min `93.2 us`, P50 `334.0 us`, P99 `416.5 us` (**73.0× faster** vs baseline; includes event dispatch + relayout + display-list reuse) |
| **Warm `compute_layout` (`100x`)** | **0.224 ms** mean / **0.240 ms** P95 | **31.68 ms** mean | Min `207.8 us`, P50 `221.8 us`, P99 `275.4 us` (**141.7× faster** via bounded text/wrap/intrinsic caches & CoreText `CTFontRef` cache) |
| **Standalone `.app` Cold Launch + First Draw + Exit** | **1.47 s** real (`0.13 s` user / `0.30 s` sys) | `1.16 s` | Clean `env -i` AppKit launch of `PingNative.app` (`PINGNATIVE_SMOKE_EXIT_MS=1`) via `/usr/bin/time -l` |
| **macOS Process Memory (Smoke Launch)** | **37.13 MiB** (`38,930,688 B`) peak footprint | `36.66 MiB` | Maximum RSS `106.92 MiB` (`112,115,712 B` incl. AppKit/CoreGraphics dyld caches) |

### Layout Cache Instrumentation (`examples/my-app`, 100 iterations)
- **Text measurement cache**: `98,458` hits / `26` misses (`60` active entries, `4096`-entry cap)
- **Wrap cache**: `47,734` hits / `149` misses (`2048`-entry cap)
- **Intrinsic pass memoization**: `6,491` hits / `77,456` misses (single-pass deduplication across nested flex trees)
- **Display list reuse**: `49` no-op frame skips on identical resize/tree signatures

## 3. Standalone Artifact & Bundle Sizes (`examples/my-app`)

| Platform / Artifact | Size / Timing | Status & Source |
| :--- | :---: | :--- |
| **macOS ARM64 Executable** (`PingNative.app/Contents/MacOS/PingNative`) | **1.43 MiB** (`1,504,576 B`) | Built & verified in `0.1.0-alpha.2` (`aarch64-apple-darwin`) |
| **macOS `.app` Total Bundle** (`PingNative.app/`) | **2.20 MiB** (`2,306,214 B`) | Includes Info.plist, `AppIcon.icns`, bundled fonts (`Resources/fonts`), and `public/` assets |
| **macOS Compressed DMG** (`PingNative.dmg`) | **1.41 MiB** (`1,477,935 B`) | Built & verified via `hdiutil` in `0.1.0-alpha.2` |
| **Standalone External App (`test-app`, macOS binary)** | **0.92 MiB** (`968,352 B`) | Built cleanly outside repo via packed `0.1.0-alpha.2` `.tgz` tarballs |
| **iOS Simulator XCTest Suite** (`PingNativeIosTests`, `5/5`) | **0.851 s** | Re-verified in `0.1.0-alpha.2` on `iPhone Duo`, `iOS 27.1` (prior `0.1.0-alpha.1` run: `1.244s`; historical Phase 5 run: `1.847s`) |
| **macOS Universal Executable** (`arm64` + `x86_64`) | **2.75 MiB** (`2,880,848 B`) | Historical Phase 5 universal `lipo` build |
| **Windows Native EXE** (excluding external assets) | **1.52 MiB** | Reported from preceding Windows host build (`4068f3a`) |
| **Android Release APK / AAB** (`arm64-v8a`, `x86_64`, `armeabi-v7a`) | **4.92 MiB** / **4.84 MiB** | Reported from preceding Android emulator-verified build (`36ce7e5`) |
| **Linux Native Binary / `.deb` / `.rpm`** | **CI verification pending** | Configured on `ubuntu-latest` CI; cannot execute Linux ELF binaries locally on macOS host |
