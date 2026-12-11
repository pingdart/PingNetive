# PingNative Compiler Support & Diagnostics

## Pipeline Overview
```
TS/TSX Source ──► Mandatory TypeScript API Pre-Check (@pingnative/compiler; --skip-typecheck to bypass)
                        │
                        ▼
               Rust Lexer & TSX Parser ──► Lowering (IR) ──► Rust AOT Codegen ──► LLVM Native Binary
                        │
                        ▼
           Diagnostics (PING-E0001..E0003, PING-E1000..E1007)
```
- **TypeScript Compiler API Pre-Validation (`packages/compiler/src/index.ts`, `crates/pingnative-cli/src/scanner.rs`)**: **Mandatory by default** during `pingnative compile`, `pingnative build`, and `pingnative check` whenever `tsconfig.json` is present (pass `--skip-typecheck` only to bypass explicitly). Uses `typescript` (`ts.createProgram` + `ts.getPreEmitDiagnostics` + AST traversal) to surface standard `TS*` type errors and AOT rules (`PING-TS001` classes, `PING-TS002` `eval`, `PING-TS003` unguarded `document.*`/`window.*`) before Rust codegen.
- **AOT Desktop & Mobile Targets (`crates/pingnative-compiler/src/codegen.rs`)**: Shared `desktop_main_rs()` emits zero-warning Rust entrypoints for `Windows`, `macOS`, and `Linux`, while `Android` and `iOS` targets emit C ABI hooks (`pingnative_init`, `pingnative_render_commands`, `pingnative_dispatch_event`, `pingnative_resolve_native_async`).

## Supported TypeScript / JSX Subset
- **Components, Virtualization & Hooks**: Function components (both imported components and local helper components in the same module) with destructured/typed props and **forwarded callback props** (`onSelect={() => ...}` / `onSelect={handler}`), **lazy virtualized containers** (`<VirtualList>`, `<VirtualGrid>`, `<SectionList>` with `data`/`sections`, `renderItem`, `renderSectionHeader`, `keyExtractor`, `estimatedItemSize`, `overscan`, `horizontal`, `columns`, `gap`, `onEndReached`, zero pre-instantiation), custom hooks (`use*`), `useState`, `useEffect` (with dependency arrays and unmount cleanup), `useRef`, `useReducer` (`StateStore` event-level update batching), `useMemo`, `useCallback`, and `createContext(defaultValue)` + `useContext(Ctx)` **including dynamic & nested `<Ctx.Provider value={...}>` subtree overrides**.
- **Routing & Navigation (`next/link`, `next/navigation`)**: `<Link href="...">`, `useRouter()`, `useParams()`, `useSearchParams()`, `usePathname()`.
- **Async & Native Bridge (`native.*`, `stor.*`, `os.*`)**: `async` functions, sequential `await`, `try { ... } catch (err) { ... } finally { ... }`, `throw`, and lowercase `native` calls (`native.filesystem.readFile`, `native.secureStorage.set`, `native.fetch.request` / `native.fetch.get`, `native.clipboard.write`, etc.).
- **Control Flow & Expressions**: Ternaries (`?:`), `&&` / `||`, nullish coalescing (`??`), template literals, `.map()` / `.filter()` / `.reduce()` / `.find()` / `.some()` / `.every()` / `.includes()` / `.join()`, string `.trim()`/`.includes()`/`.split()`, object/array spread, `key={...}` expressions, and event callbacks (`onClick`, `onChange`, `onSubmit`).

## Verified Compiler Diagnostics
### Rust Compiler (`crates/pingnative-compiler/src/{lexer.rs,parser.rs}`)
| Code | Source | Meaning in Compiler |
| :--- | :--- | :--- |
| `PING-E0001` | `lexer.rs` | Unterminated string literal |
| `PING-E0002` | `lexer.rs` | Unexpected character |
| `PING-E0003` | `parser.rs` | Unexpected token / missing expected token |
| `PING-E1000` | `parser.rs` | Generic JSX/TypeScript parse or lowering error |
| `PING-E1002` | `parser.rs` | Unsupported `switch` statement (use `if / else if / else`) |
| `PING-E1003` | `parser.rs` | Unsupported `for` / `while` / `do` loop (use `.map()`, `.filter()`, `.reduce()`) |
| `PING-E1005` | `parser.rs` | Invalid hook placement or unsupported statement construct inside event handler |
| `PING-E1006` | `parser.rs` | Unresolved relative import path |
| `PING-E1007` | `parser.rs` | Unsupported `class` or `yield` construct in Native AOT |

### TypeScript Semantic Pre-Check (`@pingnative/compiler`)
| Code | Meaning |
| :--- | :--- |
| `TS*` | Standard `tsc` type/semantic diagnostic reported by `ts.getPreEmitDiagnostics` |
| `PING-TS001` | Class declaration unsupported in Native AOT |
| `PING-TS002` | Dynamic `eval()` forbidden in Native AOT |
| `PING-TS003` | Unguarded browser `document.*` / `window.*` access warning |

## Explicit Limitations
- **Dynamic Code Execution (`eval()`, `new Function()`, `with`)**: PingNative compiles TypeScript/JavaScript ahead-of-time into native Rust/LLVM machine code with **zero embedded JavaScript VM, interpreter, or WebView**. Consequently, `eval()`, `new Function(...)`, `with`, and runtime string-to-code compilation are **architecturally unsupported** and fail explicitly at compile time (`PING-TS002` / `PING-E1301` / `PING-E1310`).
- **Heap-Mode Language Additions**: `Proxy` (`get`, `set`, `has`, `deleteProperty`, `apply` traps), `Reflect`, `function*` / `yield` / `yield*` generator state-machine lowering, and multi-file ES module circular/live bindings are supported in `--js-semantics=heap`.
- **React / Next.js & Browser Parity**: Full ECMAScript or browser DOM parity is **not claimed**: React Suspense / Server Components streaming, modal prompts (`alert`/`confirm`/`prompt`), `WeakRef`/`FinalizationRegistry`, `Atomics`/`SharedArrayBuffer`, and arbitrary runtime CSS-in-JS layout fidelity remain unsupported or partial and fail explicitly with diagnostics.
- Phase 13.6–13.8 add production Rust AOT lowerings (`pingnative_css::stylesheet`, `pingnative_runtime::dom::DomTree`, `pingnative_runtime::browser::aot_*`, `__PingClosureTable` mark-and-sweep GC, shared `__ping_js_call_method` dispatch with array mutation & `Object.assign` writeback, and `PortalSpec` overlays in `PingEngine`) for `CSSStyleSheet`/`<style>.sheet`, CSS variables/`@media`/pseudo-classes/transitions/`@keyframes`, W3C 3-phase capture/bubble DOM events (`Event`, `CustomEvent`, `KeyboardEvent`, `MouseEvent`, `PointerEvent`, `TouchEvent`, `FocusEvent`, `InputEvent`), `Promise`/`JSON`, `requestAnimationFrame`/`cancelAnimationFrame`/`performance.now()`, `ResizeObserver`, `IntersectionObserver`, `MutationObserver`, `matchMedia`, `getComputedStyle`, `getBoundingClientRect`, `getSelection()`, compound `*.Root`/`*.Trigger`/`*.Portal`/`*.Close` React state, `styled.<tag>` templates, `useLayoutEffect`, and `forwardRef`. In Phase 13.8 on `darwin-arm64` (`benchmarks/phase13_8/run_phase13_8.mjs`), `3/3` core CSS-in-JS/event parity probes and `9/9` installed UI packages compile & mount (`7/9` interactive passed; `@floating-ui/react` and `react-select` partial; `@mui/material` `createTheme` nested palette deepmerge partial).
