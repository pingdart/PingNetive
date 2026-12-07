# PingNative `v0.1.0-alpha.5` Release Notes (Developer Preview)

**Version**: `0.1.0-alpha.5` (Internal Developer Preview)
**Scope**: Virtualized rendering (`VirtualList`, `VirtualGrid`, `SectionList`), layout cache & clone elimination, `60s` sustained multi-workload & live CoreGraphics FPS benchmarks, native cancellation & probe-vs-capture audit, iOS lock regression test, and unified six-platform accessibility.

---

## Highlights & Measured Verification Results

1. **Lazy Virtualized Rendering & Layout Complexity Fixes**
   - **Cache & Clone Fixes (`crates/pingnative-renderer`, `crates/pingnative-css`)**: Replaced clear-all cache eviction in `TEXT_MEASURE_CACHE` (`4096`) and `WRAP_TEXT_CACHE` (`2048`) with zero-alloc lookups + FIFO ring eviction, eliminated recursive `LayoutNode::clone()` inside `collect_commands` alongside leaf viewport culling, and added a bounded `512`-entry `STYLE_PARSE_CACHE` in `pingnative-css`.
   - **Universal `VirtualList`, `VirtualGrid` & `SectionList` (`@pingnative/core`, `pingnative-compiler`, `pingnative-runtime`, `pingnative-renderer`)**: Added Web components + pure `computeVirtualWindow` (`8/8` `@pingnative/core` tests), lazy compiler lowering with zero pre-instantiation (`20/20` compiler tests), and `O(1)`/`O(#deltas)` sparse variable-height materialization, overscan, keyboard navigation, coordinate-targeted nested scrolling, and `onEndReached` (`14/14` renderer tests).
   - **Scaling Results (`./target/release/pingnative bench --app examples/my-app --with-aot-build --json`)**:
     - `VirtualList` (`500` / `5,000` / `50,000` / `100,000` items): **`0.418 ms`** / **`0.373 ms`** / **`0.387 ms`** / **`0.367 ms`** warm mean (`~353×` speedup on `5,000` items vs `131.518 ms` flat non-virtualized list).
     - `VirtualGrid` (`50,000` tiles): **`1.799 ms`** warm mean (`1.940 ms` P95).

2. **Sustained 60-Second Performance Telemetry**
   - **Live Cocoa Window (`60s` `PINGNATIVE_PERF_FPS=1`)**: **`59.70 FPS`** (`3,582` presented frames in `60,003.95 ms`, `avg_draw_ms=0.62 ms`, `p50_draw_ms=0.36 ms`, `p95_draw_ms=2.40 ms`, `p99_draw_ms=2.63 ms`, `dropped_frames=8`, `cpu_ms=3,408.31 ms`, `max_rss_kib=108,000 KiB`).
   - **Six-Workload `pingnative bench --sustained --sustained-secs 60`**: `large_list_scroll` (`51.12 FPS`, `111.7 us` mean, `0` dropped), `complex_dashboard` (`51.38 FPS`, `224.1 us` mean, `1` dropped), `text_editing` (`51.97 FPS`, `1,996.4 us` mean, `5` dropped), `animation` (`51.57 FPS`, `946.1 us` mean, `3` dropped), `image_heavy` (`50.89 FPS`, `244.8 us` mean, `3` dropped), `navigation_transitions` (`51.21 FPS`, `343.6 us` mean, `1` dropped).

3. **Native SDK Honesty, Cancellation, iOS Lock Test & Six-Platform Accessibility**
   - **Cancellation & Capability Honesty**: Forwarded `_requestId` + `AbortSignal`/`TIMEOUT` cancellation from `@pingnative/core` and handled `method == "cancel"` in `NativeRuntime::call_module`; updated `win32::notify` to return `UNSUPPORTED` and marked partial/probe-only APIs honestly (`Pending`: Windows `notifications`, `biometrics.authenticate`, `bluetooth.scan`/`bluetoothLE.scan`, Linux `camera.capture`).
   - **Cross-Target Accessibility & iOS Regression Test**: Unified `AccessibilityNode` / C ABI `pingnative_engine_accessibility_json` feeding macOS `NSAccessibilityChildren`, iOS `UIAccessibilityElement`, Android `AccessibilityNodeProvider` (`PingNativeSurfaceView.kt` / `pingnative_jni.c`), Win32 `UiaNode`, and Linux `collect_atspi_tree` (`list`/`table`/`list-item`/`heading`); added & passed `testMediaLockReentrancyRegression` in `PingNativeIosTests`.

4. **Outside-Repo `.tgz` Package Verification (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`)**
   - Packed all 11 `0.1.0-alpha.5` tarballs and verified `/tmp/pn_alpha5_ext/app`: `npx pingnative info`, `check` (`supported=5, unsupported=0` incl. `<VirtualList>` `/virtual`), `migrate` round-trip, `next build` (`6/6`), `build macos --release` (`1,100,672 B` + smoke exit `0`), `build ios --release` (`** BUILD SUCCEEDED **`), and Android template verification.

## Verification Totals (macOS `arm64` Local Host)
- **Rust Workspace**: `cargo fmt --all -- --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` (`0` warnings), **`81/81` active tests + `1/1` live HTTPS TLS test**.
- **TypeScript & Web**: `11/11` packages built at `0.1.0-alpha.5`, **`8/8` `@pingnative/core`**, **`2/2` `@pingnative/compiler`**, `examples/my-app` `tsc --noEmit` + `next build` (`9/9` routes).
- **iOS Simulator**: **`7/7` `PingNativeIosTests` (`0` skipped, `2.408s`)** on `iPhone Duo` (`iOS 27.1`).
- **Pending Remote CI / Hardware**: `ubuntu-latest` (`xvfb-run` + `weston` + `--sustained --sustained-secs 1` + Android Gradle), `windows-latest` (`Win32` compile/run), physical iPhone/Android devices, and public NPM registry publishing remain outside local host scope.
