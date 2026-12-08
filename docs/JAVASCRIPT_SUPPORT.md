# JavaScript & TypeScript AOT Support (`PingJS` / `PingDOM` / `PingNode`)

> PingNative compiles a deterministic subset of JavaScript, TypeScript, JSX, React, and standard Web/Node APIs ahead-of-time into Rust and LLVM machine code without bundling a JavaScript interpreter or WebView.

---

## Supported Language & Standard Library Surface

### 1. JavaScript & TypeScript Constructs (`pingnative-compiler`)
* **React & Hooks:** `useState`, `useEffect` (with dependency arrays & cleanups), `useRef`, `useReducer`, `useMemo`, `useCallback`, `createContext` / `useContext`, custom hooks, multifile component/constant/model imports.
* **Next.js App Router:** File-based routes, layouts, dynamic `[id]` routes, `Link`, `Image`, `useRouter`, `useParams`, `useSearchParams`, `usePathname`.
* **Expressions & Data:** Objects (with spread), arrays (with spread, `.map`, `.filter`, `.find`, `.some`, `.every`, `.reduce`, `.includes`, `.join`), strings (`.trim`, `.toLowerCase`, `.toUpperCase`, `.includes`, `.startsWith`, `.split`), template literals, ternaries, nullish coalescing `??`, logical `&&` / `||`, `JSON.parse`, `JSON.stringify`, `async`/`await`/`try`/`catch`/`finally`/`throw`.
* **NPM Resolver Features (`resolver.rs`):** ESM `import`, CommonJS `require("...")` static scanning, `package.json` `exports` (conditional `pingnative` / `react-native` / `browser` / `import` / `default`) & `#imports`, `tsconfig.json` `baseUrl` + `paths` aliases, transitive graph & cycle detection.

### 2. Browser & Node Compatibility (`crates/pingnative-runtime/src/web_apis.rs`)
* **`URL` (`WebUrl`):** `new URL(str)` + `.href`, `.protocol`, `.hostname`, `.port`, `.host`, `.origin`, `.pathname`, `.search`, `.hash`, `.searchParams.get(key)`.
* **`URLSearchParams`:** `.get`, `.getAll`, `.has`, `.set`, `.append`, `.delete`, `.serialize`.
* **Encoding & Buffers:** `TextEncoder.encode`, `TextDecoder.decode`, `NodeBuffer` (`utf8`, `base64`, `hex`).
* **Events & IDs:** `EventEmitter` (`on`, `emit`, `listener_count`, `remove_all`), `crypto.randomUUID()` (RFC-4122 v4), SHA-256 (`security::sha256_hex`).
* **Realtime Framing:** `SocketIoPacket` Engine.IO v4 / Socket.IO v4 codec.

---

## Explicit Unsupported Diagnostics

| Code | Trigger | Actionable Guidance |
| --- | --- | --- |
| `PING-E1002` | `switch` statement | Rewrite using `if / else if / else`. |
| `PING-E1003` | Imperative `for` / `while` / `do` loops | Rewrite using `.map()`, `.filter()`, `.reduce()`, or `VirtualList` / `VirtualGrid`. |
| `PING-E1007` | Dynamic `class` / generator `yield` in Native UI component | Use functional React components and declarative hooks/adapters. |
| `PING-E1301` | `eval(...)` or `new Function(...)` | Dynamic runtime JS evaluation is disallowed in zero-JS Native AOT. |
| `PING-E1302` | `new Proxy(...)` runtime reflection | Use explicit immutable state or Zustand stores instead. |
| `PING-E1303` | Server-only NPM package (`prisma`, `@prisma/client`, `pg`, `mongoose`, `fs`, `child_process`) imported in Native UI | Move DB/server logic to Next.js `/api/*` routes and call via `axios` or `fetch`. |
| `PING-E1304` | Unsupported Lodash helper in AOT | Use supported Lodash helpers or standard array/string methods. |
