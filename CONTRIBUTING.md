# Contributing to PingNative (`CONTRIBUTING.md`)

Thank you for contributing to PingNative! This guide explains how to build, test, and validate changes across the Rust workspace, TypeScript packages, and native hosts.

## Repository Layout

- `crates/` — Core Rust workspace:
  - `pingnative-css`: Token & Tailwind-subset parser
  - `pingnative-router`: Next.js App Router filesystem scanner & route history
  - `pingnative-compiler`: TSX/JSX lexer, parser, IR lowering & AOT codegen
  - `pingnative-runtime`: State hooks engine, persistent storage, security/redaction & native adapters
  - `pingnative-renderer`: Flexbox layout solver, SVG parser, display-list engine & desktop C/ObjC/Win32 backends
  - `pingnative-cli`: Native toolchain CLI (`info`, `doctor`, `routes`, `check`, `inspect`, `bench`, `clean`, `compile`, `dev`, `build`, `docs-matrix`)
- `packages/` — TypeScript NPM SDK packages (`@pingnative/core`, `@pingnative/next`, `@pingnative/compiler`, `@pingnative/cli`, `create-pingnative-app`, etc.)
- `examples/my-app` — Multi-route CRM sample app targeting Web (Next.js) + 5 native OS targets

## Prerequisites

- **Rust**: `rustc` / `cargo` (`stable`), `rustfmt`, `clippy`
- **Node.js & pnpm**: Node 22+ and `pnpm@9.15.0`
- **Platform SDKs (for target builds)**:
  - **macOS / iOS**: Xcode + Command Line Tools + iOS Simulator (`aarch64-apple-ios`, `aarch64-apple-ios-sim`, `x86_64-apple-ios`)
  - **Android**: Android SDK, NDK, Java 17 (`aarch64-linux-android`, `x86_64-linux-android`)
  - **Linux**: `libcairo2`, `libpangocairo-1.0-0`, `libgdk-pixbuf-2.0-0`, `libfontconfig1`, `libx11-6` (plus optional `libwayland-client0` + `libxkbcommon0` for Wayland), `libsecret-1-0`, `libssl3`, `libdbus-1-3`, `xvfb`
  - **Windows**: MSVC toolchain (`x86_64-pc-windows-msvc`)

## Local Verification Workflow

1. **Format & Strict Linting**
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   ```
2. **Rust Workspace Tests**
   ```bash
   cargo test --workspace
   # Optional live macOS HTTPS check:
   cargo test -p pingnative-runtime -- --ignored macos_live_https_urlsession_post
   ```
3. **TypeScript Workspace & Web App Checks**
   ```bash
   pnpm install
   pnpm -r --filter "./packages/*" build
   pnpm --filter @pingnative/core test
   pnpm --filter @pingnative/compiler test
   pnpm --filter my-app exec tsc --noEmit
   pnpm --filter my-app build
   ```
4. **CLI Diagnostics & Next.js Compatibility Scan**
   ```bash
   cargo run -p pingnative-cli -- doctor
   cargo run -p pingnative-cli -- check --app examples/my-app
   cargo run -p pingnative-cli -- docs-matrix
   cargo run --release -p pingnative-cli -- bench --app examples/my-app
   ```

## Architectural Rules

- **Zero Embedded JS Engine or WebView**: Do not add WebView, Hermes, V8, or Node.js runtime dependencies into native desktop/mobile binary targets.
- **Fail-Closed Security & Honest Capabilities**: Never silently downgrade `native.secureStorage` to plaintext or report stubbed hardware APIs as implemented. Always update `docs/NATIVE_API_MATRIX.md` via `pingnative docs-matrix` if module capabilities change.
- **No Fabricated Verification Results**: Distinguish host execution from cross-OS CI or unattached physical devices in docs, PR descriptions, and `TASKS.md`.
