# React & Next.js Compatibility Matrix

PingNative compiles a structured TypeScript / React / Next.js App Router subset for both **Next.js (Web DOM)** and **Native AOT (`android`, `ios`, `windows`, `macos`, `linux`)**. Complete React / Next.js parity is explicitly **not claimed**.

## Web Build
- Executed cleanly by standard Next.js (`next build`, Next.js `16.5.0` verified on `examples/my-app` with `9` routes; `tsc --noEmit` and `@pingnative/compiler` `validateAppTypeScriptSemantics` pass with `0` errors) using `@pingnative/next` and `@pingnative/core`.

## Feature Compatibility
| Feature / Pattern | Web (Next.js) | Native AOT (Android / iOS / Windows / macOS / Linux) | Notes |
| :--- | :---: | :---: | :--- |
| **Function Components & Props** | Full | Supported | Lowered to zero-overhead Rust `NativeApp` structs. |
| **`useState` (Primitives, Objects, Arrays)** | Full | Supported | Immutable Rust `StateValue` snapshots drive incremental re-layout & draw updates. |
| **`useReducer`, `useMemo`, `useCallback`, `useRef`** | Full | Supported | Tested together in `compiles_react_hooks_use_effect_ref_reducer_memo_context_and_router` and `verifies_six_target_react_semantic_parity_including_context_and_linux`. |
| **`createContext` & `useContext`** | Full | Partial (Default Context) | `createContext(defaultValue)` + `useContext(Ctx)` compile and run identically across all 6 targets; dynamic `<Provider value={...}>` subtree overrides remain planned. |
| **`useEffect` & Unmount Cleanup** | Full | Supported | Dependency-tracked host hooks wired into native event loops. |
| **`async` / `await`, `try` / `catch` / `finally`, `throw`** | Full | Supported | Chained asynchronous executor wired across Android, iOS, Windows, macOS, and Linux (`NSURLSession`, `WinHTTP`, OpenSSL TLS, `HttpURLConnection`). |
| **Form Inputs (`<input>`, `value`, `onChange`, `onSubmit`)** | Full | Supported | Native `InputConnection` (Android), `UIKeyInput` (iOS), `NSTextInputClient` (macOS), `WM_CHAR` UTF-16 (Windows), X11 UTF-8 + IM (Linux); Telugu & emoji grapheme clusters verified. |
| **Conditional JSX (`&&`, `?:`) & Lists (`.map`, `.filter`, `.reduce`)** | Full | Supported | Compiled directly to Rust control flow & loops (for/while loops rejected with `PING-E1003`). |
| **`Link` / `useRouter` / Dynamic Routes** | Full | Supported | Verified across `/`, `/dashboard`, `/customers`, `/customers/[id]`, `/login`. |
| **`<img>` / `next/image` / Inline `<svg>`** | Full | Supported | Local `public/` assets, remote HTTPS image caching, and vector SVG shapes across Android, iOS, Windows, macOS, and Linux (`GdkPixbuf` + `Cairo`). |
| **Native SDK (`native.*`)** | Fallback | Target-specific | Lowercase `native` import from `@pingnative/core` (e.g., `native.filesystem.readFile`, `native.secureStorage.set`, `native.network.fetch`). |
| **Server API Routes / Third-Party DOM NPM Libraries** | Web-only | Unsupported in AOT | API route handlers (`route.ts`) remain server-side; NPM UI libraries calling `document.*` / DOM layout require native adapters. |
