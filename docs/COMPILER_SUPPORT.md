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
- Full React / Next.js parity is **not claimed**: React Suspense / Server Components streaming, arbitrary `Proxy`/`eval`/`new Function()`, modal prompts (`alert`/`confirm`/`prompt`), and runtime CSS-in-JS layout fidelity remain unsupported in Native AOT and fail compilation explicitly with `PING-E1301` (for dynamic/unsupported browser APIs).
- Phase 13.6 & 13.7 add production Rust AOT lowerings (`pingnative_runtime::dom::DomTree`, `pingnative_runtime::browser::aot_*`, `__PingClosureTable` mark-and-sweep GC, and `PortalSpec` overlays in `PingEngine`) for `requestAnimationFrame`/`cancelAnimationFrame`/`performance.now()`, `ResizeObserver`, `IntersectionObserver`, `MutationObserver`, `matchMedia`, `getComputedStyle`, `getBoundingClientRect`, `getSelection()`, `document.createElement`/`createElementNS`/`getElementById`/`querySelector`/`querySelectorAll`, Element attributes/`classList`/`style`/`focus`/`blur`, `useLayoutEffect`, `forwardRef`, and `<Portal>`/`createPortal`. With these native DOM & observer primitives wired, all 8 pinned UI packages in `ui_matrix` (`react-hook-form`, `framer-motion`, `@tanstack/react-virtual`, `@radix-ui/react-dialog`, `@radix-ui/react-popover`, `@floating-ui/react`, `react-select`, and `@mui/material`) compile to standalone native binaries (`8/8`), while full third-party widget interaction parity requires ongoing interactive verification beyond compilation and initial mount/submit checks.
