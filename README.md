# PingNative (`v0.1.0-alpha.4` Developer Preview)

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

## Platform Status Summary (`0.1.0-alpha.4`)

| Platform | Verification Level (`0.1.0-alpha.4`) | Notes |
| :--- | :--- | :--- |
| **Web (Next.js 16.5)** | **Build & Test Verified** | `@pingnative/core` (`7/7`), `@pingnative/compiler` (`2/2`), `tsc --noEmit`, `next build` (`9/9` routes), and outside-repo `.tgz` Web build (`5/5`) verified. |
| **macOS (Universal `arm64` + `x86_64`)** | **Standalone & External-`.tgz` Verified** | `3.13 MiB` (`3,280,256 B`) universal binary (`3.89 MiB` `.app` bundle) + `2.13 MiB` `.dmg`, SHA-256 Keychain vault, Apple framework hardware adapters, live `NSURLSession` TLS POST, **`55.04 FPS`** presented CoreGraphics (`0.96 ms` `avg_draw_ms`); external `.tgz` app (`993,936 B`) built & launched outside repo. |
| **iOS (Xcode / Simulator)** | **Simulator & External-`.tgz` Verified (`6/6` XCTests)** | `PingNativeIosTests` XCTest suite passing in **`1.801s`** on `iPhone Duo` (`iOS 27.1`), including real PCM WAV `AVAudioPlayer` lifecycle test (`mediaLock` deadlock fixed), plus external `.tgz` `xcodebuild` Simulator & Device build passing; physical device & `.ipa` require Apple Team ID. |
| **Android (Multi-ABI)** | **Phase 9 Hardware SDK & External Sync Implemented; Prior Emulator Verified (`36ce7e5`)** | Added `PingNativeNativeFeatures.kt` camera/video/audio/location/BLE/biometrics/contacts/SAF/notifications/sensors + `MainActivity.kt` result delegation; external `.tgz` template sync verified cleanly (NDK/SDK missing on local macOS host; `ubuntu-latest` CI configured). |
| **Windows (Win32 x64)** | **Phase 9 Hardware DLL/UIA Added; Prior Host Verified (`4068f3a`)** | Added Win32 hardware DLL bindings (`winmm`/`comdlg32`/`bthprops`/`winbio`/`SetThreadExecutionState`) + `UiaNode` (`WM_GETOBJECT`), portable tests verified; standalone `1.52 MiB` EXE regression targets `windows-latest` CI. |
| **Linux (Wayland & X11)** | **Phase 9 V4L2/D-Bus + Wayland/X11 Portable Tests Verified (`ubuntu-latest` CI Pending)** | Added V4L2 camera probe + BlueZ/fprintd D-Bus probes alongside native Wayland/X11 XIM/AT-SPI + `.deb`/`.rpm`/`AppDir`. ELF binaries cannot execute locally on macOS host (`docker`/`podman`/`lima` absent). |

---

## Developer CLI (`pingnative`)

| Command | Purpose |
| :--- | :--- |
| `pingnative info` | Display CLI version (`0.1.0-alpha.4`), host platform/arch, and toolchain summary |
| `pingnative doctor` | Audit Rust toolchains, targets, Xcode/Android SDKs, and Linux GUI shared libs |
| `pingnative routes --app <dir>` | List discovered Next.js App Router pages and nested layouts |
| `pingnative check --app <dir> [--json] [--skip-typecheck]` | Run mandatory TS semantic check + AOT compatibility scan (non-destructive) |
| `pingnative inspect --app <dir> [--json]` | Detailed classification (`supported`, `requires-adapter`, `web-only`, `unsupported`) |
| `pingnative migrate --app <dir> [--dry-run] [--apply --yes] [--revert [--force]]` | Atomic SHA-256 Next.js migration advisor with backup conflict guard (`.pingnative/migrate-backup/`) |
| `pingnative bench --app <dir> [--json] [--with-aot-build]` | Measure TSX->IR, Rust codegen, optional full build, engine boot, layout P50/P95/P99, uncached delta & synthetic stress benchmarks |
| `pingnative clean --app <dir>` | Remove `.pingnative` build artifacts |
| `pingnative compile --app <dir>` | Run TS semantic pre-check + compile TSX routes into native Rust AOT crate |
| `pingnative build <target> --app <dir>` | Build standalone native `.app`/`.dmg`, `.exe`, `.deb`/`.rpm`, `.apk`/`.aab`, Xcode project, or Next.js web bundle |

---

## Measured Numbers (`examples/my-app` on macOS `arm64`, Release `0.1.0-alpha.4`)

- **TSX-to-IR Lowering / Rust Codegen**: **`8.661 ms`** / **`0.786 ms`** (5 routes, `31,765 B` TSX -> `158,237 B` Rust IR)
- **Complete Native AOT Build (`cargo build --release`)**: **`8,194.591 ms` (`8.19 s`)**
- **Warm Frame (`100x` state/resize -> layout -> drawlist)**: **`0.430 ms` mean / `0.374 ms` P95** *(vs `31.68 ms` alpha.1 relayout baseline)*
- **Warm `compute_layout` (`100x`) vs Identical Uncached Baseline**: **`0.224 ms` mean** vs **`0.554 ms`** (`identicalUncachedUs` clearing text/wrap caches every run — **2.47×** cache delta)
- **Synthetic Stress Benchmarks (`PingEngine`)**: `500`-row list (**`3.839 ms`** warm), `5,000`-row flat list (**`174.187 ms`** warm — non-virtualized), `12×16` (`192`-card) grid (**`1.657 ms`** warm), `60x` animated tick (**`0.615 ms`** mean), text input/scroll (**`0.225 ms`** mean), `120`-image/SVG tree (**`0.832 ms`** warm), `1,000`-cycle RSS delta (**`-864 KiB`**)
- **Presented CoreGraphics FPS (`PINGNATIVE_PERF_FPS=1`)**: **`55.04 FPS`** (`20` frames in `363.38 ms`, **`0.96 ms` `avg_draw_ms`**; warm launch TTFF **`162.35 ms` mean** across 5 runs)
- **macOS Universal Binary / `.app` Bundle / `.dmg`**: **`3.13 MiB`** (`3,280,256 B`) / **`3.89 MiB`** (`4,082,567 B`) / **`2.13 MiB`** (`2,228,414 B`)

Full methodology and caveats: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

---

## Documentation

- [QUICKSTART.md](QUICKSTART.md) — Install, stage/pack, inspect, migrate, and build your first app
- [COMPATIBILITY.md](COMPATIBILITY.md) — Supported React/Next.js subset, callback props, `<Context.Provider>`, & `check`/`migrate` guide
- [docs/NATIVE_API_MATRIX.md](docs/NATIVE_API_MATRIX.md) — Cross-platform `native.*` hardware/OS module status (27 modules)
- [docs/COMPILER_SUPPORT.md](docs/COMPILER_SUPPORT.md) — TSX compiler pipeline (`PING-E*` & `PING-TS*`)
- [docs/RENDERER_ARCHITECTURE.md](docs/RENDERER_ARCHITECTURE.md) — Flexbox solver, bounded caches, SVG engine, and OS backends
- [docs/BENCHMARKS.md](docs/BENCHMARKS.md) — Reproducible compile, launch/TTFF/FPS, layout P50/P95/P99, synthetic stress & bundle benchmarks
- [docs/RELEASE_NOTES_v0.1.0-alpha.4.md](docs/RELEASE_NOTES_v0.1.0-alpha.4.md) — `v0.1.0-alpha.4` hardware SDK parity & verification release notes
- [SECURITY.md](SECURITY.md) — Vault isolation, log redaction, sandbox rules & checksum verification
- [CONTRIBUTING.md](CONTRIBUTING.md) — Workspace setup, tests, and architectural rules
- [CHANGELOG.md](CHANGELOG.md) & [LICENSE](LICENSE) (MIT)
