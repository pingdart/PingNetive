# PingNative Architecture (v0.1)

## 1. Dual-Target Execution Model

```text
Developer Application (app/page.tsx, components/, pingnative.config.ts)
   │
   ├──► Web Target (@pingnative/next)
   │       Next.js App Router -> SSR / SEO / React DOM
   │
   └──► Native Target (PingCompiler + PingEngine)
           TSX Lexer/Parser -> ComponentIr -> Rust/LLVM AOT Codegen
           -> Native Machine Code (no Hermes, no V8, no WebView)
           -> PingRuntime (StateCell<T>, RenderNode tree, hit testing)
           -> PingRenderer (Flexbox Layout + DrawCommand GPU Pipeline)
           -> C ABI (Android JNI / iOS Swift / Windows GDI-Direct2D / Skia)
```

## 2. Supported Native AOT Subset (v0.1)

To compile React/TypeScript directly to native machine code without embedding a JS VM, `pingnative-compiler` enforces a deterministic AOT-compilable subset:

1. **Component Functions**: `export default function Name() { ... }`
2. **State Hooks**: `const [value, setValue] = useState(initialLiteral)` (numbers, booleans, strings)
3. **JSX Elements**: `div`, `main`, `section`, `header`, `footer`, `h1`..`h3`, `p`, `span`, `button`, `a`
4. **Styling**: `className="..."` using PingCSS utilities (`flex`, `flex-col`, `items-center`, `justify-center`, `p-*`, `px-*`, `py-*`, `m-*`, `gap-*`, `bg-*`, `text-*`, `rounded-*`, `w-*`, `h-*`, `font-bold`, `border`, etc.)
5. **Interpolation & Events**: `{ident}`, `onClick={() => setValue(expr)}` (assignments, increments/decrements, arithmetic, boolean toggles, route navigation)

## 3. Native C ABI (`pingnative-renderer`)

Android (`@pingnative/android`) and iOS (`@pingnative/ios`) link against the compiled static/shared Rust library exposing:

- `pingnative_engine_create(width: f32, height: f32) -> *mut EngineHandle`
- `pingnative_engine_resize(engine: *mut EngineHandle, width: f32, height: f32)`
- `pingnative_engine_touch_down(engine: *mut EngineHandle, x: f32, y: f32) -> bool`
- `pingnative_engine_render(engine: *mut EngineHandle, out_count: *mut usize) -> *const CDisplayCommand`
- `pingnative_engine_destroy(engine: *mut EngineHandle)`

The host surface (Skia/OpenGL on Android, Metal/CoreGraphics on iOS, Direct2D/GDI or Skia on Windows) consumes the flat `CDisplayCommand` buffer each frame when dirty.
