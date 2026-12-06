# PingNative Roadmap & Verification Ledger (`TASKS.md`)

> **Rule**: Never mark a task complete based on compilation alone. Every status distinguishes what executed locally on this host versus what targets other OS CI runners or external hardware/credentials.

---

## Verification Ledger (`v0.1.0-alpha.1` Developer Preview)

| Check / Target | Last Observed Result | Notes / Blockers |
| --- | --- | --- |
| `cargo fmt --all -- --check` | **Passed** (`0` exit code) | Verified across all workspace crates after final code edits. |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed** (`0` warnings) | Verified across all 6 Rust crates (`lib` + `bin` + `test` targets). |
| `cargo test --workspace` (macOS `arm64`) | **Passed (`69/69` active tests + `1/1` live TLS test)** | `18/18` `pingnative-cli` (incl. `scanner::tests`), `17/17` `pingnative-compiler`, `3/3` `pingnative-css`, `10/10` `pingnative-renderer`, `2/2` `pingnative-router`, `19/19` `pingnative-runtime` (incl. NIST CAVP SHA-256 & HTTP parser/redaction tests) + `1/1` `--ignored macos_live_https_urlsession_post` (`0.97s`). |
| `packages/*` (`0.1.0-alpha.1` NPM SDK) | **Passed (`11/11` built, `5/5` core, `2/2` compiler, `.tgz` E2E)** | Clean-workspace `.tgz` install via `create-pingnative-app` passed `pingnative info/doctor/routes/inspect/check`, `tsc --noEmit`, and `next build`. |
| `examples/my-app` Web (`tsc --noEmit` & `next build`) | **Passed (`0` errors, `9/9` routes)** | Verified Next.js `16.5.0` Turbopack production build; `pingnative check` reported `supported=6, requires-adapter=0, web-only=3, unsupported=0`. |
| **macOS Native** (`build macos --release --dmg`) | **Passed (`1,426,096` B `.app`, `1,449,771` B `.dmg`, smoke `1.16s`)** | Offline `env -i` launch exited `0` (`36.66 MiB` peak footprint); `pingnative bench` measured `5.022 ms` AOT compile & `34.577 ms` engine boot. Signing (`--sign`) / notarization (`--notarize`) require Apple credentials. |
| **iOS Simulator** (`xcodebuild test` on `iPhone Duo`) | **Passed (`5/5` `PingNativeIosTests` in `1.244s`)** | Rebuilt Device & Simulator targets + `PingNative.app` and passed all 5 XCTests (`iOS 27.1`). Physical iPhone & `.ipa` require device & `PINGNATIVE_IOS_TEAM_ID`. |
| **Android** (Preceding Android Host Report) | **Verified Debug/Release APK & `3/3` Instrumentation** | Reported `14/14` acceptance + `3/3` `PingNativeInstrumentedTest` on `emulator-5554` (`36ce7e5`). Multi-ABI `ubuntu-latest` CI build job configured in `.github/workflows/ci.yml`. |
| **Windows** (Preceding Windows Host Report) | **Verified `1.52 MiB` EXE (`56/56` at `4068f3a`)** | Win32 GDI/GDI+ & ClearType, DPAPI, WinHTTP TLS, `WM_CHAR` UTF-16. `windows-latest` CI job configured; MSI/MSIX, notifications, and UIA remain pending. |
| **Linux Native Host, Wayland & CI** | **Implemented + Portable Unit/E2E Tests Passing (`ubuntu-latest` CI required for ELF)** | Added native Wayland `wl_shm`/`xdg_toplevel`/`libxkbcommon`, X11 `Xutf8LookupString` IME, `pn_linux_atspi_register` D-Bus registration, strict `PINGNATIVE_HEADLESS=1` opt-in, and `linux_tls_and_secret_service_fail_closed_under_invalid_conditions`. Live remote GitHub API inspection returned HTTP `404` unauthenticated (private/inaccessible locally without a token). |

---

## Phase 6 Milestones (`PN-601` – `PN-608`)
- [x] `PN-601`: Inspected GitHub Actions run reachability honestly (`pingdart/PingNetive` API returned `404` unauthenticated; `gh` not installed) and updated `.github/workflows/ci.yml` (`pnpm -r --filter "./packages/*" build`, `pingnative doctor`, `pingnative check`, `dpkg-deb --info`).
- [x] `PN-602`: Implemented native Wayland client protocol (`pn_try_run_wayland` with `wl_shm`, `xdg_toplevel`, `libxkbcommon`), upgraded X11 IME (`XOpenIM`/`XCreateIC`/`Xutf8LookupString`), added AT-SPI D-Bus registration, and strictly gated headless fallback behind `PINGNATIVE_HEADLESS=1`.
- [x] `PN-603`: Verified SHA-256 against NIST CAVP vectors, added malformed/chunked HTTP & redaction tests, added Linux TLS & Secret Service fail-closed tests (`#[cfg(target_os = "linux")]`), and guarded demo token issuance behind `!os.isDebug`.
- [x] `PN-604`: Added `pingnative info`, `doctor`, `check`, `inspect`, `bench`, and `clean` subcommands plus automatic TS semantic pre-validation in `pingnative compile` / `build`.
- [x] `PN-605`: Built non-destructive Next.js AST compatibility scanner (`crates/pingnative-cli/src/scanner.rs`).
- [x] `PN-606`: Versioned all 11 workspace NPM packages to `0.1.0-alpha.1`, fixed CLI self-recursion bug & `create-pingnative-app` Tailwind v4 config, and verified isolated clean-workspace tarball installation + `next build`.
- [x] `PN-607`: Added reproducible `pingnative bench` command and `docs/BENCHMARKS.md` plus `v0.1.0-alpha.1` Developer Preview docs (`LICENSE`, `README.md`, `QUICKSTART.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, `SECURITY.md`, `COMPATIBILITY.md`, `docs/RELEASE_NOTES_v0.1.0-alpha.1.md`).
- [ ] `PN-608`: Post-alpha priorities: observe `ubuntu-latest` CI ELF & `weston`/`xvfb-run` execution directly on GitHub Actions, cache CoreText/Pango/GDI text metrics in `layout.rs` to cut `~31 ms` warm `relayout()` to sub-millisecond, complete dynamic `<Context.Provider value={...}>` subtree overrides, physical iPhone/Android hardware QA, Windows MSI/notifications/UIA, and public NPM / GitHub release publishing when authorized.
