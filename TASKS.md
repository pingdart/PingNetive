# PingNative Roadmap & Verification Ledger (`TASKS.md`)

> **Rule**: Never mark a task complete based on compilation alone. Every status distinguishes what executed locally on this host versus what targets other OS CI runners or external hardware/credentials.

---

## Verification Ledger (`v0.1.0-alpha.2` Developer Preview)

| Check / Target | Last Observed Result | Notes / Blockers |
| --- | --- | --- |
| `cargo fmt --all -- --check` | **Passed** (`0` exit code) | Verified across all workspace crates after final code edits. |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed** (`0` warnings) | Verified across all 6 Rust crates (`lib` + `bin` + `test` targets). |
| `cargo test --workspace` (macOS `arm64`) | **Passed (`73/73` active tests + `1/1` live TLS test)** | `19/19` `pingnative-cli` (incl. `scanner` & `migration_assistant`), `18/18` `pingnative-compiler` (incl. 6-target dynamic `<Context.Provider>` & keyed items), `3/3` `pingnative-css`, `11/11` `pingnative-renderer` (incl. `incremental_layout` cache/scale test), `2/2` `pingnative-router`, `20/20` `pingnative-runtime` (incl. `state_store_batching`, NIST CAVP SHA-256, HTTP parser/redaction) + `1/1` `--ignored macos_live_https_urlsession_post` (`0.87s`). |
| `packages/*` (`0.1.0-alpha.2` NPM SDK) | **Passed (`11/11` built, `5/5` core, `2/2` compiler, standalone outside-repo `.tgz` native builds)** | Tested in `/tmp/pn_independent/test-app` (`PINGNATIVE_IGNORE_REPO_CARGO_DIR=1`, SHA-256 verified bundled CLI + staged `sdk-crates`): passed `pingnative info/doctor/check/migrate`, standalone `build macos` (`968,352 B` + smoke exit `0`), `build ios` (`** BUILD SUCCEEDED **`), `next build` (`5/5`), and Android host template sync. |
| `examples/my-app` Web (`tsc --noEmit` & `next build`) | **Passed (`0` errors, `9/9` routes)** | Next.js `16.5.0` Turbopack build + frontend Razorpay checkout modal (`razorpay@^2.9.8`, zero `/api/` dependency in `app/page.tsx`). |
| **macOS Native** (`build macos --release --dmg`) | **Passed (`1,504,576` B exe, `2,306,214` B bundle, `1,477,935` B DMG)** | Offline `env -i` launch exited `0` in `1.47 s` (`37.13 MiB` peak footprint); `pingnative bench` measured **`0.434 ms` warm frame** / **`0.224 ms` warm layout** (**141.7× faster** than `31.68 ms` baseline). |
| **iOS Simulator** (`xcodebuild test` on `iPhone Duo`) | **Passed (`5/5` `PingNativeIosTests` in `0.851s`)** | Rebuilt Device & Simulator targets + `PingNative.app` and passed all 5 XCTests (`iOS 27.1`). Physical iPhone & `.ipa` require device & `PINGNATIVE_IOS_TEAM_ID`. |
| **Android** (Preceding Android Host Report) | **Prior Emulator Verified (`14/14` + `3/3` instrumentation at `36ce7e5`); External `.tgz` Sync Verified** | Multi-ABI (`arm64-v8a`, `x86_64`, `armeabi-v7a`) APK/AAB verified previously; Android SDK/NDK missing on local macOS host (`ubuntu-latest` CI configured). |
| **Windows** (Preceding Windows Host Report) | **Prior Host Verified `1.52 MiB` EXE (`56/56` at `4068f3a`)** | Win32 GDI/GDI+ & ClearType, DPAPI, WinHTTP TLS, `WM_CHAR` UTF-16. Latest-commit `windows-latest` CI run, MSI/MSIX, notifications, and UIA remain pending. |
| **Linux Native Host, Wayland & CI** | **Implemented + Portable Tests Passing (`ubuntu-latest` CI Pending for ELF)** | Native Wayland `wl_shm`/`xdg_toplevel`/`libxkbcommon`, X11 `Xutf8LookupString`, `pn_linux_atspi_register`, strict `PINGNATIVE_HEADLESS=1` opt-in. Local host lacks `docker`/`podman`/`lima`/`gh`; ELF execution + `xvfb-run` + `weston` run on `ubuntu-latest` CI. |

---

## Phase 7 Milestones (`P0-001` – `P1-003`)
- [x] `P0-001`: Eliminated `31.68 ms` warm layout bottleneck -> **`0.224 ms` warm `compute_layout` mean / `0.434 ms` warm `state->frame` mean** via bounded text/wrap caches (`layout.rs`), thread-safe CoreText `CTFontRef`/`NSFont` cache (`macos_host.m`), intrinsic memoization, `LayoutFrameCache` dirty-subtree reuse, display-list skipping, and `StateStore` batching.
- [x] `P0-002`: Expanded `pingnative bench` (`--json`, `--with-aot-build`) separating TSX->IR (`35.194 ms`), Rust codegen (`2.362 ms`), complete cargo release build (`5.38 s`), warm frame/layout P50/P95/P99, cache hit/miss telemetry, and bundle sizes (`docs/BENCHMARKS.md`).
- [ ] `P0-003`: Observe live Ubuntu ELF, `weston --headless` Wayland, `xvfb-run` X11, live Secret Service keyring daemon, OpenSSL TLS, and AT-SPI checks on `ubuntu-latest` GitHub Actions CI (local host has no Docker/Lima/gh).
- [x] `P0-004`: Implemented standalone NPM native SDK distribution (`scripts/stage-npm-native-sdk.mjs`, SHA-256 checksum verification in `@pingnative/cli`, `.pingnative/sdk-crates`, empty iOS `Resources/Fonts` & `Resources/public` directory creation) and verified outside-repo macOS, iOS Simulator, Android project sync, and Web builds from packed `0.1.0-alpha.2` `.tgz` tarballs.
- [ ] `P0-005`: Confirm six-platform GitHub Actions workflow execution (`7e5be42` successor) across Linux, macOS/iOS, Windows, and Android runners once authenticated on GitHub Actions.
- [x] `P1-001`: Added `pingnative migrate --app <path> [--dry-run] [--apply --yes] [--json]` Next.js migration advisor (`crates/pingnative-cli/src/scanner.rs`).
- [x] `P1-002`: Added reactive dynamic `<Context.Provider value={...}>` + nested Provider scoping + same-module component extraction + `StateStore` batching + keyed list test parity across all 6 targets (`18/18` compiler tests).
- [x] `P1-003`: Audited production `!os.isDebug` auth, SHA-256 package binary integrity checks, fail-closed storage & symlink guards, zero release hot-reload polling (`desktop_main_rs`), and synchronized all documentation cleanly to `0.1.0-alpha.2`.
