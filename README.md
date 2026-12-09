# PingNative (`v0.1.0-alpha.5` Developer Preview)

**Compile the supported React / Next.js TypeScript subset directly into standalone native desktop & mobile binaries — zero WebView, zero embedded V8/Hermes/Node VM — while keeping standard Next.js for Web.**

---

## Architecture Overview

```text
React + Next.js App Router (TS / TSX) + @pingnative/core (`native.*`, `VirtualList`/`VirtualGrid`/`SectionList`)
   ├──► Web Target     ──► Next.js 16.5 + React DOM + SSR / SEO + /api/* routes
   └──► Native Targets ──► pingnative-compiler (Mandatory TS pre-check ─► TSX ─► IR ─► Rust AOT ─► LLVM)
                             ├── Android : JNI C ABI + Canvas/Paint + AccessibilityNodeProvider + AndroidKeyStore (APK/AAB)
                             ├── iOS     : Swift/UIKit + CoreGraphics + UIAccessibility + Keychain (.app/.ipa)
                             ├── macOS   : AppKit + CoreGraphics/CoreText + NSAccessibility + Keychain (.app/.dmg)
                             ├── Windows : Win32/GDI+/ClearType + UIA + DPAPI + WinHTTP (.exe)
                             └── Linux   : Wayland & X11 + Cairo/Pango + AT-SPI + Secret Service (.deb/.rpm/AppDir)
```

---

## Platform Status Summary (`0.1.0-alpha.5`)

| Platform | Verification Level (`0.1.0-alpha.5`) | Notes |
| :--- | :--- | :--- |
| **Web (Next.js 16.5)** | **Build & Test Verified** | `@pingnative/core` (`8/8` incl. `VirtualList`/`VirtualGrid`/`SectionList`), `@pingnative/compiler` (`2/2`), `tsc --noEmit`, `next build` (`13/13` routes), and outside-repo `.tgz` Web build (`6/6` incl. `/virtual`) verified. |
| **macOS (Universal `arm64` + `x86_64`)** | **Phase 13.8 Audited (`128` passed, `0` failed, `2` ignored Rust tests)** | Phase 13.8 verified on `darwin-arm64`: CSSOM `CSSStyleSheet`/cascade/variables/pseudo-classes + `@emotion/styled` template lowering, W3C 3-phase DOM events, **`3/3` core parity**, **`9/9` UI libraries compiled & mounted (`7/9` interactive passed, `2/9` partial)**, 2,000-cycle DOM/CSS/closure GC stress, `11/11` TS builds, and zero-WebView/zero-JS-engine `otool -L` audit. |
| **iOS (Xcode / Simulator)** | **Simulator & External-`.tgz` Verified (`7/7` XCTests)** | `PingNativeIosTests` passing **`7/7` (`0` skipped) in `2.408s`** on `iPhone Duo` (`iOS 27.1`), including live HTTPS POST, WAV `AVAudioPlayer` lifecycle, and `testMediaLockReentrancyRegression` + `UIAccessibilityElement`; external `.tgz` `xcodebuild` Simulator & Device build passed. |
| **Android (Multi-ABI)** | **Phase 10 Accessibility JNI + External Sync Implemented; Prior Emulator Verified (`36ce7e5`)** | Added `nativeAccessibilityJson` + `AccessibilityNodeProvider` (`PingNativeSurfaceView.kt`) alongside Phase 9 hardware SDK (`PingNativeNativeFeatures.kt`); external `.tgz` template sync verified (`ubuntu-latest` CI configured for Gradle/instrumentation). |
| **Windows (Win32 x64)** | **Verified (`07d8136` / `101/101` Rust tests)** | Direct2D/DirectWrite + UIA + DPAPI + `BCryptGenRandom` CSPRNG; Phase 13.2 parallel workspace tests **101/101** passed (`clippy` 0 warnings); release EXE `2,903,552 B` (`dumpbin /DEPENDENTS` clean, 0 JS engines). |
| **Linux (Wayland & X11)** | **Verified on WSL2 Ubuntu 24.04 (`96/96` Rust tests)** | Cairo/Pango/AT-SPI + Secret Service (`PnSecretSchema` fixed) + OpenSSL TLS (`pn_linux_tls_*`); parallel tests **96/96** under `dbus-run-session`; ELF `20,624,232 B` (default build, `ldd` clean, `xvfb-run` smoke exit 0). |

---

## Developer CLI (`pingnative`)

| Command | Purpose |
| :--- | :--- |
| `pingnative info` | Display CLI version (`0.1.0-alpha.5`), host platform/arch, and toolchain summary |
| `pingnative doctor` | Audit Rust toolchains, targets, Xcode/Android SDKs, and Linux GUI shared libs |
| `pingnative routes --app <dir>` | List discovered Next.js App Router pages and nested layouts |
| `pingnative check --app <dir> [--json] [--skip-typecheck]` | Run mandatory TS semantic check + AOT compatibility scan (non-destructive) |
| `pingnative inspect --app <dir> [--json]` | Detailed classification (`supported`, `requires-adapter`, `web-only`, `unsupported`) |
| `pingnative migrate --app <dir> [--dry-run] [--apply --yes] [--revert [--force]]` | Atomic SHA-256 Next.js migration advisor with backup conflict guard (`.pingnative/migrate-backup/`) |
| `pingnative bench --app <dir> [--json] [--with-aot-build] [--sustained --sustained-secs <n>]` | Measure TSX->IR, codegen, full AOT build, layout P50/P95/P99, `VirtualList` `500..100K`, `VirtualGrid` `50K`, and sustained multi-workload FPS |
| `pingnative deps <check\|list\|inspect\|report> --app <dir>` | Audit standard `node_modules` NPM compatibility, lockfiles, native adapters, and AOT status |
| `pingnative clean --app <dir>` | Remove `.pingnative` build artifacts |
| `pingnative compile --app <dir>` | Run TS semantic pre-check + compile TSX routes into native Rust AOT crate |
| `pingnative build <target> --app <dir>` | Build standalone native `.app`/`.dmg`, `.exe`, `.deb`/`.rpm`, `.apk`/`.aab`, Xcode project, or Next.js web bundle |

---

## Measured Numbers (`examples/my-app` on macOS `arm64`, Release `0.1.0-alpha.5`)

- **TSX-to-IR Lowering / Rust Codegen / Full AOT Build**: **`23.601 ms`** / **`1.132 ms`** / **`8,288.511 ms` (`8.29 s`)** (`5` routes, `31,765 B` TSX -> `158,237 B` Rust IR)
- **Warm Frame (`100x` state/resize -> layout -> drawlist)**: **`0.441 ms` mean / `0.369 ms` P95** *(vs `31.68 ms` alpha.1 relayout baseline)*
- **Warm `compute_layout` (`100x`) vs Identical Uncached Baseline**: **`0.242 ms` mean** vs **`0.656 ms`** (`identicalUncachedUs` — **2.71×** cache delta)
- **Virtualized List & Grid Scaling (`PingEngine`)**:
  - `VirtualList` `500` / `5,000` / `50,000` / `100,000` items: **`0.418 ms`** / **`0.373 ms`** / **`0.387 ms`** / **`0.367 ms`** warm mean (`~353×` speedup on `5,000` items vs `131.518 ms` flat non-virtualized list)
  - `VirtualGrid` `50,000` tiles: **`1.799 ms`** warm mean (`1.940 ms` P95)
- **Sustained `60s` Telemetry (`PINGNATIVE_PERF_FPS=1` & `--sustained --sustained-secs 60`)**:
  - **Live Cocoa / CoreGraphics Window (`60.004 s`)**: **`59.70 FPS`** (`3,582` presented frames, `avg_draw_ms=0.62`, `p95_draw_ms=2.40`, `8` dropped, `max_rss_kib=108000`)
  - **6-Workload CLI Sustained (`60s` each)**: `50.89–51.97 FPS`, `111.7 us` (`large_list_scroll`, `0` dropped) to `1,996.4 us` (`text_editing`, `5` dropped)
- **macOS Universal Binary / `.app` Bundle / `.dmg`**: **`3.36 MiB`** (`3,519,760 B`) / **`4.12 MiB`** (`4,322,071 B`) / **`2.24 MiB`** (`2,344,144 B`)

Full methodology and caveats: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

---

## Documentation

- [QUICKSTART.md](QUICKSTART.md) — Install, stage/pack, inspect, migrate, and build your first app
- [COMPATIBILITY.md](COMPATIBILITY.md) — Supported React/Next.js subset, `<VirtualList>`/`<VirtualGrid>`/`<SectionList>`, callback props, `<Context.Provider>`, & `check`/`migrate` guide
- [docs/NATIVE_API_MATRIX.md](docs/NATIVE_API_MATRIX.md) — Cross-platform `native.*` hardware/OS module status (27 modules)
- [docs/COMPILER_SUPPORT.md](docs/COMPILER_SUPPORT.md) — TSX compiler pipeline (`PING-E*` & `PING-TS*`)
- [docs/RENDERER_ARCHITECTURE.md](docs/RENDERER_ARCHITECTURE.md) — Flexbox solver, bounded caches, virtualization, SVG engine, and OS backends
- [docs/BENCHMARKS.md](docs/BENCHMARKS.md) — Reproducible compile, launch/TTFF/FPS, layout P50/P95/P99, `VirtualList`/`VirtualGrid` scaling, `60s` sustained & bundle benchmarks
- [docs/RELEASE_NOTES_v0.1.0-alpha.5.md](docs/RELEASE_NOTES_v0.1.0-alpha.5.md) — `v0.1.0-alpha.5` virtualized rendering, `60s` FPS & 6-platform verification release notes
- [docs/DEPENDENCY_ARCHITECTURE.md](docs/DEPENDENCY_ARCHITECTURE.md) — Phase 13.2 Standard NPM Dependency Compatibility Engine (`PingResolver`, `PingAOT` via `js_aot.rs`, `PingBridge`, `PingDOM`/`PingNode`)
- [docs/PHASE_13_8_REPORT.md](docs/PHASE_13_8_REPORT.md) — Phase 13.8 CSS-in-JS, W3C DOM events, 9-package UI behavioral parity (`9/9` compiled & mounted, `7/9` interactive), and closure GC memory report
- [docs/NPM_COMPATIBILITY.md](docs/NPM_COMPATIBILITY.md) — Supported standard NPM packages (`axios`, `zod`, `zustand`, `lodash`, `react-icons`/`lucide-react`, `react-hook-form`, `framer-motion`, `socket.io-client`, `firebase`, `razorpay`, direct JS/TS AOT)
- [docs/PHASE_13_4_BASELINE_REPORT.md](docs/PHASE_13_4_BASELINE_REPORT.md) — Phase 13.4 100-package unmodified baseline pilot, 120-package report, failure clusters & Phase 13.5 plan
- [docs/NATIVE_ADAPTERS.md](docs/NATIVE_ADAPTERS.md) — Adapter implementations, pure-Rust RFC-6455 / Engine.IO v4 `SocketIoClient`, OS CSPRNG, and `PING-E1306` secret guards
- [docs/JAVASCRIPT_SUPPORT.md](docs/JAVASCRIPT_SUPPORT.md) — Direct ESM/CJS/TS package AOT compilation (`js_aot.rs`) and `RegExp`/built-ins
- [docs/DEPENDENCY_TASKS.md](docs/DEPENDENCY_TASKS.md) & [docs/PingNative_MASTER_STATUS_AND_ROADMAP.md](docs/PingNative_MASTER_STATUS_AND_ROADMAP.md) — Phase 13.2 tracker & master roadmap
- [SECURITY.md](SECURITY.md) — Vault isolation, log redaction, sandbox rules & checksum verification
- [CONTRIBUTING.md](CONTRIBUTING.md) — Workspace setup, tests, and architectural rules
- [CHANGELOG.md](CHANGELOG.md) & [LICENSE](LICENSE) (MIT)
