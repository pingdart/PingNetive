# PingNative (`v0.1.0-alpha.1` Developer Preview)

**Compile the supported React / Next.js TypeScript subset directly into standalone native desktop & mobile binaries — zero WebView, zero embedded V8/Hermes/Node VM — while keeping standard Next.js for Web.**

---

## Architecture Overview

```text
React + Next.js App Router (TS / TSX) + @pingnative/core (`native.*`)
   ├──► Web Target     ──► Next.js 16.5 + React DOM + SSR / SEO + /api/* routes
   └──► Native Targets ──► pingnative-compiler (TS pre-check ─► TSX ─► IR ─► Rust AOT ─► LLVM)
                             ├── Android : JNI C ABI + Canvas/Paint + AndroidKeyStore (APK/AAB)
                             ├── iOS     : Swift/UIKit + CoreGraphics + Keychain (.app/.ipa)
                             ├── macOS   : AppKit + CoreGraphics/CoreText + Keychain (.app/.dmg)
                             ├── Windows : Win32/GDI+/ClearType + DPAPI + WinHTTP (.exe)
                             └── Linux   : Wayland (wl_shm/xdg-shell) & X11 + Cairo/Pango + Secret Service (.deb/.rpm/AppDir)
```

---

## Platform Status Summary

| Platform | Verification Level (`v0.1.0-alpha.1`) | Notes |
| :--- | :--- | :--- |
| **Web (Next.js 16.5)** | **Build & Test Verified** | `@pingnative/core`, `@pingnative/compiler`, `tsc --noEmit`, `next build`, and packed-tarball clean smoke install verified. |
| **macOS (`arm64` / Universal)** | **Standalone Verified** | `1.36 MiB` (`1,426,096 B`) binary + `1.38 MiB` `.dmg`, SHA-256 Keychain vault, live `NSURLSession` TLS POST, offline `env -i` launch. |
| **iOS (Xcode / Simulator)** | **Simulator Verified (`5/5` XCTests)** | `PingNativeTests` XCTest suite passing on `iPhone Duo` (`iOS 27.1`); physical device & `.ipa` require Apple Team ID. |
| **Android (Multi-ABI)** | **Emulator Verified (Prior Report)** | Standalone `4.92 MiB` APK / `4.84 MiB` AAB (`arm64-v8a`, `x86_64`) verified in preceding emulator run (`36ce7e5`). |
| **Windows (Win32 x64)** | **Standalone Verified (Prior Report)** | Standalone `1.52 MiB` EXE, Win32 GDI+/ClearType, DPAPI, WinHTTP TLS (`4068f3a`). |
| **Linux (Wayland & X11)** | **Implemented + Portable Unit/E2E Verified; ELF Runs on `ubuntu-latest` CI** | Native Wayland `wl_shm`/`xdg_toplevel` + X11 XIM UTF-8 + AT-SPI + `.deb`/`.rpm`/`AppDir`. ELF binaries cannot execute locally on macOS. |

---

## Developer CLI (`pingnative`)

| Command | Purpose |
| :--- | :--- |
| `pingnative info` | Display CLI version, host platform/arch, and native binary path |
| `pingnative doctor` | Audit Rust toolchains, targets, Xcode/Android SDKs, and Linux GUI shared libs |
| `pingnative routes --app <dir>` | List discovered Next.js App Router pages and layouts |
| `pingnative check --app <dir> [--json]` | Run TypeScript semantic check + AOT compatibility scan (non-destructive) |
| `pingnative inspect --app <dir> [--json]` | Detailed classification (`supported`, `requires-adapter`, `web-only`, `unsupported`) |
| `pingnative bench --app <dir>` | Measure AOT compile latency, engine boot, warm re-layout frame times, and artifact sizes |
| `pingnative clean --app <dir>` | Remove `.pingnative` build artifacts |
| `pingnative compile --app <dir>` | Run TS semantic pre-check + compile TSX routes into native Rust AOT crate |
| `pingnative build <target> --app <dir>` | Build standalone native `.app`/`.dmg`, `.exe`, `.deb`/`.rpm`, `.apk`/`.aab`, Xcode project, or Next.js web bundle |

---

## Measured Numbers (`examples/my-app` on macOS `arm64`, Release)

- **AOT Route Scan + TSX-to-IR (5 routes)**: **`5.022 ms`**
- **Engine Boot + Initial Frame (`PingEngine::new`)**: **`34.577 ms`**
- **Standalone `PingNative.app` Launch + First Frame (`env -i`)**: **`1.16 s`** wall time, **`36.66 MiB`** peak footprint
- **macOS `arm64` Binary / DMG**: **`1.36 MiB`** / **`1.38 MiB`**

Full numbers and methodology: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

---

## Documentation

- [QUICKSTART.md](QUICKSTART.md) — Install, inspect, and build your first app
- [COMPATIBILITY.md](COMPATIBILITY.md) — Supported React/Next.js subset & `check`/`inspect` scanner guide
- [docs/NATIVE_API_MATRIX.md](docs/NATIVE_API_MATRIX.md) — Cross-platform `native.*` hardware/OS module status
- [docs/COMPILER_SUPPORT.md](docs/COMPILER_SUPPORT.md) — TSX compiler diagnostics (`PING-E*` & `PING-TS*`)
- [docs/RENDERER_ARCHITECTURE.md](docs/RENDERER_ARCHITECTURE.md) — Flexbox solver, SVG engine, and native OS backends
- [docs/BENCHMARKS.md](docs/BENCHMARKS.md) — Reproducible latency, memory, and artifact size benchmarks
- [docs/RELEASE_NOTES_v0.1.0-alpha.1.md](docs/RELEASE_NOTES_v0.1.0-alpha.1.md) — `v0.1.0-alpha.1` Developer Preview scope & known gaps
- [SECURITY.md](SECURITY.md) — Vault isolation, log redaction, sandbox rules & reporting
- [CONTRIBUTING.md](CONTRIBUTING.md) — Workspace setup, tests, and architectural rules
- [CHANGELOG.md](CHANGELOG.md) & [LICENSE](LICENSE) (MIT)
