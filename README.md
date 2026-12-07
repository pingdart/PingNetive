# PingNative (`v0.1.0-alpha.2` Developer Preview)

**Compile the supported React / Next.js TypeScript subset directly into standalone native desktop & mobile binaries — zero WebView, zero embedded V8/Hermes/Node VM — while keeping standard Next.js for Web.**

---

## Architecture Overview

```text
React + Next.js App Router (TS / TSX) + @pingnative/core (`native.*`)
   ├──► Web Target     ──► Next.js 16.5 + React DOM + SSR / SEO + /api/* routes
   └──► Native Targets ──► pingnative-compiler (Mandatory TS pre-check ─► TSX ─► IR ─► Rust AOT ─► LLVM)
                             ├── Android : JNI C ABI + Canvas/Paint + AndroidKeyStore (APK/AAB)
                             ├── iOS     : Swift/UIKit + CoreGraphics + Keychain (.app/.ipa)
                             ├── macOS   : AppKit + CoreGraphics/CoreText + Keychain (.app/.dmg)
                             ├── Windows : Win32/GDI+/ClearType + DPAPI + WinHTTP (.exe)
                             └── Linux   : Wayland (wl_shm/xdg-shell) & X11 + Cairo/Pango + Secret Service (.deb/.rpm/AppDir)
```

---

## Platform Status Summary (`0.1.0-alpha.2`)

| Platform | Verification Level (`0.1.0-alpha.2`) | Notes |
| :--- | :--- | :--- |
| **Web (Next.js 16.5)** | **Build & Test Verified** | `@pingnative/core`, `@pingnative/compiler`, `tsc --noEmit`, `next build` (`9/9` routes), and outside-repo `.tgz` Web build verified. |
| **macOS (`arm64` / Universal)** | **Standalone & External-`.tgz` Verified** | `1.43 MiB` (`1,504,576 B`) binary (`2.20 MiB` `.app` bundle) + `1.41 MiB` `.dmg`, SHA-256 Keychain vault, live `NSURLSession` TLS POST, `env -i` launch exit `0` (`1.47 s`, `37.13 MiB` footprint); external `.tgz` `test-app.app` built & launched outside repo. |
| **iOS (Xcode / Simulator)** | **Simulator & External-`.tgz` Verified (`5/5` XCTests)** | `PingNativeIosTests` XCTest suite passing in **`0.851s`** on `iPhone Duo` (`iOS 27.1`), plus external `.tgz` `xcodebuild` Simulator build passing; physical device & `.ipa` require Apple Team ID. |
| **Android (Multi-ABI)** | **Prior Emulator Verified (`36ce7e5`) + External Template Sync Verified** | Standalone `4.92 MiB` APK / `4.84 MiB` AAB (`arm64-v8a`, `x86_64`, `armeabi-v7a`) verified in prior emulator run; external `.tgz` project sync verified cleanly (NDK/SDK not installed on local macOS host). |
| **Windows (Win32 x64)** | **Prior Host Verified (`4068f3a`)** | Standalone `1.52 MiB` EXE, Win32 GDI+/ClearType, DPAPI, WinHTTP TLS (`4068f3a`); `windows-latest` CI configured. |
| **Linux (Wayland & X11)** | **Implemented + Portable Tests Verified; ELF Execution Pending (`ubuntu-latest` CI)** | Native Wayland `wl_shm`/`xdg_toplevel` + X11 XIM UTF-8 + AT-SPI + `.deb`/`.rpm`/`AppDir`. ELF binaries cannot execute locally on macOS host (`docker`/`podman`/`lima` absent). |

---

## Developer CLI (`pingnative`)

| Command | Purpose |
| :--- | :--- |
| `pingnative info` | Display CLI version (`0.1.0-alpha.2`), host platform/arch, and toolchain summary |
| `pingnative doctor` | Audit Rust toolchains, targets, Xcode/Android SDKs, and Linux GUI shared libs |
| `pingnative routes --app <dir>` | List discovered Next.js App Router pages and layouts |
| `pingnative check --app <dir> [--json] [--skip-typecheck]` | Run mandatory TS semantic check + AOT compatibility scan (non-destructive) |
| `pingnative inspect --app <dir> [--json]` | Detailed classification (`supported`, `requires-adapter`, `web-only`, `unsupported`) |
| `pingnative migrate --app <dir> [--dry-run] [--apply --yes]` | Next.js migration advisor for `@pingnative/core` adapters & config scaffolding |
| `pingnative bench --app <dir> [--json] [--with-aot-build]` | Measure TSX->IR, Rust codegen, optional full build, engine boot, layout P50/P95/P99 & cache stats |
| `pingnative clean --app <dir>` | Remove `.pingnative` build artifacts |
| `pingnative compile --app <dir>` | Run TS semantic pre-check + compile TSX routes into native Rust AOT crate |
| `pingnative build <target> --app <dir>` | Build standalone native `.app`/`.dmg`, `.exe`, `.deb`/`.rpm`, `.apk`/`.aab`, Xcode project, or Next.js web bundle |

---

## Measured Numbers (`examples/my-app` on macOS `arm64`, Release `0.1.0-alpha.2`)

- **TSX-to-IR Lowering / Rust Codegen**: **`35.194 ms`** / **`2.362 ms`** (5 routes, `31,765 B` TSX)
- **Complete Native AOT Build (`cargo build --release`)**: **`5,380.271 ms` (`5.38 s`)**
- **Warm Frame (`100x` state/resize -> layout -> drawlist)**: **`0.434 ms` mean / `0.382 ms` P95** *(down from `31.68 ms` baseline — **73.0× faster**)*
- **Warm `compute_layout` (`100x`)**: **`0.224 ms` mean / `0.240 ms` P95** *(**141.7× faster** than baseline)*
- **Standalone `PingNative.app` Launch + First Frame (`env -i`)**: **`1.47 s`** wall time, **`37.13 MiB`** peak footprint (`106.92 MiB` max RSS)
- **macOS `arm64` Binary / `.app` Bundle / `.dmg`**: **`1.43 MiB`** / **`2.20 MiB`** / **`1.41 MiB`**

Full methodology and caveats: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

---

## Documentation

- [QUICKSTART.md](QUICKSTART.md) — Install, stage/pack, inspect, migrate, and build your first app
- [COMPATIBILITY.md](COMPATIBILITY.md) — Supported React/Next.js subset, `<Context.Provider>`, & `check`/`migrate` guide
- [docs/NATIVE_API_MATRIX.md](docs/NATIVE_API_MATRIX.md) — Cross-platform `native.*` hardware/OS module status
- [docs/COMPILER_SUPPORT.md](docs/COMPILER_SUPPORT.md) — TSX compiler pipeline (`PING-E*` & `PING-TS*`)
- [docs/RENDERER_ARCHITECTURE.md](docs/RENDERER_ARCHITECTURE.md) — Flexbox solver, caches, SVG engine, and OS backends
- [docs/BENCHMARKS.md](docs/BENCHMARKS.md) — Reproducible compile, boot, layout P50/P95/P99, and bundle benchmarks
- [docs/RELEASE_NOTES_v0.1.0-alpha.2.md](docs/RELEASE_NOTES_v0.1.0-alpha.2.md) — `v0.1.0-alpha.2` performance & packaging notes
- [SECURITY.md](SECURITY.md) — Vault isolation, log redaction, sandbox rules & checksum verification
- [CONTRIBUTING.md](CONTRIBUTING.md) — Workspace setup, tests, and architectural rules
- [CHANGELOG.md](CHANGELOG.md) & [LICENSE](LICENSE) (MIT)
