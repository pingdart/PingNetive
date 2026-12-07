# PingNative `v0.1.0-alpha.2` — Developer Preview Release Notes

**PingNative `v0.1.0-alpha.2`** focuses on **PingEngine layout optimization**, **independent standalone NPM native distribution**, **dynamic React Context Provider support**, **Next.js migration planning**, and **documentation alignment**.

## Highlights

1. **PingEngine Performance Optimization (`crates/pingnative-renderer`, `crates/pingnative-runtime`)**
   - Reduced warm layout latency on `examples/my-app` from **`31.68 ms` mean (`7e5be42`)** down to **`0.224 ms` mean / `0.240 ms` P95 (`compute_layout`)** and **`0.434 ms` mean / `0.382 ms` P95 (`touch_down`/`resize` -> drawlist)** (**141.7×** layout speedup; well under the `16.67 ms` 60 FPS frame budget).
   - Added bounded text measurement (`4096` cap) & line-wrap (`2048` cap) caches with HiDPI scale invalidation (`set_layout_display_scale`), thread-safe CoreText `CTFontRef`/`NSFont` caching in `macos_host.m`, single-pass intrinsic memoization, `LayoutFrameCache` dirty-subtree reuse & display-list reuse, `LayoutPerfMetrics` instrumentation, and `StateStore` event batching (`begin_batch`/`end_batch`).

2. **Independent Native NPM Distribution (`0.1.0-alpha.2`)**
   - Packaged standalone Rust runtime/renderer/CSS/router crates inside `@pingnative/{runtime,renderer,css,router}/crate` and host CLI binary inside `@pingnative/cli/native-bin/<platform>-<arch>/` with runtime SHA-256 verification (`checksums.sha256`).
   - Verified completely **outside** the PingNetive checkout (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`) via packed `.tgz` tarballs: `create-pingnative-app test-app`, `pingnative info`, `doctor`, `check`, `migrate --dry-run`, `build macos --release` (standalone `test-app.app` launched exit `0`), `build ios --release` (`xcodebuild` Simulator `** BUILD SUCCEEDED **`), `next build` (`5/5` static pages), and Android template sync.
   - Fixed Xcode `Resources/Fonts` & `Resources/public` folder creation (`ios_proj.rs`) so fresh projects without custom fonts or images build cleanly on iOS.

3. **React Compatibility & Migration Assistant**
   - Implemented dynamic reactive `<Context.Provider value={...}>` + nested Provider scoping + same-module helper component extraction (`compiles_dynamic_and_nested_context_providers_with_keyed_children_across_all_targets` passing across all 6 targets).
   - Added `pingnative migrate --app <path> [--dry-run] [--apply --yes] [--json]` to inspect Next.js apps and propose `@pingnative/core` adapters (`stor`, `os.isWeb`, API route separation) without modifying files unless `--apply --yes` is explicitly provided.

4. **Expanded Reproducible Benchmarks (`pingnative bench`) & Example Enhancements**
   - `pingnative bench` now separates TSX->IR lowering (`35.194 ms`), Rust AOT codegen (`2.362 ms`), complete `cargo build --release` (`5,380.27 ms`), shell init (`7.517 ms`), cold first frame (`17.313 ms`), warm frame P50/P95/P99 (`0.334 ms` / `0.382 ms` / `0.417 ms`), cache hit/miss counts, and `.app` bundle size (`2.20 MiB`).
   - Updated [examples/my-app/app/page.tsx](../examples/my-app/app/page.tsx) with frontend counter/snapshot/clipboard utilities and an AOT-compatible interactive Razorpay Frontend Test Checkout modal (`razorpay@^2.9.8` installed in `examples/my-app`), running offline cleanly across Web and Native targets.

## Explicit Limitations

- **Linux ELF Runtime Verification**: Local macOS host lacks `docker`/`podman`/`lima`/`gh`; Linux Wayland (`weston --headless`) + X11 (`xvfb-run`) + Secret Service + OpenSSL tests are configured in `.github/workflows/ci.yml` (`ubuntu-latest`) and await live CI observation.
- **Cross-OS Regression & Signing**: Latest Windows EXE (`windows-latest`), Android NDK/emulator (`arm64-v8a`/`x86_64`/`armeabi-v7a`), physical mobile hardware, and release code-signing/notarization remain external CI / credential steps. Do not publish to public NPM or create GitHub releases without explicit approval.
