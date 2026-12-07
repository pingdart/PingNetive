# PingNative `v0.1.0-alpha.1` — Developer Preview Release Notes

**PingNative `v0.1.0-alpha.1`** is the initial Developer Preview of PingNative's zero-WebView, zero-JS-engine-overhead **React / Next.js TypeScript -> Rust AOT -> Native UI** toolchain alongside standard Next.js Web rendering.

## Highlights

- **Six Target Platforms Implemented**: Android (Kotlin Canvas/JNI + KeyStore), iOS (UIKit/CoreGraphics + Keychain), Windows (Win32 GDI/GDI+ + ClearType + DPAPI + WinHTTP), macOS (AppKit/CoreText/CoreGraphics + Keychain SHA-256 + `NSURLSession`), Linux (native Wayland `wl_shm`/`xdg-shell` + X11 XIM UTF-8 + Cairo/Pango/GdkPixbuf + `libsecret-1` + OpenSSL strict TLS), and Web (Next.js `16.5.0` SSR/SEO).
- **Zero WebView / Embedded JS VM on Native Targets**: Standalone executables (`1.36 MiB` macOS `arm64` binary, `1.52 MiB` Windows EXE) execute compiled Rust state/layout/rendering trees directly.
- **Developer CLI & Next.js Scanner**: New `pingnative info`, `doctor`, `check`, `inspect`, `bench`, and `clean` commands inspect existing Next.js apps without modifying source files and automatically run TypeScript semantic pre-checks during native builds.
- **Clean-Workspace Tarball Packaging Verified for Web & CLI (`0.1.0-alpha.1`)**: All 11 workspace NPM packages (`@pingnative/{core,next,compiler,cli,css,router,runtime,renderer,android,ios}` + `create-pingnative-app`) pack cleanly and pass `typecheck`, `inspect`, `check`, and `next build` in an isolated workspace. *(Note: standalone native desktop/mobile builds outside the source checkout via NPM tarballs require bundled crate & CLI binary distribution, addressed in `v0.1.0-alpha.2`.)*

## Explicit Limitations & Verification Boundaries

- **Developer Preview Stability**: APIs, AOT diagnostics, and layout internals are pre-1.0. Full React DOM / Next.js parity is **not claimed**.
- **Linux Host Testing**: On macOS (`arm64`) development hosts, Linux ELF execution tests (`linux_tls_and_secret_service_fail_closed_under_invalid_conditions` and `xvfb-run` native smoke runs) cannot execute locally and are wired into GitHub Actions `ubuntu-latest` CI. Note that remote GitHub API inspection for `pingdart/PingNetive` returned HTTP `404` without repository authentication, so live CI workflow status must be verified directly in GitHub Actions with repository access.
- **Warm Layout Optimization Remaining**: Current `relayout()` frames measure `~31 ms` mean on `examples/my-app` due to uncached per-node text measurements; text-metrics caching is scheduled post-alpha.
- **Unsigned Previews & Physical Hardware**: Developer ID notarization, Play Store keystores, iOS `.ipa` provisioning, Windows notifications/UIA/MSI, and physical phone verification remain external-credential / future milestones.

See [QUICKSTART.md](../QUICKSTART.md), [COMPATIBILITY.md](../COMPATIBILITY.md), [docs/BENCHMARKS.md](BENCHMARKS.md), and [TASKS.md](../TASKS.md).
