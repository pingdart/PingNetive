# Changelog

All notable changes to **PingNative** are documented in this file.

## [`0.1.0-alpha.2`] — Performance & Independent Packaging Stabilization

### Performance (`crates/pingnative-renderer`, `crates/pingnative-runtime`, `crates/pingnative-css`)
- **141.7× Warm Layout Speedup** (`31.68 ms` baseline -> `0.224 ms` warm `compute_layout` mean / `0.434 ms` warm `state->frame` mean on `examples/my-app`):
  - Added bounded `TEXT_MEASURE_CACHE` (`4096`) and `WRAP_TEXT_CACHE` (`2048`) keyed on text, font size, weight, font family, and HiDPI display scale (`set_layout_display_scale`).
  - Added thread-safe `CTFontRef` & `NSFont` caches (`256` cap) inside `macos_host.m` with automatic invalidation on runtime custom font registration (`register_custom_font_files`).
  - Added `Style::hash_into`, single-pass intrinsic memoization, `LayoutFrameCache` dirty-subtree layout reuse, display-list skip on unchanged frames, and `LayoutPerfMetrics` counters.
  - Added `StateStore::begin_batch`/`end_batch`/`with_batch` coalescing multi-slot state updates inside `RuntimeHost::trigger()`.

### Distribution & Tooling (`packages/*`, `crates/pingnative-cli`, `scripts/stage-npm-native-sdk.mjs`)
- **Independent Standalone NPM Native Builds**: Bundled standalone `@pingnative/{css,router,runtime,renderer}/crate` Rust sources and SHA-256 checksummed host CLI binary inside `@pingnative/cli/native-bin`, fixing `chmod +x` preservation, `spawnSync` exit propagation, and empty iOS `Resources/Fonts` / `Resources/public` folder creation (`ios_proj.rs`). Verified clean outside-repo macOS `.app` build/smoke launch, iOS Simulator build, Next.js build, and Android project sync.
- **Next.js Migration Assistant**: Added `pingnative migrate --app <path> [--dry-run] [--apply --yes] [--json]`.
- **Expanded `pingnative bench`**: Added distinct timings for TSX->IR, Rust codegen, optional `--with-aot-build` `cargo build --release`, P50/P95/P99 warm frame & layout latencies, cache hit/miss instrumentation, and `.app` bundle sizes.

### React Compatibility & Documentation
- Enabled reactive dynamic `<Context.Provider value={...}>` + nested Provider scoping + same-module helper component extraction (`18/18` compiler tests passing across 6 targets).
- Synchronized all docs (`BENCHMARKS.md`, `COMPILER_SUPPORT.md`, `IMPLEMENTATION_STATUS.md`, `PLATFORM_SUPPORT.md`, `REACT_COMPATIBILITY.md`, `NATIVE_API_MATRIX.md`, `TASKS.md`, `README.md`).

---

## [`0.1.0-alpha.1`] — Initial Developer Preview

- Added `pingnative info`, `doctor`, `check`, `inspect`, `bench`, `clean`, Wayland client + X11 XIM + AT-SPI D-Bus registration + opt-in `PINGNATIVE_HEADLESS=1`, NIST CAVP SHA-256 verification, `!os.isDebug` demo token guard, MIT `LICENSE`, and Developer Preview documentation suite (`7e5be42`).
