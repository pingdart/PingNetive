# Changelog

All notable changes to **PingNative** are documented in this file.

## [`0.1.0-alpha.1`] — Developer Preview

### Added
- **Unified Developer CLI (`crates/pingnative-cli` & `@pingnative/cli`)**:
  - Added `pingnative info`, `pingnative doctor`, `pingnative check [--json] [--skip-typecheck]`, `pingnative inspect [--json]`, `pingnative bench`, and `pingnative clean`.
  - Automatic TypeScript semantic pre-validation (`run_ts_semantic_precheck`) integrated into `pingnative compile` and `pingnative build` (bypassable only via explicit `--skip-typecheck`).
  - Non-destructive Next.js compatibility scanner (`crates/pingnative-cli/src/scanner.rs`) classifying App Router routes, hooks, TypeScript syntax, third-party NPM imports, browser APIs, and PingCSS classes into `supported`, `requires-adapter`, `web-only`, and `unsupported`.
- **Linux Native Wayland, X11 IME & AT-SPI Hardening (`crates/pingnative-renderer`)**:
  - Implemented `pn_try_run_wayland` (`libwayland-client.so.0` + `xdg_wm_base` + `xdg_toplevel` + `wl_shm` Cairo ARGB8888 rendering + `libxkbcommon.so.0` keyboard + pointer scroll/click).
  - Upgraded X11 event loop with `XOpenIM`/`XCreateIC`/`Xutf8LookupString` UTF-8 input and immediate `Expose` post-map draw.
  - Added `pn_linux_atspi_register` D-Bus registration (`org.a11y.Bus`).
  - Strictly gated headless offscreen fallback behind explicit `PINGNATIVE_HEADLESS=1` so GUI verification cannot silently pass without a live display server.
- **Security & Cryptographic Verification (`crates/pingnative-runtime`)**:
  - Verified `security::sha256_bytes` against NIST FIPS 180-4 single-block, multi-block, and 1000-byte CAVP test vectors (`sha256_matches_nist_test_vectors`).
  - Added malformed HTTP, chunked transfer decoding, and Bearer/token log redaction regression tests (`http_parser_rejects_malformed_decodes_chunked_and_redacts_secrets`), plus `#[cfg(target_os = "linux")]` fail-closed TLS & Secret Service tests.
  - Guarded demo token sealing in `examples/my-app/app/login/page.tsx` behind `!os.isDebug` (`os.isDebug === true` dev-only issuance).
- **Reproducible Benchmark Suite (`pingnative bench` & `docs/BENCHMARKS.md`)**:
  - Added release build AOT compile, initial frame boot, 100-iteration warm re-layout latency, and artifact size reporting.
- **Versioned `0.1.0-alpha.1` NPM Workspace Packages & Release Docs**:
  - Synchronized all 11 `packages/*` manifests to `0.1.0-alpha.1` (`MIT`), fixed recursive binary lookup in `@pingnative/cli`, fixed Tailwind v4 setup in `create-pingnative-app`, and verified end-to-end clean-workspace tarball installation + `next build`.
  - Added `LICENSE`, `QUICKSTART.md`, `CONTRIBUTING.md`, `SECURITY.md`, `COMPATIBILITY.md`, `CHANGELOG.md`, and `docs/RELEASE_NOTES_v0.1.0-alpha.1.md`.
