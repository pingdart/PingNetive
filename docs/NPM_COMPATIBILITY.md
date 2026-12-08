# Standard NPM Compatibility Matrix (`Phase 13.2`)

Developers use standard `npm install <package>` and original imports. Packages fall into one of four classifications managed by `resolver.rs`, `js_aot.rs`, and `adapters.rs`.

| Package | Execution Path | Implemented Native Scope | Notes / Boundaries |
|---|---|---|---|
| `react` / `next` | Core Compiler & Runtime | Component IR, `useState`, `useEffect`, `useMemo`, `useRef`, `useRouter`, `<Link>`, `<img>` | Unsupported dynamic patterns rejected at compile time |
| `axios` | Native HTTP Adapter | `get`/`post`/`put`/`patch`/`delete`, custom instances, headers, interceptors, 4xx/5xx `AxiosError` (`ERR_BAD_REQUEST`/`ERR_BAD_RESPONSE`), cancellation (`ERR_CANCELED`) | Backed by `HttpResponseDetails` / `http_fetch_detailed` |
| `zustand` | Native State Adapter | Shared reactive stores, partial `set` merge, selectors, `subscribe`, updater arithmetic (`BinOp::Sub`) | Persisted in `StateStore` |
| `zod` | Validation Runtime + AOT | `string`, `number`, `boolean`, `object`, `array`, `enum`, `literal`, `union`, `nullable`, `default`, `min`/`max`, `email`/`url`/`uuid`/`regex`, `safeParse`, `error.issues` | Uses pure-Rust `RegExp` in `web_apis.rs` |
| `lodash` / `lodash-es` | Native Adapter + Direct AOT | `camelCase`, `kebabCase`, `snakeCase`, `truncate`, `pick`, `omit`, `groupBy`, `sortBy`, `get`, collection/string utilities | Custom lodash-style helpers also AOT-compiled |
| `react-icons` / `lucide-react` | `node_modules` SVG Extraction | `extract_icon_svg_from_file` reads real `GenIcon` / `createLucideIcon` SVG definitions from installed files | No static icon limit for standard packages |
| `react-hook-form` | Compiler + Runtime Adapter | `useForm`, `{...register(...)}` spread, `watch`, `formState.errors`, deferred `<form>` `handleSubmit` | Form fields synchronized into native inputs |
| `framer-motion` | Renderer Transition Engine | `ActiveMotion` frame-scheduled `initial` -> `animate` transitions (`advance_animations`) | Non-layout CSS transitions scheduled per frame |
| `socket.io-client` | Native Protocol Client | `SocketIoClient`: RFC-6455 WebSocket + Engine.IO v4 open/ping-pong heartbeat, namespaces, auth, ACKs, exponential backoff reconnect, `disconnect()` | TCP + Linux OpenSSL TLS (`pn_linux_tls_*`) |
| `firebase` | Native Auth/HTTP Bridge | Modular auth/firestore client configuration & REST/SDK bridging | `firebase-admin` blocked in client builds (`PING-E1306`) |
| `razorpay` | External Checkout Adapter | Client checkout options/session flow | Server `new Razorpay({ key_secret })` blocked in client builds (`PING-E1306`) |
| Pure JS/TS / CJS Libraries | Direct Package AOT (`js_aot.rs`) | Functions, closures, classes, loops/`switch`, `Map`/`Set`, pure-Rust `RegExp`, `Math`/`Object`/`Array`, transitive/circular modules | Differential parity tested vs `node` |
| `prisma`, `mongoose`, `pg`, `firebase-admin` | Server-Only | Explicitly rejected in native client UI (`PING-E1306` / server-only diagnostic) | Stays on Next.js backend API routes |
| DOM-only / `eval` Packages | `WebOnly` / Rejected | Classified by `resolver.rs`; unsupported browser DOM APIs report clear compile-time diagnostics | Zero hidden WebView fallback |
