# PingNative Quickstart (`QUICKSTART.md`)

Get started with **PingNative `v0.1.0-alpha.5` (Developer Preview)** in under five minutes.

## 1. Scaffold or Inspect an App

From the PingNative monorepo (or using `@pingnative/cli` & `create-pingnative-app` `0.1.0-alpha.5` tarballs/packages):

```bash
# Option A: Scaffold a new project
npx create-pingnative-app@0.1.0-alpha.5 my-app
cd my-app
pnpm install

# Option B: Inspect the included CRM example inside this repository
cd examples/my-app
```

Check your environment toolchains and compatibility scan first:

```bash
# Rust workspace CLI (recommended inside this repo)
cargo run -p pingnative-cli -- info
cargo run -p pingnative-cli -- doctor
cargo run -p pingnative-cli -- check --app examples/my-app
cargo run -p pingnative-cli -- routes --app examples/my-app
```

Or inside a standalone app project using the Node SDK CLI:

```bash
pnpm exec pingnative info
pnpm exec pingnative doctor
pnpm exec pingnative inspect
pnpm exec pingnative check
pnpm exec pingnative migrate --dry-run
# Or opt-in reversible source transform + backup/revert:
pnpm exec pingnative migrate --apply --yes
pnpm exec pingnative migrate --revert
pnpm exec pingnative migrate --revert --force
```

## 2. Run on Web (Next.js 16.5)

```bash
pnpm --filter my-app exec tsc --noEmit
pnpm --filter my-app build
# Or dev server:
pnpm --filter my-app dev
```

## 3. Build & Run Standalone Native Targets

> Native AOT targets require the Rust toolchain (`cargo`) and target OS SDKs. Both `pingnative compile` and `pingnative build` enforce mandatory TypeScript semantic pre-checks (`tsc` / `validateAppTypeScriptSemantics`) by default before codegen unless `--skip-typecheck` is explicitly passed. Outside the PingNative monorepo, `@pingnative/cli` automatically stages bundled `@pingnative/{css,router,runtime,renderer}/crate` SDK crates and SHA-256-verifies its host `pingnative` binary.

### macOS Standalone `.app` & `.dmg`

```bash
cargo run --release -p pingnative-cli -- build macos --app examples/my-app --release --arch universal --dmg
PINGNATIVE_SMOKE_TEST=1 PINGNATIVE_SMOKE_EXIT_MS=800 ./examples/my-app/.pingnative/macos/PingNative.app/Contents/MacOS/PingNative
```

### iOS Simulator & XCTests (Xcode)

```bash
cargo run --release -p pingnative-cli -- build ios --app examples/my-app --release
# Open examples/my-app/.pingnative/ios/PingNative.xcodeproj in Xcode, or run xcodebuild test
```

### Windows Native EXE

```bash
cargo run --release -p pingnative-cli -- build windows --app examples/my-app --release
```

### Linux Desktop Binary & Packages (`.deb` / `AppDir` / `.rpm`)

```bash
cargo run --release -p pingnative-cli -- build linux --app examples/my-app --release --deb --appimage --rpm
```

### Android Multi-ABI APK / AAB

```bash
cargo run --release -p pingnative-cli -- build android --app examples/my-app --abi arm64-v8a,x86_64 --release --aab
```

## 4. Run Reproducible Local Benchmarks

```bash
cargo run --release -p pingnative-cli -- bench --app examples/my-app
cargo run --release -p pingnative-cli -- bench --app examples/my-app --sustained --sustained-secs 60
```
