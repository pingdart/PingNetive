# React & Next.js Compatibility Audit

*Based on verified compilation & runtime execution in [parser.rs](file:///e:/Ravindra%20Projucts/PingNetive/crates/pingnative-compiler/src/parser.rs), [codegen.rs](file:///e:/Ravindra%20Projucts/PingNetive/crates/pingnative-compiler/src/codegen.rs), [pingnative-router/src/lib.rs](file:///e:/Ravindra%20Projucts/PingNetive/crates/pingnative-router/src/lib.rs), and [examples/my-app](file:///e:/Ravindra%20Projucts/PingNetive/examples/my-app).*

## 1. Web Build (`@pingnative/next`)
- **Full React 19 & Next.js 16 App Router** compatibility on Web (SSR, Server Components, Client Components `"use client"`, Route Handlers such as `/api/health`, `/api/auth/login`, `/api/customers`, all React hooks, standard browser APIs).

## 2. Native AOT Build (`pingnative-compiler` -> Rust)

| React / Next.js Feature | Native AOT Status | Details & Constraints |
| --- | --- | --- |
| **Function components & imports** | **Implemented** | Supports `export default function Name()` and multi-file imported components (`Navbar`, `MetricCard`, `TargetMatrix`, custom hooks, models). |
| **`useState` (scalar + structured)** | **Implemented** | Supports primitives, `null`, objects, arrays, functional updates `setState(prev => ...)`, spreads `[...arr]`/`{...obj}`, and `stor.get(...)` initialization backed by `StateStore`. |
| **Custom Hooks** | **Implemented** | Supports custom hooks (`hooks/useAuth.ts`, `hooks/useCounter.ts`) via compile-time AST/IR inlining. |
| **`useEffect`, `useRef`, `useContext`, `useMemo`, `useCallback`, `useReducer`** | **Implemented** | `useEffect` runs on mount / dep change and executes cleanup closure on dep change / unmount (`sync_effects`/`unmount_effects`); `useRef` persists `.current` across renders; `createContext`/`useContext`/`<Ctx.Provider>` resolves context values; `useMemo`/`useCallback`/`useReducer` lower cleanly to IR/Rust. |
| **Async handlers & `try`/`catch`/`finally`** | **Implemented** | Supports `async () => { ... }`, `async function`, sequential `await` continuation chains, `try`/`catch`/`finally` + `throw`, `fetch(url, { method, headers, body, timeoutMs })` + `.json()`/`.text()`, `native.*`, and `stor.*`. |
| **Form inputs (`onChange`, `onSubmit`)** | **Implemented** | Controlled `<input value={slot} placeholder="..." type="password" onChange={(e) => setSlot(e.target.value)} />` supports focus, caret rendering, password masking, Unicode grapheme-cluster editing/deletion (Telugu, ZWJ emoji, skin-tone modifiers, regional indicator flags via Rust UAX #29 rules + Android `InputConnection` composing region), `<form onSubmit>`, and search filtering (`customers/page.tsx` CRM E2E & Android instrumentation verified). `<textarea>` & range selection remain pending. |
| **Conditional JSX (`{cond && <El/>}`, `{cond ? <A/> : <B/>}`, `??`)** | **Implemented** | Supports boolean expressions, `??`, `os.*` DCE, `native.*.isAvailable()` DCE, and string/JSX ternaries. |
| **Dynamic List Rendering (`.map()`, `.filter()`, `.reduce()`, `.find()`)** | **Implemented** | Supports runtime reactive array `.filter()`, `.find()`, `.reduce()`, and `.map()` (with stable `key={item.id}`) in JSX (`JsxRepeatIr`), not just static constants. |
| **Next.js `<Link href={...}>` & Navigation Hooks** | **Implemented** | Supports static and dynamic templated `href={`/customers/${c.id}`}`, `[id]` & `[...slug]` dynamic segments, `useRouter()` (`push`, `replace`, `back`, `canGoBack`), `useParams()`, `useSearchParams()`, `usePathname()`, `RouterHistory`, and `pingnative://` deep links. |
| **`<img>`, `<Image>`, `<svg>`** | **Implemented** | Renders local (`public/...` / Android `assets/public/`) and remote PNG/JPEG/WebP images (`DrawCommand::DrawImage`) and vector `<svg>` shapes/paths (`DrawCommand::DrawSvg`). |
| **API Routes (`route.ts`) & Nested Layouts** | **Web-Only / Partial** | API route handlers (`/api/auth/login`, `/api/customers`, `/api/health`) execute on Next.js Web; native apps consume remote HTTPS/HTTP URLs or local models. Root `app/layout.tsx` styles apply natively; arbitrary nested `layout.tsx` composition remains minimal. |
