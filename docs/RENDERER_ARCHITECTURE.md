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
   - **iOS (`packages/ios/template/Sources/PingNativeKit/PingNativeView.swift`)**: `UIView` / `CoreGraphics` / `UIKit` rendering, `UIKeyInput` Telugu & emoji IME composition, `UIAccessibility`, safe-area insets, async `URLSession` & `Resources/public` image loading. Verified in iOS Simulator (`iPhone Duo`, `5/5` XCTests).
   - **Windows (`crates/pingnative-renderer/src/win32_preview.rs`, `win32_font.rs`)**: Win32 `HWND` windowing, double-buffered GDI / GDI+ & ClearType text rendering, `AddFontResourceExW` custom font loading, Per-Monitor DPI scaling, and `WM_CHAR` UTF-16 surrogate decoding. Verified via standalone EXE execution.
   - **macOS (`crates/pingnative-renderer/src/macos_host.m`, `macos_preview.rs`, `macos_font.rs`)**: AppKit `NSApplication`/`NSWindow`/`PingNativeMacView`, `CoreGraphics`, thread-safe `CoreText` (`CTFont`/`CTLine`) font measurement, Retina `backingScaleFactor`, `NSTextInputClient` Telugu & emoji IME composition, `NSAccessibility`, `NSImage` + async `NSURLSession` image cache, clean `windowWillClose:` teardown. Verified via standalone `.app` & `.dmg` execution.
   - **Linux (`crates/pingnative-renderer/src/linux_host.c`, `linux_preview.rs`, `linux_font.rs`)**: X11 (`libX11.so.6`) + headless Cairo offscreen fallback, `Cairo` (`libcairo.so.2`) + `PangoCairo` (`libpangocairo-1.0.so.0`) + `Fontconfig` (`libfontconfig.so.1`) custom font registration, `GdkPixbuf` (`libgdk_pixbuf-2.0.so.0`) PNG/JPEG/WebP image decoding, SVG vector primitives, HiDPI scaling (`GDK_SCALE`/`QT_SCALE_FACTOR`), AT-SPI accessible node tree extraction (`collect_atspi_tree`). Host graphics/AT-SPI logic tests pass on macOS; full Xvfb X11/Cairo execution runs on `ubuntu-latest` CI.

## Remaining Rendering Capabilities
- Native Wayland client protocol (`xdg_toplevel` / `wl_shm` + `libxkbcommon`) alongside existing X11 + Cairo/headless paths.
- Shared GPU compositor evaluation (Skia / Metal / Vulkan / Direct2D) for hardware-accelerated animations.
- Advanced CSS animations, box-shadow blur fidelity, and Windows `UIA` accessibility tree exposure.
