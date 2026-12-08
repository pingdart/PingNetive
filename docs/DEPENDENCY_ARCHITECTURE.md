# PingNative Dependency Compatibility Architecture (`Phase 13`)

> **Core Principle:** Developers write standard Next.js, React, TypeScript, and Tailwind CSS using original NPM package names (`axios`, `zod`, `zustand`, `lodash`, `react-icons`, etc.). PingNative resolves dependencies from `node_modules` and maps supported public APIs internally onto Rust/LLVM AOT code and native OS engines—without mandatory `@pingnative/*` wrapper libraries and **without** embedding WebView, Hermes, V8, or JavaScriptCore.

---

## Architecture Overview

```mermaid
flowchart TD
    A["Standard Next.js App (`package.json`, `node_modules`, `tsconfig.json`)"] --> B["PingResolver (`crates/pingnative-compiler/src/resolver.rs`)"]
    B --> C["Package Classification & Graph Audit (`pingnative deps check | list | inspect | report`)"]
    C --> D["AOT / Adapter Lowering (`crates/pingnative-compiler/src/adapters.rs`, `parser.rs`, `codegen.rs`)"]
    D --> E["Web Engine: Next.js + React DOM (uses original NPM packages directly)"]
    D --> F["Native AOT IR + Rust Codegen (LLVM release binaries)"]
    F --> G["PingRuntime (`NativeHttp`, `StateStore`, `web_apis.rs`) + PingRenderer (`DrawSvg`, `PingEngine`)"]
    G --> H["Android · iOS · Windows · macOS · Linux (Zero JS VM)"]
```

---

## Internal Engine Subsystems

| Subsystem | Location | Responsibility |
| --- | --- | --- |
| **PingResolver** | `crates/pingnative-compiler/src/resolver.rs` | Resolves `node_modules`, `package.json` `exports` / `imports`, conditional exports (`browser`, `import`, `require`, `default`), `tsconfig.json` path aliases (`@/*`), transitive dependency graph, circular cycles, `sideEffects` tree-shaking metadata, and dynamic JS hazard detection (`eval`, `new Function`, `Proxy`, `.node`). |
| **PingBridge (Adapter Registry)** | `crates/pingnative-compiler/src/adapters.rs` | Maps original NPM package imports (`axios`, `zod`, `zustand`, `lodash`, `react-icons`, `react-hook-form`, `socket.io-client`, `firebase`, `razorpay`, `framer-motion`) to internal native engines and explicit diagnostic metadata. |
| **PingJS / PingReact Lowering** | `crates/pingnative-compiler/src/parser.rs`, `ir.rs`, `interpreter.rs`, `codegen.rs` | Compiles supported JS/TS/TSX idioms and lowered NPM calls cleanly into `ComponentIr` and Rust code (`emit_rust_module`). |
| **PingDOM / PingNode** | `crates/pingnative-runtime/src/web_apis.rs` | Provides zero-JS Rust implementations of `URL`, `URLSearchParams`, `TextEncoder`, `TextDecoder`, `Buffer`, `EventEmitter`, `random_uuid_v4`, `SocketIoPacket`, `axios_response_object`, `zod_safe_parse_json_spec`, and `lodash_*` helpers. |
| **Dependency Diagnostics** | `crates/pingnative-cli/src/deps_cmd.rs` | Exposes `pingnative deps check`, `list`, `inspect <pkg>`, and `report` with `--json` output. |
