# PingRenderer Architecture & Target Gaps

*Based on direct audit and `8/8` `pingnative-renderer` + `13/13` `pingnative-cli` + `3/3` Android `PingNativeInstrumentedTest` tests of `crates/pingnative-renderer/src/` (`lib.rs`, `layout.rs`, `svg.rs`, `c_abi.rs`, `win32_preview.rs`, `win32_font.rs`), Android (`PingNativeSurfaceView.kt`), and iOS (`PingNativeView.swift`).*

## 1. Current Rendering Pipeline

1. **Input**: `RenderNode` tree produced by `NativeApp::render(&StateStore)` (including `image_src`, `svg_markup`, `on_click_nav`, `input_slot`, `system_bar`, dynamic `repeat` lists).
2. **Layout (`layout.rs`)**:
   - Computes `LayoutRect { x, y, width, height }` supporting Flexbox (`column`, `row`, `flex-wrap`, `justify-content`, `align-items`, `flex-1`, `padding`, `margin`, `gap`) and CSS Grid (`grid-cols-1..N`).
   - Measures text via `GetTextExtentPoint32W` on Windows or heuristic width estimation elsewhere; reserves intrinsic sizing for `<input>`, `<img>`/`<Image>` (`48x48` default), and `<svg>` (`24x24` default).
3. **Display List, SVG & Interaction (`lib.rs`, `svg.rs`)**:
   - Flattens layout into seven `DrawCommand` variants (`FillRect`, `StrokeRect`, `DrawText`, `PushClip`, `PopClip`, `DrawImage`, `DrawSvg`), applying canvas/DC clip stacks (`overflow-hidden`), viewport vertical scrolling (`scroll_y`, fixed-header pinning, thin scrollbar), focused `<input>` focus ring + caret `FillRect`, password masking, and vector `<svg>` parsing (`viewBox`, `<rect>`, `<circle>`, `<ellipse>`, `<line>`, `<polyline>`, `<polygon>`, `<path>`).
   - Handles pointer taps (`touch_down` including `hit_test_nav_scrolled` for `<Link href>`), scroll gestures (`scroll_by`), UTF-8/Unicode text input (`text_input`), and grapheme-cluster-aware editing/navigation (`Backspace`, `Delete`, `ArrowLeft`, `ArrowRight` across Telugu clusters, ZWJ emojis, skin-tone modifiers, and flag pairs in `key_down`).
4. **Platform Backends**:
   - **Android**: `PingNativeSurfaceView.kt` consumes `CDisplayCommand` (`kind 0..6`) via JNI (`pingnative_jni.c`) and `IMG`/`SVG` LiveDev frames, renders with Skia `Canvas` / `Paint` / `Typeface`, decodes local `assets/public/` & remote PNG/JPEG/WebP images via `LruCache`, draws vector `<svg>` shapes/paths, handles drag scrolling, drains async native calls iteratively (`MAX = 32`) with lifecycle detach cancellation, and integrates `InputMethodManager` / `BaseInputConnection` (`setComposingText`/`finishComposingText`/`commitText`/`BreakIterator`) soft keyboard entry.
   - **iOS**: `PingNativeView.swift` consumes `CDisplayCommand` over C FFI, renders with CoreGraphics/`UIBezierPath`/`NSString.draw`, decodes local/remote `UIImage` (PNG/JPEG/WebP), draws CoreGraphics SVG primitives, supports drag scrolling, and implements `UIKeyInput` (unverified without Xcode).
   - **Windows Desktop**: `win32_preview.rs` renders with Per-Monitor V2 DPI scaling, offscreen double buffering (`BitBlt`), `gdiplus.dll` anti-aliased shapes + cached PNG/JPEG/WebP image loading (`PINGNATIVE_ASSET_ROOT` / `http_fetch_bytes`), SVG vector drawing, ClearType `TextOutW`, `WM_MOUSEWHEEL` scrolling, and `WM_CHAR`/`WM_KEYDOWN` Unicode `<input>`.
   - **macOS & Linux Desktop**: No renderer backend implemented yet.

## 2. Missing Rendering Capabilities (Future Phases)
- **Horizontal / Nested Scroll & Momentum Physics**: Root vertical scroll + `overflow-hidden` clip stacks work, while independent nested `overflow-y-auto` / `overflow-x-auto` containers and inertial fling physics remain pending.
- **Advanced Visual Effects**: Shadow rects work (`shadow-sm`), while linear/radial CSS gradients, transforms (`translate`/`scale`/`rotate`), and frame-driven animations/transitions remain pending.
- **Rich Text Shaping & Selection**: Multi-line wrapping and Unicode `<input>` cursor/editing are verified; RTL/BiDi shaping, mouse drag text selection, copy/paste ranges, and `<textarea>` remain pending.
- **Accessibility**: Semantic tree export (`AccessibilityNodeProvider` / `UIAccessibility` / `UIA`) remains pending.
- **Unified Skia Evaluation**: Shared Skia + GPU surface (`Vulkan` / `Metal` / `Direct3D`) remains an architectural evaluation item.
