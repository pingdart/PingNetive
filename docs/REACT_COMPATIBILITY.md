# React & Next.js Compatibility Matrix

PingNative compiles a structured **TypeScript / React / Next.js App Router** subset for both **Next.js (Web DOM)** and **Native AOT (`android`, `ios`, `windows`, `macos`, `linux`)**. Complete React / Next.js parity is explicitly **not claimed**.

Feature tests using `RuntimeHost`/`IrNativeApp` cover the development preview, not necessarily generated production binaries or every listed target. The generated-AOT boundary test verifies the compiler dependency boundary only.

## Web Build
- Executed by standard Next.js (`next build`, Next.js `16.5.0` verified on `examples/my-app` with `9` routes and on independently scaffolded `.tgz` apps with `5` static outputs; `tsc --noEmit` and `@pingnative/compiler` `validateAppTypeScriptSemantics` pass with `0` errors) using `@pingnative/next` and `@pingnative/core`.

## Feature Compatibility
| Feature / Pattern | Web (Next.js) | Native AOT (Android / iOS / Windows / macOS / Linux) | Notes |
| :--- | :---: | :---: | :--- |
| **Function Components & Props** | Full | Supported | Imported & same-module helper components with expression, array, and forwarded `on*` callback props (`onSelect`, `onClick`) lowered cleanly. |
| **`useState`, Keyed Reorder & Event Batching** | Full | Supported | `StateStore` coalesces multi-slot updates per event into a single layout/render pass; keyed reordering & unmount effect cleanup verified across all 6 targets (`compiles_batched_state_keyed_reorder_effect_and_nested_events_across_targets`). |
| **`useReducer`, `useMemo`, `useCallback`, `useRef`** | Full | Supported | Tested together in `compiles_react_hooks_use_effect_ref_reducer_memo_context_and_router` and `verifies_six_target_react_semantic_parity_including_context_and_linux`. |
| **`createContext`, `useContext` & `<Context.Provider value={...}>`** | Full | Supported (Dynamic & Nested Scopes) | Default contexts + reactive dynamic `<Ctx.Provider value={state}>` + nested Provider overrides verified across all 6 targets in `compiles_dynamic_and_nested_context_providers_with_keyed_children_across_all_targets`. |
| **`useEffect` & Unmount Cleanup** | Full | Supported | Dependency-tracked host hooks wired into native event loops. |
| **`async` / `await`, `try` / `catch` / `finally`, `throw`** | Full | Supported | Chained asynchronous executor wired across Android, iOS, Windows, macOS, and Linux (`NSURLSession`, `WinHTTP`, OpenSSL TLS, `HttpURLConnection`). |
| **Form Inputs (`<input>`, `value`, `onChange`, `onSubmit`)** | Full | Execution-verified (Android / iOS / Windows / macOS); Linux XIM implemented (CI pending) | Native `InputConnection` (Android), `UIKeyInput` (iOS), `NSTextInputClient` (macOS), `WM_CHAR` UTF-16 (Windows); Linux X11 `Xutf8LookupString` + Wayland `libxkbcommon` implemented in `linux_host.c` awaiting Ubuntu CI execution. |
| **Conditional JSX (`&&`, `?:`) & Keyed Lists (`key={...}`)** | Full | Supported | `.map` / `.filter` / `.reduce` compile to Rust control flow with `RenderNode::key` propagation; imperative `for`/`while` rejected with `PING-E1003`. |
| **`Link` / `useRouter` / Nested Layouts & Dynamic Routes** | Full | Supported | Multi-level layout stacking (`[app/layout.tsx, app/*/layout.tsx]`), `/customers/[id]`, query params, and history stack verified. |
| **`<img>` / `next/image` / Inline `<svg>`** | Full | Supported (Linux `GdkPixbuf`/`Cairo` implementation awaiting Ubuntu CI run) | Local `public/` assets, remote HTTPS image caching, and vector SVG shapes across Android, iOS, Windows, macOS, and Linux. |
| **Native SDK (`native.*`)** | Fallback | Target-specific | Lowercase `native` import from `@pingnative/core` (`native.filesystem.readFile`, `native.secureStorage.set`, `native.fetch.request`, `native.clipboard.write`). |
| **React DOM `createPortal` / `<Portal>`** | Full | Supported (Native `PortalSpec` overlays) | `createPortal` and `<Portal onDismiss={...}>` lower to `PortalSpec` overlay layers in `PingEngine`, with z-order stacking, click isolation & outside-click dismissal, focus save/trap/restore (`Tab`), topmost `Escape` dismissal, and `Dialog`/`Menu`/`Tooltip` accessibility roles. |
| **Server API Routes / Third-Party DOM NPM Libraries** | Web-only | Partial / `PING-E1301` on DOM APIs | API route handlers (`route.ts`) remain Web-server-side. NPM packages that stay within React/hooks/`react-hook-form`/`framer-motion`/`@tanstack/react-virtual` compile cleanly in AOT, whereas packages invoking unimplemented DOM APIs (`document.createElement`, `MutationObserver`, such as Radix UI / Floating UI / React Select / MUI) fail compile-time validation with `PING-E1301`. |
