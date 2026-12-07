# PingNative Renderer Architecture

## Rendering Pipeline (`crates/pingnative-renderer`)
1. **Virtual Tree (`RenderNode`)**: Generated from JSX/TSX by `pingnative-compiler`, carrying PingCSS utility styles, input metadata, `image_src`, `svg_markup`, accessible labels, and router navigation links.
2. **Layout Engine (`layout.rs`)**: Flexbox and Grid solver computing deterministic layout rects `(x, y, width, height)`, text wrapping, scroll clamping, and HiDPI scaling across mobile & desktop viewports.
3. **Draw Command List (`DrawCommand`)**:
   - Primitives: `FillRect`, `StrokeRect`, `DrawText`, `DrawImage`, `DrawSvg`, `PushClip`, `PopClip`.
   - SVG Engine (`svg.rs`): Parses `<svg>`, `<rect>`, `<circle>`, `<line>`, `<polyline>`/`<path>` attributes directly with zero SVG external runtime dependencies.
   - Input & Interaction: Grapheme-cluster (UAX #29) cursor/Backspace handling, click hit-testing, focus selection, and viewport scroll wheel/touch clamping.
4. **Platform Rendering Backends**:
   - **Android (`packages/android/template/.../PingNativeSurfaceView.kt`)**: JNI C ABI polling (`pingnative_render_commands`), Android `Canvas` / `Paint` vector & text rendering, custom OTF/TTF loading. Verified on Android emulator (`emulator-5554`).
   - **iOS (`packages/ios/template/Sources/PingNativeKit/PingNativeView.swift`)**: `UIView` / `CoreGraphics` / `UIKit` rendering, `UIKeyInput` Telugu & emoji IME composition, `UIAccessibility`, safe-area insets, async `URLSession` & `Resources/public` image loading, and `AVFoundation`/`CoreLocation`/`LocalAuthentication`/`CoreBluetooth`/`Contacts`/`UIDocumentPicker` bridges. Verified in iOS Simulator (`iPhone Duo`, `6/6` XCTests).
   - **Windows (`crates/pingnative-renderer/src/win32_preview.rs`, `win32_font.rs`)**: Win32 `HWND` windowing, double-buffered GDI / GDI+ & ClearType text rendering, `AddFontResourceExW` custom font loading, Per-Monitor DPI scaling, and `WM_CHAR` UTF-16 surrogate decoding. Verified via standalone EXE execution.
   - **macOS (`crates/pingnative-renderer/src/macos_host.m`, `macos_preview.rs`, `macos_font.rs`)**: AppKit `NSApplication`/`NSWindow`/`PingNativeMacView`, `CoreGraphics`, thread-safe bounded `CoreText` (`CTFont`/`NSFont` `256`-entry cap + `NSCache` `countLimit=128`) with scale & font invalidation (`clear_layout_caches`), opt-in `PINGNATIVE_PERF_LOG=1` first-frame presentation instrumentation (`ttff_ms` / `first_draw_ms`), `NSTextInputClient` Telugu & emoji IME, `NSAccessibility`, and `macos_services.m` (`AVFoundation`, `CoreLocation`, `LocalAuthentication`, `CoreBluetooth`, `Contacts`, `AppKit` pickers/share). Verified via standalone `.app` & `.dmg` execution.
   - **Linux (`crates/pingnative-renderer/src/linux_host.c`, `linux_preview.rs`, `linux_font.rs`)**: Native Wayland (`libwayland-client.so.0` + `xdg_wm_base` + `xdg_toplevel` + `wl_shm` + `libxkbcommon.so.0` keyboard/pointer input) and X11 (`libX11.so.6` with `XOpenIM`/`XCreateIC`/`Xutf8LookupString` UTF-8 IME + immediate post-map draw), `Cairo` (`libcairo.so.2`) + `PangoCairo` (`libpangocairo-1.0.so.0`) + `Fontconfig` (`libfontconfig.so.1`) custom font registration, `GdkPixbuf` (`libgdk_pixbuf-2.0.so.0`) PNG/JPEG/WebP image decoding, SVG vector primitives, HiDPI scaling (`GDK_SCALE`/`QT_SCALE_FACTOR`), AT-SPI (`collect_atspi_tree` + `pn_linux_atspi_register` D-Bus registration). Offscreen headless mode is strictly gated behind explicit `PINGNATIVE_HEADLESS=1` so GUI verification fails closed without a live display server. Host graphics/AT-SPI logic tests pass on macOS; full Wayland/Xvfb X11 execution runs on `ubuntu-latest` CI.

## Remaining Rendering Capabilities
- Automated live Wayland compositor (`weston --headless` / `ubuntu-latest`) runtime verification beyond local host protocol binding.
- Shared GPU compositor evaluation (Skia / Metal / Vulkan / Direct2D) for hardware-accelerated animations.
- Advanced CSS animations, box-shadow blur fidelity, and Windows `UIA` accessibility tree exposure.
