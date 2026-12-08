# Standard NPM Compatibility Matrix (`PingNative Phase 13`)

Every package below is classified by `pingnative deps check` (`crates/pingnative-compiler/src/adapters.rs` & `resolver.rs`). PingNative preserves original NPM imports without requiring replacement packages like `@pingnative/axios`.

---

## Classification Categories

| Classification | Meaning |
| --- | --- |
| **`aot-compatible`** | Compiles cleanly to Rust AOT IR (`react`, `next`, clean TypeScript/ESM utility packages). |
| **`native-adapter`** | Mapped automatically at compile/runtime onto PingNative native implementations preserving the package's supported public API. |
| **`partial`** | Core patterns compile/adapt cleanly, while specific dynamic or platform-coupled APIs produce explicit diagnostics or require guards. |
| **`web-only`** | Runs in Next.js Web builds; excluded or guarded in zero-JS native binaries (`react-dom`, `@mui/material`). |
| **`server-only`** | Database/ORM/backend drivers (`prisma`, `@prisma/client`, `pg`, `mongoose`) remain on Next.js `/api/*` server routes; importing them in Native UI yields `PING-E1303`. |
| **`unsupported`** | Uses dynamic JS evaluation (`eval()`, `new Function()`), runtime `Proxy` reflection, or native Node `.node` binary addons (`PING-E1301` / `PING-E1302`). |

---

## Compatibility Summary

| Package | Classification | Compiler / Runtime Verification | Notes |
| --- | --- | --- | --- |
| `react` | `aot-compatible` | Verified (25 compiler tests + native builds) | Hooks, JSX, Context compile to `StateStore` / `RenderNode`. |
| `next` | `aot-compatible` | Verified (`Link`, `Image`, `useRouter`, `useParams`, `useSearchParams`, `usePathname`) | `/api/*` Route Handlers stay on Web server. |
| `axios` | `native-adapter` | Compiler + Runtime envelope (`axios.get`/`post`/`put`/`patch`/`delete`, `axios.create({ baseURL })`, `res.data`, `res.status`) verified | Live HTTP calls route through OS-native TLS client (`PingRuntime`). |
| `lodash` / `lodash-es` | `native-adapter` | Verified in `interpreter`, `codegen`, and Windows/Linux native builds (`uniq`, `compact`, `flatten`, `chunk`, `capitalize`, `clamp`) | Pure Rust collection & string helpers; `template`/`mixin` unsupported (`PING-E1304`). |
| `zod` | `native-adapter` | Verified in `interpreter`, `codegen`, and native builds (`z.object`, `z.string().min().max().email()`, `z.number().min().max()`, `z.boolean()`, `.optional()`, `.safeParse`, `.parse`) | Arbitrary JS `superRefine`/`z.custom` predicates require expansion. |
| `zustand` | `native-adapter` | Verified (`create((set) => ...)`, `useStore()`, `useStore((s) => ...)`, `set(...)` literal & delta updates mutate `StateStore` slots) | Vanilla external subscriptions & prototype middlewares unsupported. |
| `react-icons` / `lucide-react` | `native-adapter` | Verified (`<FaHome size={20} color="#2563EB" />` lowers directly to `<svg>` `DrawSvg` primitives) | Full icon glyph set expansion tracked in `DEPENDENCY_TASKS.md`. |
| `react-hook-form` | `partial` | Registered + resolver/scanner tracked (`useForm`, `register`, `handleSubmit`, `watch`) | Full JSX spread `{...register(...)}` wiring queued in Phase 13.2. |
| `socket.io-client` | `partial` | Engine.IO v4 / Socket.IO v4 packet codec (`SocketIoPacket`) tested in `pingnative-runtime` | Live async `io()` connection & event loop hooks queued in Phase 13.2. |
| `firebase` | `partial` | Registered (`firebase/app`, `firebase/auth`, `firebase/firestore`) + Android/iOS bridges | Modular `initializeApp` / Firestore AOT call lowering queued in Phase 13.2. |
| `razorpay` | `partial` | Registered (`PingBridge::Payments` + Next.js checkout API parity in `examples/my-app`) | Native Android/iOS checkout sheet handoff queued alongside server verification. |
| `framer-motion` | `partial` | Verified `<motion.div>` structural lowering in AOT compiler + Windows build | Animation keyframe interpolation & spring physics partial. |
| `@mui/material` | `web-only` | Classified as `web-only` in `deps check` | Emotion DOM runtime CSS injection unsupported without WebView. |
| `prisma` / `@prisma/client` / `pg` / `mongoose` | `server-only` | Classified `server-only`; UI import rejected with `PING-E1303` | Database drivers must execute on Next.js server routes. |

> **Honest Scope:** Universal 100% compatibility with every arbitrary NPM package on npmjs.org is **not** claimed. Packages relying on `eval()`, `new Function()`, dynamic CommonJS `require(expr)`, full browser DOM mutation, or Node `.node` native addons are rejected explicitly rather than hidden behind an embedded JavaScript engine.
