# PingNative Dependency Architecture (`Phase 13.2`)

Developers install and import standard NPM packages directly in a standard Next.js / React project. Native builds execute **zero JavaScript engines** (no WebView, Hermes, V8, or JavaScriptCore) and require **no `@pingnative/*` replacement packages**.

## Execution Paths

1. **Direct Package AOT Compilation (`PingAOT` — `crates/pingnative-compiler/src/js_aot.rs`)**
   - `JsCompilerSession` resolves installed ESM, CJS (`require()` destructuring), and TypeScript files from `node_modules` via `resolve_module_specifier` (`crates/pingnative-compiler/src/resolver.rs`), handling transitive imports and circular dependencies.
   - `JsParser` lowers functions, shared mutable closures, classes, `Ctor.prototype.*`, `Date`, `?.` optional chaining, `instanceof`/`in`, `arguments`/`.bind()`, loops/`switch`, `Map`/`Set`, pure-Rust `RegExp`, `Math`/`Object`/`Array`, and `ExprIr::JsModuleCall` / `ExprIr::JsMethodCall` into standalone Rust functions (`emit_rust_js_bundle` -> `__ping_js_fn_{id}`), with `ComponentIr::js_bundle` wired through `ir.rs`, `interpreter.rs`, `codegen.rs`, and `parser.rs`.
   - Icon extraction (`extract_icon_svg_from_file`) compiles real SVG definitions directly from installed `node_modules` packages (`GenIcon` / `createLucideIcon`).

2. **Internal Native Protocol & UI Adapters (`PingBridge` — `crates/pingnative-compiler/src/adapters.rs`, `crates/pingnative-runtime/src/lib.rs`, `web_apis.rs`, `native.rs`, `socketio.rs`)**
   - I/O, state, validation, animation, and transport packages keep their standard NPM imports and are lowered to native Rust + OS implementations (`axios`, `zustand`, `zod`, `lodash`/`lodash-es`, `react-icons`/`lucide-react`, `framer-motion`, `react-hook-form`, `socket.io-client`, `firebase`, `razorpay`).

3. **Dependency Resolution & Lockfiles (`PingResolver` — `crates/pingnative-compiler/src/resolver.rs`)**
   - Parses `package.json`, `pnpm-lock.yaml`, `package-lock.json`, and `yarn.lock`, tracks `multi_version_packages`, classifies CJS `AotCompatible` vs DOM-only `WebOnly` packages, and inspects dependencies via `pingnative deps check|list|inspect|report` (`crates/pingnative-cli/src/deps_cmd.rs`).

4. **Platform Security & Browser/Node Primitives (`PingDOM` / `PingNode`)**
   - `crypto.randomUUID()` uses `fill_os_csprng_bytes` (`BCryptGenRandom` on Windows, `/dev/urandom` on Unix).
   - Server-only secrets/admin SDKs (`firebase-admin`, `new Razorpay({ key_secret })`) emit hard security diagnostic `PING-E1306` in client AOT builds rather than embedding credentials.
