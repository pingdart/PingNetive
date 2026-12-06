# PingNative Stabilization & Production Roadmap (`TASKS.md`)

> **Rule**: Never mark a task complete based on compilation alone. Every status distinguishes what executed locally on this host versus what targets other OS CI runners or external hardware/credentials.

---

## Verification Ledger (Current State)

| Check / Target | Last Observed Result | Notes / Blockers |
| --- | --- | --- |
| `cargo fmt --all -- --check` | **Passed** (`0` exit code) | Verified across all workspace crates after final code edits. |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed** (`0` warnings) | Verified across all 6 Rust crates (`lib` + `bin` + `test` targets) + `-Wall -Wextra -Werror` Objective-C sources. |
| `cargo test --workspace` (macOS `arm64`) | **Passed (`67/67` active tests + `1/1` live TLS test)** | `17/17` `pingnative-cli` (incl. `linux_pkg` & `linux_crm_*` E2E), `17/17` `pingnative-compiler` (incl. 6-target React Context parity), `3/3` `pingnative-css`, `10/10` `pingnative-renderer` (incl. `linux_preview` AT-SPI & HiDPI), `2/2` `pingnative-router`, `18/18` `pingnative-runtime` (incl. `security::tests::*`, `linux_sysfs_*`) + `1/1` `--ignored macos_live_https_urlsession_post` (`1.29s`). |
| `@pingnative/core` & `@pingnative/compiler` | **Passed (`5/5` core + `2/2` compiler)** | `tsc` build + Node ESM tests; TypeScript API (`ts.createProgram`) validates `examples/my-app` with `0` errors. |
| `examples/my-app` Web (`tsc --noEmit` & `next build`) | **Passed (`0` errors, `9/9` routes)** | Verified Next.js `16.5.0` Turbopack production build for all routes & API endpoints. |
| **macOS Native** (`build macos --release`) | **Passed (`1,425,856` B `arm64` `.app` + offline smoke `0`)** | SHA-256 + `CFBundleIdentifier` Keychain vault, `ThisDeviceOnly` + optional `kSecAttrAccessGroup`, token redaction, AppKit/CoreText/CoreGraphics, and standalone `env -i HOME=...` launch verified. Signing (`--sign`) / notarization (`--notarize`) require external credentials. |
| **iOS Simulator** (`xcodebuild test` on `iPhone Duo`) | **Passed (`5/5` `PingNativeIosTests` in `1.847s`)** | Rebuilt universal Simulator staticlibs + `PingNative.app` after Swift Keychain hardening and passed all 5 XCTests. Physical iPhone & `.ipa` require device & `PINGNATIVE_IOS_TEAM_ID`. |
| **Android** (Preceding Windows/Android Host Reports) | **Verified Debug/Release APK & `3/3` Instrumentation** | Reported `14/14` acceptance + `3/3` `PingNativeInstrumentedTest` on `emulator-5554` (`36ce7e5`). Multi-ABI `ubuntu-latest` CI build job configured in `.github/workflows/ci.yml`. |
| **Windows** (Preceding Windows Host Report) | **Verified `1.52 MiB` EXE (`56/56` at `4068f3a`)** | Win32 GDI/GDI+ & ClearType, DPAPI, WinHTTP TLS, `WM_CHAR` UTF-16. `windows-latest` CI job configured; MSI/MSIX, notifications, and UIA remain pending. |
| **Linux Native Host, Runtime & Packaging** | **Implemented + Portable Unit/E2E Tests Passing (`ubuntu-latest` CI required for ELF)** | Implemented `linux_host.c` (X11/Cairo/Pango/Fontconfig/GdkPixbuf + headless fallback), `linux_services.c` (Secret Service `libsecret-1`, OpenSSL strict CA/SAN TLS, D-Bus notifications), sysfs telemetry, `linux_pkg.rs` (`.deb`, `AppDir`/`appimagetool`, `rpmbuild` `.rpm`), and `build/dev linux`. ELF compile + `xvfb-run` execution target `ubuntu-latest` CI because current machine is macOS. |

---

## Phase 5 Milestones (`PN-501` – `PN-508`)
- [x] `PN-501`: Hardened Apple Keychain & runtime security (`crates/pingnative-runtime/src/security.rs` NIST SHA-256 + bundle-scoped vault IDs, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, optional `kSecAttrAccessGroup`, `redact_sensitive_for_log`).
- [x] `PN-502`: Implemented Linux native services (`linux_services.c` + `pub mod linux` in `native.rs`: Secret Service, OpenSSL strict TLS, D-Bus notifications, clipboard, dialogs/filePicker, sysfs/procfs telemetry & honest capabilities).
- [x] `PN-503`: Implemented Linux native renderer (`linux_host.c`, `linux_preview.rs`, `linux_font.rs` with X11/Cairo/Pango/Fontconfig/GdkPixbuf, SVG, HiDPI, Telugu/emoji grapheme input, AT-SPI `collect_atspi_tree`, and headless offscreen fallback).
- [x] `PN-504`: Added Linux CLI commands (`dev linux`, `build linux --release --deb --appimage --rpm --arch x86_64|arm64`) and pure-Rust `.deb` / `AppDir` / `.rpm` packagers (`linux_pkg.rs`, `codegen.rs`).
- [x] `PN-505`: Added official TypeScript Compiler API semantic validation & AST compatibility checks in `@pingnative/compiler` plus 6-target React Context/hooks parity tests.
- [x] `PN-506`: Audited all 6 `docs/*.md` files against actual Rust/TS source and added `pingnative docs-matrix` generator.
- [x] `PN-507`: Expanded `.github/workflows/ci.yml` to build & test Linux (`ubuntu-latest` + `xvfb-run` + `.deb`/`.rpm`), macOS & iOS Simulator (`macos-latest`), Windows (`windows-latest`), Web Next.js, and Android multi-ABI.
- [ ] `PN-508`: Observe live `ubuntu-latest` GitHub Actions pass on native Linux ELF + `xvfb-run` smoke launch, complete native Wayland client protocol beyond X11/headless, physical mobile hardware verification, and signed release artifacts (`--sign`/`--notarize`/`--ipa`/Play keystore).
