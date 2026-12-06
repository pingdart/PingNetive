# React & Next.js Compatibility Matrix

PingNative compiles one React / TypeScript codebase for both **Next.js (Web DOM)** and **Native AOT (`android`, `ios`, `windows`, `macos`)**.

## Web Build
- Executed cleanly by standard Next.js (`next build`, Next.js `16.5.0` verified on `examples/my-app` with `9` routes and `tsc --noEmit` passing `0` errors) using `@pingnative/next` and `@pingnative/core`.

## Native AOT Feature Compatibility
| Feature / Pattern | Web (Next.js) | Native AOT (Android / Windows / macOS / iOS) | Notes |
| :--- | :---: | :---: | :--- |
| **Function Components & Props** | Full | Supported | Zero-runtime overhead Rust structs and trait dispatch. |
| **`useState` (Primitives, Objects, Arrays)** | Full | Supported | Immutable Rust `StateValue` snapshots trigger re-render passes. |
| **Custom Hooks (`use*`)** | Full | Supported | Lowered at compile time alongside calling component scope. |
| **`useEffect` / Lifecycle Callbacks** | Full | Supported | Dependency-tracked host hooks wired into native event loops. |
| **`async` / `await` & `try` / `catch`** | Full | Supported | Chained asynchronous executor across `NSURLSession` (macOS/iOS), `WinHTTP` (Windows), and Android HTTP adapters. |
| **Form Inputs (`<input>`, `value`, `onChange`)** | Full | Supported | Native `NSTextInputClient` (macOS), `UIKeyInput` (iOS), `WM_CHAR` (Windows), `EditText`/IME (Android); Telugu & emoji IME verified on macOS and iOS Simulator. |
| **Conditional JSX (`&&`, `?:`)** | Full | Supported | Directly compiled into Rust control-flow branches emitting conditional `RenderNode`s. |
| **Dynamic Lists (`.map`)** | Full | Supported | Iterates state arrays cleanly into stacked Flexbox/Grid layout children. |
| **`Link` / `useRouter` / Dynamic Routes** | Full | Supported | Verified multi-route CRM example (`/`, `/customers/[id]`, etc.) across Web, Android, Windows, macOS, and iOS Simulator. |
| **`<img>` / `next/image` / Inline `<svg>`** | Full | Supported | Local `Resources/public` bundle assets, async remote `NSURLSession` image caching, and vector SVG path rendering verified on macOS & iOS Simulator. |
| **Server API Routes / Nested Layouts (`layout.tsx`)** | Full | Web-only / Partial | API routes (`route.ts`) stay server-side; client AOT pages fetch over HTTP/TLS (`Native.network.fetch`). |
