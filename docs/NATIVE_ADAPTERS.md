# Native Adapters Specification (`PingBridge`)

This document describes how supported NPM public APIs map onto PingNative's native engine internals (`crates/pingnative-compiler/src/adapters.rs`, `parser.rs`, and `crates/pingnative-runtime/src/web_apis.rs`).

---

## 1. `axios` -> Native HTTP Client

* **Developer code preserved:** `import axios from "axios";` or `const api = axios.create({ baseURL: "https://api.example.com" });`
* **Lowered operations:** `axios.get`, `axios.post`, `axios.put`, `axios.patch`, `axios.delete`, plus relative endpoint calls on `api.*` instances with `baseURL`.
* **Runtime envelope (`web_apis::axios_response_object`):** Wraps decoded responses as `{ status, statusText, ok, headers, data }` so `response.data` and `response.status` behave consistently across Web and Native AOT (`resolve_async_full` + `native_call_async_chained`).
* **Engine path:** OS-native HTTPS TLS (`WinHTTP` on Windows, `NSURLSession` on Apple, `libssl` TLS on Linux, `HttpURLConnection` on Android).

## 2. `zod` -> Zero-JS Schema Validation

* **Developer code preserved:** `import { z } from "zod";` and `const schema = z.object({ ... });`
* **Supported chain modifiers:** `z.string().min(n).max(n).email().optional()`, `z.number().min(n).max(n).optional()`, `z.boolean().optional()`, `z.object({ ... })`, `.safeParse(value)`, and `.parse(value)`.
* **Runtime engine (`web_apis::zod_safe_parse_json_spec`):** Evaluates JSON-compiled schema descriptors directly in Rust, returning `{ success, data, error }`.

## 3. `zustand` -> Native Reactive `StateStore`

* **Developer code preserved:** `import { create } from "zustand";` and `const useStore = create((set) => ({ ... }));`
* **Consumption:** Both `const { count, inc } = useStore()` destructuring and selector calls (`useStore((s) => s.count)`, `useStore((s) => s.inc)`) bind fields directly to `StateHookIr` slots and actions (`set((s) => ({ ... }))`, `set({ ... })`) directly to `HandlerActionIr::SetState` event handlers.

## 4. `lodash` / `lodash-es` -> Rust Collection & String Helpers

* **Developer code preserved:** `import _ from "lodash";` or named imports (`import { uniq, capitalize } from "lodash-es";`).
* **Lowered methods:** `uniq`, `compact`, `flatten`, `chunk`, `capitalize`, `clamp` compile directly to `ExprIr::LodashOp` backed by `pingnative_runtime::web_apis::lodash_*`. Unsupported dynamic methods (`_.template`, `_.mixin`) emit `PING-E1304`.

## 5. `react-icons/*` & `lucide-react` -> `DrawSvg` Vector Primitives

* **Developer code preserved:** `import { FaHome } from "react-icons/fa";` and `<FaHome size={20} color="#2563EB" />`.
* **Lowered output (`adapters::react_icon_svg_markup`):** Emits native `JsxNodeIr { tag: "svg", svg_markup }` rendered natively via Direct2D, CoreGraphics, Cairo, and Android Canvas with zero JS bundle or icon-font runtime dependency.

## 6. `framer-motion` (`partial`), `react-hook-form` (`partial`), `socket.io-client` (`partial`), `firebase` (`partial`), `razorpay` (`partial`)

* **`framer-motion`:** `<motion.div>` / `<motion.button>` structural elements lower directly to native containers while animation interpolation parity is expanded incrementally.
* **`socket.io-client`:** Engine.IO v4 / Socket.IO v4 packet codec (`SocketIoPacket::encode_event` / `decode`) is verified in `pingnative-runtime`; persistent background `io()` connection loops are slated for Phase 13.2.
* **`react-hook-form`, `firebase`, `razorpay`:** Registered in `ADAPTER_REGISTRY` with explicit `pingnative deps inspect <pkg>` metadata and Next.js server vs native client separation.
