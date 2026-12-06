# React & Next.js Compatibility Audit

*Based on direct inspection of [parser.rs](file:///e:/Ravindra%20Projucts/PingNetive/crates/pingnative-compiler/src/parser.rs), [codegen.rs](file:///e:/Ravindra%20Projucts/PingNetive/crates/pingnative-compiler/src/codegen.rs), [pingnative-router/src/lib.rs](file:///e:/Ravindra%20Projucts/PingNetive/crates/pingnative-router/src/lib.rs), and [packages/next/src/index.ts](file:///e:/Ravindra%20Projucts/PingNetive/packages/next/src/index.ts).*

## 1. Web Build (`@pingnative/next`)
- **Full React 19 & Next.js 16 App Router** compatibility on Web (SSR, Server Components, Client Components `"use client"`, API routes like `examples/my-app/app/api/health/route.ts`, React hooks, standard browser APIs).

## 2. Native AOT Build (`pingnative-compiler` -> Rust)

| React / Next.js Feature | Native AOT Status | Details & Constraints |
| --- | --- | --- |
| **Function components** | **Partial** | Supports `export default function Name()` and imported named React components (`Navbar`, `MetricCard`, `TargetMatrix`). Props only evaluate literal/derived expressions and object/array constants. |
| **`useState`** | **Partial** | Supports `const [val, setVal] = useState(litOrStorGet)`. Only scalar values (`number`, `boolean`, `string`) are backed by `StateStore` slots; objects/arrays in `useState` are not supported. |
| **Custom Hooks** | **Partial** | Supports custom hooks (`hooks/useAuth.ts`, `hooks/useCounter.ts`) via compile-time AST/IR inlining of scalar `useState` hooks and simple helper setters. |
| **`useEffect`, `useRef`, `useContext`, `useMemo`, `useCallback`, `useReducer`** | **Rejected with Diagnostic (`PING-E1004`)** | Explicitly returns `PING-E1004` with file/line/column diagnostic rather than silently ignoring unsupported hook lifecycles in AOT. |
| **Event handlers (`onClick`, `onSubmit`)** | **Partial** | Supports inline `() => ...`, `async () => { ... }`, `const fn = () => { ... }`, `async function fn() { ... }`, `if / else if / else`, `setState`, `stor.*`, `native.*`, `const x = await native...; setSlot(x);`, `try { await fetch(...).json() } catch`, and `<form onSubmit>`. |
| **Form inputs (`onChange`, typing)** | **Partial (Pending Execution Verification)** | Controlled `<input value={slot} placeholder="..." type="password" onChange={(e) => setSlot(e.target.value)} />` compiles to `input_slot`, `on_change`, `on_submit`, focus ring, caret rendering, and Win32/Android/iOS keyboard input (`WM_CHAR`/`WM_KEYDOWN`, Android `InputConnection`, iOS `UIKeyInput`); multi-line `<textarea>` and range selection remain pending. |
| **Conditional JSX (`{cond && <El/>}`, `{cond ? <A/> : <B/>}`)** | **Implemented** | Supports boolean expressions, `os.*` DCE, `native.*.isAvailable()` DCE, and string/JSX ternaries. |
| **List rendering (`.map()`)** | **Partial** | Works for compile-time constant object arrays imported or declared locally (e.g. `NAV_ITEMS.map(...)`, `DASHBOARD_METRICS.map(...)`). Dynamic runtime array mutation (`push`, `filter`, dynamic `.map()`) is unsupported. |
| **Next.js `<Link href="...">`** | **Partial** | Lowers to clickable native element with `navigate_to` route switching for static internal paths (`"/"`, `"/dashboard"`, `"/login"`). |
| **Next.js `usePathname()`** | **Partial** | Recognized in navbar active-item class checks (`pathname === item.href`). Dynamic `useRouter()`, `useSearchParams()`, `useParams()` are unsupported. |
| **Nested `layout.tsx` & API routes** | **Unsupported on Native** | `pingnative-router` discovers nested layouts & `[param]` routes, but AOT `emit_full_app_crate` / `desktop_shell.rs` only reads root `app/layout.tsx` `<body className="...">` and switches static pages; API routes (`route.ts`) are Web-only. |
| **`next/image`, `<img>`, SVG** | **Unsupported on Native** | Renderer has no image/SVG decoding `DrawCommand`; only rectangles and text draw natively. |
