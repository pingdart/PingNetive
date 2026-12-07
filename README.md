# PingNative (`v0.1.0-alpha.3` Developer Preview)

**Compile the supported React / Next.js TypeScript subset directly into standalone native desktop & mobile binaries — zero WebView, zero embedded V8/Hermes/Node VM — while keeping standard Next.js for Web.**

---

## Architecture Overview

```text
React + Next.js App Router (TS / TSX) + @pingnative/core (`native.*`)
   ├──► Web Target     ──► Next.js 16.5 + React DOM + SSR / SEO + /api/* routes
   └──► Native Targets ──► pingnative-compiler (Mandatory TS pre-check ─► TSX ─► IR ─► Rust AOT ─► LLVM)
                             ├── Android : JNI C ABI + Canvas/Paint + AndroidKeyStore (APK/AAB)
                             ├── iOS     : Swift/UIKit + CoreGraphics + Keychain + Apple Frameworks (.app/.ipa)
                             ├── macOS   : AppKit + CoreGraphics/CoreText + Keychain + Apple Frameworks (.app/.dmg)
                             ├── Windows : Win32/GDI+/ClearType + DPAPI + WinHTTP (.exe)
                             └── Linux   : Wayland (wl_shm/xdg-shell) & X11 + Cairo/Pango + Secret Service (.deb/.rpm/AppDir)
```

---

## Platform Status Summary (`0.1.0-alpha.3`)

| Platform | Verification Level (`0.1.0-alpha.3`) | Notes |
| :--- | :--- | :--- |
| **Web (Next.js 16.5)** | **Build & Test Verified** | `@pingnative/core` (`6/6`), `@pingnative/compiler` (`2/2`), `tsc --noEmit`, `next build` (`9/9` routes), and outside-repo `.tgz` Web build (`5/5`) verified. |
| **macOS (Universal `arm64` + `x86_64`)** | **Standalone & External-`.tgz` Verified** | `3.13 MiB` (`3,279,296 B`) universal binary (`3.89 MiB` `.app` bundle) + `2.12 MiB` `.dmg`, SHA-256 Keychain vault, `AVFoundation`/`CoreLocation`/`LocalAuthentication`/`CoreBluetooth`/`Contacts` bridges, live `NSURLSession` TLS POST, `10x` launch P50 **`300.8 ms`** (`149.18 ms` P50 TTFF); external `.tgz` app built & launched outside repo. |
| **iOS (Xcode / Simulator)** | **Simulator & External-`.tgz` Verified (`6/6` XCTests)** | `PingNativeIosTests` XCTest suite passing in **`1.904s`** on `iPhone Duo` (`iOS 27.1`), plus external `.tgz` `xcodebuild` Simulator & Device build passing; physical device & `.ipa` require Apple Team ID. |
| **Android (Multi-ABI)** | **Prior Emulator Verified (`36ce7e5`) + External Template Sync Verified** | Standalone `4.92 MiB` APK / `4.84 MiB` AAB (`arm64-v8a`, `x86_64`, `armeabi-v7a`) verified in prior emulator run; external `.tgz` project sync verified cleanly (NDK/SDK not installed on local macOS host). |
| **Windows (Win32 x64)** | **Prior Host Verified (`4068f3a`)** | Standalone `1.52 MiB` EXE, Win32 GDI+/ClearType, DPAPI, WinHTTP TLS (`4068f3a`); `windows-latest` CI configured. |
| **Linux (Wayland & X11)** | **Implemented + Portable Tests Verified; ELF Execution Pending (`ubuntu-latest` CI)** | Native Wayland `wl_shm`/`xdg_toplevel` + X11 XIM UTF-8 + AT-SPI + `.deb`/`.rpm`/`AppDir`. ELF binaries cannot execute locally on macOS host (`docker`/`podman`/`lima` absent). |

---

## Developer CLI (`pingnative`)

| Command | Purpose |
| :--- | :--- |
| `pingnative info` | Display CLI version (`0.1.0-alpha.3`), host platform/arch, and toolchain summary |
| `pingnative doctor` | Audit Rust toolchains, targets, Xcode/Android SDKs, and Linux GUI shared libs |
| `pingnative routes --app <dir>` | List discovered Next.js App Router pages and nested layouts |
| `pingnative check --app <dir> [--json] [--skip-typecheck]` | Run mandatory TS semantic check + AOT compatibility scan (non-destructive) |
| `pingnative inspect --app <dir> [--json]` | Detailed classification (`supported`, `requires-adapter`, `web-only`, `unsupported`) |
| `pingnative migrate --app <dir> [--dry-run] [--apply --yes] [--revert]` | Reversible Next.js migration advisor with backup manifests (`.pingnative/migrate-backup/`) |
| `pingnative bench --app <dir> [--json] [--with-aot-build]` | Measure TSX->IR, Rust codegen, optional full build, engine boot, layout P50/P95/P99, uncached delta & synthetic stress benchmarks |
| `pingnative clean --app <dir>` | Remove `.pingnative` build artifacts |
| `pingnative compile --app <dir>` | Run TS semantic pre-check + compile TSX routes into native Rust AOT crate |
| `pingnative build <target> --app <dir>` | Build standalone native `.app`/`.dmg`, `.exe`, `.deb`/`.rpm`, `.apk`/`.aab`, Xcode project, or Next.js web bundle |

---

## Measured Numbers (`examples/my-app` on macOS `arm64`, Release `0.1.0-alpha.3`)

- **TSX-to-IR Lowering / Rust Codegen**: **`8.240 ms`** / **`0.663 ms`** (5 routes, `31,765 B` TSX -> `158,237 B` Rust IR)
- **Complete Native AOT Build (`cargo build --release`)**: **`6,743.133 ms` (`6.74 s`)**
- **Warm Frame (`100x` state/resize -> layout -> drawlist)**: **`0.428 ms` mean / `0.371 ms` P95** *(down from `31.68 ms` alpha.1 relayout baseline — **74.0× faster**)*
- **Warm `compute_layout` (`100x`) vs Identical Uncached Baseline**: **`0.220 ms` mean** vs **`0.558 ms`** (`identicalUncachedUs` clearing text/wrap caches every run — **2.54×** cache delta)
- **Synthetic Stress Benchmarks (`PingEngine`)**: `500`-row list (**`3.966 ms`** warm), `12×16` (`192`-card) grid (**`1.506 ms`** warm), `60x` animated tick (**`0.567 ms`** mean)
- **Standalone `PingNative.app` Launch + First Frame (`10x` `env -i`)**: **`300.8 ms` P50 wall** (`1,991.1 ms` cold launch #1, `281.7–334.4 ms` warm #2–#10), **`149.18 ms` P50 `ttff_ms`**, **`105.45 MiB`** mean max RSS
- **macOS Universal Binary / `.app` Bundle / `.dmg`**: **`3.13 MiB`** / **`3.89 MiB`** / **`2.12 MiB`**

Full methodology and caveats: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

---

## Documentation

- [QUICKSTART.md](QUICKSTART.md) — Install, stage/pack, inspect, migrate, and build your first app
- [COMPATIBILITY.md](COMPATIBILITY.md) — Supported React/Next.js subset, callback props, `<Context.Provider>`, & `check`/`migrate` guide
- [docs/NATIVE_API_MATRIX.md](docs/NATIVE_API_MATRIX.md) — Cross-platform `native.*` hardware/OS module status
- [docs/COMPILER_SUPPORT.md](docs/COMPILER_SUPPORT.md) — TSX compiler pipeline (`PING-E*` & `PING-TS*`)
- [docs/RENDERER_ARCHITECTURE.md](docs/RENDERER_ARCHITECTURE.md) — Flexbox solver, bounded caches, SVG engine, and OS backends
- [docs/BENCHMARKS.md](docs/BENCHMARKS.md) — Reproducible compile, 10x startup/TTFF, layout P50/P95/P99, synthetic stress & bundle benchmarks
- [docs/RELEASE_NOTES_v0.1.0-alpha.3.md](docs/RELEASE_NOTES_v0.1.0-alpha.3.md) — `v0.1.0-alpha.3` universal hardware SDK & stabilization notes
- [SECURITY.md](SECURITY.md) — Vault isolation, log redaction, sandbox rules & checksum verification
- [CONTRIBUTING.md](CONTRIBUTING.md) — Workspace setup, tests, and architectural rules
- [CHANGELOG.md](CHANGELOG.md) & [LICENSE](LICENSE) (MIT)
