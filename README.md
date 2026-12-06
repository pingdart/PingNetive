# PingNative Framework

**Next.js developer experience + Flutter-style native GPU rendering + TypeScript AOT compilation.**

PingNative lets you write familiar React + Next.js (`app/` router, TSX, Tailwind-style utility classes, `useState`) from a single codebase and target:

- **Web (Next.js)**: Full SSR, SEO, and React DOM via `@pingnative/next`
- **Android / iOS / Desktop**: Compiled ahead-of-time from a strict TypeScript/TSX subset into Rust/LLVM native machine code with zero JavaScript engine (no WebView, no Hermes, no V8/JSC) and rendered through `PingEngine` (Flexbox layout + GPU draw command pipeline + C ABI bridge).

## Monorepo Layout

### TypeScript / JS Packages (`packages/`)

| Package | Purpose |
| --- | --- |
| `@pingnative/core` | Config (`defineConfig`), `stor`, `os`, `native`, `SafeArea` — see [packages/core/README.md](./packages/core/README.md) |
| `@pingnative/compiler` | TypeScript API & driver for `pingnative-compiler` (AOT lowering & codegen) |
| `@pingnative/runtime` | Cross-platform reactive state and event bridge |
| `@pingnative/renderer` | Renderer & surface abstractions (Web DOM / Skia / Desktop / Mobile) |
| `@pingnative/css` | PingCSS Tailwind-compatible token parser & theme schema |
| `@pingnative/router` | Next.js `app/` directory scanner (`layout.tsx`, `page.tsx`, nested routes) |
| `@pingnative/next` | Next.js integration (`withPingNative`) preserving SSR & SEO |
| `@pingnative/android` | Android NDK + Gradle + JNI Kotlin host bridge |
| `@pingnative/ios` | iOS Xcode + Swift + Metal/UIKit C-ABI host bridge |
| `@pingnative/cli` | `pingnative dev` & `pingnative build` CLI |
| `create-pingnative-app` | Scaffolds a new PingNative project (`npx create-pingnative-app my-app`) |

### Rust Engine & Compiler Crates (`crates/`)

| Crate | Purpose |
| --- | --- |
| `pingnative-css` | Zero-dependency PingCSS utility parser -> typed `Style` |
| `pingnative-runtime` | Zero-JS-engine reactive state slots (`StateCell`), `RenderNode` tree, hit-testing & event dispatch |
| `pingnative-renderer` | Flexbox layout solver (Yoga-compatible model), `DrawCommand` GPU pipeline, C ABI (`pingnative_engine_*`) & Win32 desktop preview |
| `pingnative-router` | `app/` filesystem router & layout-wrapping tree |
| `pingnative-compiler` | TSX/TypeScript AOT compiler: Lexer -> AST -> `ComponentIr` -> Rust/LLVM codegen |
| `pingnative-cli` | Native `pingnative` CLI (`compile`, `routes`, `dev desktop`, `build`) |

## Quick Start

### Verify & Run the Native Compiler & Engine (Rust)

```powershell
cargo test --workspace
cargo run -p pingnative-cli -- routes --app examples/my-app
cargo run -p pingnative-cli -- compile --app examples/my-app --out target/pingnative-gen
cargo run -p pingnative-cli -- dev desktop --app examples/my-app
```

### Web Target (Next.js SSR / SEO)

```powershell
npm install
npm run build:ts
npm run dev:example:web
```
