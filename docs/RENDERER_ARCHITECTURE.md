# PingNative Renderer Architecture

## Rendering Pipeline (`crates/pingnative-renderer`)
1. **Virtual Tree (`RenderNode`)**: Produced by AOT Rust components generated from JSX/TSX (`crates/pingnative-compiler/src/codegen.rs`), holding PingCSS utility properties, accessible text, input metadata, `src`/`viewBox` asset fields, and route links.
2. **Layout Engine (`layout.rs`)**: Flexbox and Grid solver computing deterministic bounding boxes `(x, y, w, h)` across viewports, scrolling offsets, and Retina/HiDPI display scales.
3. **Draw Command List (`DrawCommand`)**:
   - Vector & UI primitives: `FillRect`, `StrokeRect`, `DrawText`, `DrawImage`, `DrawSvg`, `PushClip`, `PopClip`.
   - SVG Parsing (`svg.rs`): Direct parsing of `<svg>`, `<path>`, `<circle>`, `<rect>`, and `fill`/`stroke` attributes for crisp UI icons.
   - Interaction Registry (`HitRegion`, `InputMeta`, `ScrollRegion`): Click hit-testing, focus selection, text input cursors (grapheme-cluster aware), scroll wheel/touch clamping, and accessibility label exposure.
4. **Platform Backends**:
   - **Android (`packages/android/template/.../PingNativeCanvasView.kt`)**: JNI C ABI polling (`pingnative_render_commands`), `Canvas`/`Paint`, hardware acceleration, custom fonts, and vector path drawing. Verified on Android emulator.
   - **iOS (`packages/ios/template/Sources/PingNativeKit/PingNativeView.swift`)**: `UIView` / `CoreGraphics` / `UIKit` custom draw layer, `UIKeyInput` text & Telugu/emoji IME composition, `UIAccessibility`, safe area insets, async `URLSession` & bundle image loading (`Resources/public`), and scroll clamping. Verified in iOS Simulator (`5/5` XCTests).
   - **Windows (`crates/pingnative-renderer/src/win32_preview.rs`, `win32_font.rs`)**: Win32 `HWND`, DirectWrite / GDI+ vector & text rendering, custom font loading (`AddFontResourceExW`), DPI scaling, and `WM_CHAR` UTF-16 surrogate input. Verified via standalone EXE execution.
   - **macOS (`crates/pingnative-renderer/src/macos_host.m`, `macos_preview.rs`, `macos_font.rs`)**: AppKit `NSApplication`/`NSWindow`/`PingNativeMacView`, `CoreGraphics` drawing (`FillRect`, `StrokeRect`, `DrawImage`, `DrawSvg`, `PushClip`, `PopClip`), thread-safe `CoreText` (`CTFont`/`CTLine`) custom font registration and measurement, `backingScaleFactor` Retina scaling, `NSTextInputClient` Telugu & emoji IME composition, grapheme-aware cursor/deletion, `NSAccessibility`, `NSImage` + async `NSURLSession` image cache, `Resources/public` & `PINGNATIVE_ASSET_ROOT` resolution, and clean `windowWillClose:` teardown. Verified via standalone `.app` & `.dmg` execution and CLI E2E test.
   - **Linux**: Planned native desktop host (Wayland/X11 + native font/graphics backend).

## Remaining Rendering Capabilities
- GPU-accelerated compositor evaluation (Metal / Vulkan / Direct2D Skia evaluation) for heavy animations.
- Advanced CSS animations, transitions, transforms, and box-shadow blur fidelity across all desktop/mobile hosts.
- Linux Wayland/X11 native host implementation.
