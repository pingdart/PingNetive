# PingNative Compiler Support & Diagnostics

## Pipeline Overview
```
TS/TSX Source ──► Optional TypeScript API Pre-Check (@pingnative/compiler)
                        │
                        ▼
               Rust Lexer & TSX Parser ──► Lowering (IR) ──► Rust AOT Codegen ──► LLVM Native Binary
                        │
                        ▼
           Diagnostics (PING-E0001..E0003, PING-E1000..E1007)
```
- **TypeScript Compiler API Pre-Validation (`packages/compiler/src/index.ts`)**: `validateAppTypeScriptSemantics` uses `typescript` (`ts.createProgram` + `ts.getPreEmitDiagnostics` + AST traversal) to surface standard `TS*` type errors and AOT warnings/errors (`PING-TS001` classes, `PING-TS002` `eval`, `PING-TS003` unguarded `document.*`/`window.*`) before invoking the Rust IR & LLVM AOT backend.
- **AOT Desktop & Mobile Targets (`crates/pingnative-compiler/src/codegen.rs`)**: Shared `desktop_main_rs()` emits zero-warning Rust entrypoints for `Windows`, `macOS`, and `Linux` (resolving bundled `public/` and `fonts/` from `exe_dir`, macOS `../Resources`, or Linux `../share/pingnative`), while `Android` and `iOS` targets emit C ABI hooks (`pingnative_init`, `pingnative_render_commands`, `pingnative_dispatch_event`, `pingnative_resolve_native_async`).

## Supported TypeScript / JSX Subset
- **Components & Hooks**: Function components with destructured/typed props, custom hooks (`use*`), `useState`, `useEffect` (with dependency arrays and unmount cleanup), `useRef`, `useReducer`, `useMemo`, `useCallback`, `createContext(defaultValue)` + `useContext(Ctx)` (static/default value lowering tested across all 6 targets).
- **Routing & Navigation (`next/link`, `next/navigation`)**: `<Link href="...">`, `useRouter()`, `useParams()`, `useSearchParams()`, `usePathname()`.
- **Async & Native Bridge (`native.*`, `stor.*`, `os.*`)**: `async` functions, sequential `await`, `try { ... } catch (err) { ... } finally { ... }`, `throw`, and native calls via lowercase `native` (`native.filesystem.readFile`, `native.secureStorage.set`, `native.network.fetch`, etc.).
- **Control Flow & Expressions**: Ternaries (`?:`), `&&` / `||`, nullish coalescing (`??`), template literals, `.map()` / `.filter()` / `.reduce()` / `.find()` / `.some()` / `.every()` / `.includes()` / `.join()`, string `.trim()`/`.includes()`/`.split()`, object/array spread, and event callbacks (`onClick`, `onChange`, `onSubmit`).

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
| `PING-E1005` | `parser.rs` | Invalid hook call (hook inside conditional/nested block) |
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
- Full React / Next.js parity is **not claimed**: dynamic `<Context.Provider value={...}>` subtree overrides, portals, React Suspense/Server Components streaming, mutable DOM refs, and third-party NPM React UI libraries requiring DOM APIs (`document.createElement`, `getBoundingClientRect`, CSS-in-JS runtime injection) are unsupported in Native AOT.
