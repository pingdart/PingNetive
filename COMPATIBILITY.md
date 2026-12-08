# Next.js Compatibility & Migration Guide (`COMPATIBILITY.md`)

PingNative compiles a structured **TypeScript / React / Next.js App Router** subset into standalone native binaries while running standard **Next.js (`next build`)** for Web. Complete 100% React DOM / Next.js parity is **not claimed** in `v0.1.0-alpha.5`.

## Compatibility evidence boundary

`IrNativeApp`/`eval_compiled_js_fn` provide development-preview and test execution. Generated native apps contain emitted Rust functions and do not depend on `pingnative-compiler`; the AOT boundary regression checks the generated manifest/source but does not execute a generated app for package parity. Node differential tests that use `RuntimeHost` must therefore be read as preview evidence, not production binary evidence.

## Inspecting & Migrating an Existing Next.js App (`check`, `inspect`, `migrate`)

PingNative includes a non-destructive AST & App Router scanner (`crates/pingnative-cli/src/scanner.rs`) and atomic SHA-256 migration assistant (`--apply --yes` with `.pingnative/migrate-backup/`, conflict detection, and `--revert [--force]`) that inspect any Next.js app **without modifying source files** unless `--apply --yes` is explicitly passed:

```bash
pingnative check --app ./my-next-app
pingnative inspect --app ./my-next-app --json
pingnative migrate --app ./my-next-app --dry-run
pingnative migrate --app ./my-next-app --apply --yes
pingnative migrate --app ./my-next-app --revert
pingnative migrate --app ./my-next-app --revert --force
```

Diagnostics classify every route, hook, package import, browser API, and CSS feature into four buckets:

| Classification | Meaning | Native Build Behavior |
| :--- | :--- | :--- |
| `supported` | Compiles directly via `pingnative-compiler` + `pingnative-css` | Emits zero-overhead Rust `NativeApp` code |
| `requires-adapter` | Pattern works cleanly once bridged via `@pingnative/core` (`native.*`) or minor TSX adjustments | Reported cleanly in `inspect` report |
| `web-only` | Server API route (`route.ts`), `next/headers`, `next/server`, SSR-only construct | Runs in Next.js Web; skipped on standalone client native targets |
| `unsupported` | Unsupported construct (`eval()`, DOM libraries using `document.*`/`window.*`, CSS-in-JS runtime, unsupported loops/classes) | Rejected/flagged during `check` or `compile` |

## Supported Subset (`v0.1.0-alpha.5`)

- **App Router**: `app/**/page.tsx`, nested `app/**/layout.tsx`, dynamic routes (`app/customers/[id]/page.tsx`), `app/api/**/route.ts` (Web-only server routes), `Link` from `next/link`, `useRouter`, `useParams`, `useSearchParams`, `usePathname` from `next/navigation`.
- **React Hooks, Virtualization & Components**: Function components (imported and same-module helpers), typed/destructured props and forwarded `on*` callback props (`onSelect`, `onClick`), **lazy virtualized containers (`<VirtualList>`, `<VirtualGrid>`, `<SectionList>` from `@pingnative/core`)**, custom `use*` hooks, `useState`, `useEffect` (with dependency arrays and cleanup), `useReducer`, `useRef`, `useMemo`, `useCallback`, and `createContext(defaultValue)` + `useContext(Ctx)` + reactive dynamic & nested `<Context.Provider value={...}>` overrides.
- **Control Flow & Expressions**: Ternaries (`?:`), `&&`/`||`, `??`, `.map()`, `.filter()`, `.reduce()`, `.find()`, `.some()`, `.every()`, `.includes()`, `.join()`, template literals, `async`/`await`, `try`/`catch`/`finally`.
- **Styling (`PingCSS`)**: Core Tailwind utility subset (`flex`, `flex-col`, `grid`, `gap-*`, `p-*`/`px-*`/`py-*`, `m-*`, `w-*`, `h-*`, `bg-*`, `text-*`, `rounded-*`, `border*`, `shadow-*`, `font-*`, `items-*`, `justify-*`).
- **Native Modules (`@pingnative/core`)**: Import lowercase `native` (`native.filesystem`, `native.secureStorage`, `native.fetch`, `native.device`, `native.battery`, `native.network`, `native.clipboard`, `native.dialog`, `native.notifications`, `native.filePicker`, `native.camera`, `native.microphone`, `native.audioPlayer`, `native.geolocation`, `native.bluetoothLE`, `native.biometrics`, `native.contacts`, `native.share`, `native.backgroundTask`, `native.permissions`, `native.haptics`).

## Unsupported / Web-Only Patterns in Native AOT

- **Imperative loops (`for`, `while`, `do`), `switch`, and `class` in third-party `node_modules` libraries**: Supported inside `crates/pingnative-compiler/src/js_aot.rs` for direct pure JS/TS/CJS package AOT compilation (including Phase 13.3 `Date`, shared mutable closures, `.bind()`, `arguments`, `?.`, `UnaryPlus`, `instanceof`/`in`, and `Ctor.prototype.*`); in TSX render bodies, prefer `.map()` / `.filter()` / `.reduce()` and conditional expressions.
- Dynamic `eval()`, `new Function()`, arbitrary runtime `require(variable)`, and server-only secret SDKs (`firebase-admin`, `new Razorpay({ key_secret })` -> `PING-E1306`) remain explicitly rejected in client AOT builds.
- Third-party NPM packages that directly mutate DOM (`document.createElement`, `getBoundingClientRect`, Canvas/WebGL libraries, CSS-in-JS runtime injectors) without native adapters are classified `WebOnly` / rejected with clear diagnostics.
- The Phase 13.5F browser-API additions (`requestAnimationFrame`, observers, media queries, computed style, and the portal placeholder) are synchronous/fixed-viewport preview shims only. They are not native AOT support; generated code reports `PING-E1301` until matching production lowerings are implemented. `performance.now()` is lowered to the native monotonic clock.

See also [docs/DEPENDENCY_ARCHITECTURE.md](docs/DEPENDENCY_ARCHITECTURE.md), [docs/NPM_COMPATIBILITY.md](docs/NPM_COMPATIBILITY.md), [docs/REACT_COMPATIBILITY.md](docs/REACT_COMPATIBILITY.md), and [docs/COMPILER_SUPPORT.md](docs/COMPILER_SUPPORT.md).
