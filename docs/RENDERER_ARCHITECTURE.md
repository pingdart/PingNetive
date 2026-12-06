# PingRenderer Architecture & Target Gaps

*Based on direct audit of `crates/pingnative-renderer/src/` (`lib.rs`, `layout.rs`, `c_abi.rs`, `win32_preview.rs`, `win32_font.rs`), Android (`PingNativeSurfaceView.kt`), and iOS (`PingNativeView.swift`).*

## 1. Current Rendering Pipeline

1. **Input**: `RenderNode` tree produced by `NativeApp::render(&StateStore)`.
2. **Layout (`layout.rs`)**:
   - Computes `LayoutRect { x, y, width, height }` supporting Flexbox (`column`, `row`, `flex-wrap`, `justify-content`, `align-items`, `flex-1`, `padding`, `margin`, `gap`) and CSS Grid (`grid-cols-1..N`).
   - Measures text via `GetTextExtentPoint32W` on Windows or heuristic width estimation on non-Windows targets; reserves intrinsic `<input>` box sizing.
3. **Display List & Interaction (`lib.rs`)**:
   - Flattens layout into five `DrawCommand` variants (`FillRect`, `StrokeRect`, `DrawText`, `PushClip`, `PopClip`), applying true canvas/DC clip stacks (`canvas.save`/`clipRect`/`restore` on Android, `ctx.saveGState`/`clip`/`restoreGState` on iOS, `SaveDC`/`IntersectClipRect`/`RestoreDC` on Win32), viewport vertical scrolling (`scroll_y`, fixed-header pinning, thin scrollbar), focused `<input>` blue ring + dynamic caret `FillRect`, and dynamic length masking for password fields.
   - Handles pointer taps (`touch_down`), scroll gestures (`scroll_by`), UTF-8 text input (`text_input`), and navigation keys (`key_down`).
4. **Platform Backends**:
   - **Android**: `PingNativeSurfaceView.kt` consumes `CDisplayCommand` via JNI (`pingnative_jni.c`), draws with Android's Skia `Canvas` / `Paint` / `Typeface`, handles drag scrolling, and integrates `InputMethodManager` / `BaseInputConnection` soft keyboard entry.
   - **iOS**: `PingNativeView.swift` consumes `CDisplayCommand` over C FFI, draws with `UIBezierPath` / `NSString.draw` / CoreText custom fonts, supports touch drag scroll, and implements `UIKeyInput` for soft keyboard entry (unverified on Xcode).
   - **Windows Desktop**: `win32_preview.rs` renders with Per-Monitor V2 DPI scaling, offscreen double buffering (`BitBlt`), dynamic `gdiplus.dll` anti-aliased rounded rects, ClearType `TextOutW`, `WM_MOUSEWHEEL` scrolling, and `WM_CHAR`/`WM_KEYDOWN` input.
   - **macOS & Linux Desktop**: No renderer backend implemented yet.

## 2. Missing Rendering Capabilities (Required for Production UI)
- **Horizontal / Nested Scroll & Momentum Physics**: Root vertical scroll + `overflow-hidden` true `PushClip`/`PopClip` drawing work, while independent nested `overflow-y-auto` / `overflow-x-auto` containers and inertial fling physics remain pending.
- **Images & Vector Graphics**: No image decoding (`<img>` / PNG / WebP / JPEG) or SVG path rendering commands.
- **Visual Effects**: Shadow elevation rects work (`shadow-sm`), while CSS linear/radial gradients, transforms (`translate`/`scale`/`rotate`), and frame-driven animations/transitions remain pending.
- **Rich Text Shaping & Selection**: Multi-line wrapping works, and single-line `<input>` cursor/editing is wired; RTL/BiDi shaping, mouse drag text selection, copy/paste ranges, and `<textarea>` remain pending.
- **Accessibility**: No semantic tree exported to Android `AccessibilityNodeProvider`, iOS `UIAccessibility`, or Windows UI Automation.
- **Unified Skia Evaluation (Phase 3)**: Consolidating Android, iOS, Windows, macOS, and Linux onto a common Skia + GPU surface backend (`Vulkan` / `Metal` / `OpenGL` / `Direct3D`) remains pending.
