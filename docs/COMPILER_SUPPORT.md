# PingNative Compiler Support & Diagnostics

## Pipeline Overview (`crates/pingnative-compiler`)
```
TSX Source ──► Lexer ──► Strict TSX Parser ──► Lowering (IR) ──► Rust AOT Codegen
                               │
                               ▼
                 Error Reporting (PING-E1001 .. E1007)
```
Generated AOT binaries reuse a shared `desktop_main_rs()` entrypoint for Windows and macOS (`codegen.rs`), resolving `public/` and `fonts/` relative to both the executable directory and macOS `.app/Contents/Resources`, while mobile targets (`android`, `ios`) emit C ABI hooks (`pingnative_init`, `pingnative_render_commands`, `pingnative_dispatch_event`, etc.).

## Supported TypeScript / JSX Constructs
- **Component Definitions**: Top-level `export default function App()`, named helper components with props, destructured arguments.
- **State Hooks**: `useState(initialValue)` (scalar, boolean, object, array literals), multiple state slots per component, custom hook extraction (`useCounter()`, etc.).
- **Lifecycle & Async**: `useEffect(() => { ... }, deps)`, `async function`, `await` expressions, `try { ... } catch (err) { ... }` error propagation, and chained async runtime calls across native targets (`Windows`, `macOS`, `iOS`, `Android`).
- **Expressions & Control Flow**: Ternary (`cond ? a : b`), logical `&&` / `||`, `.map(...)` JSX rendering with unique keys, arithmetic & comparison operators, template strings, object/array spread, arrow callbacks.
- **Event Handlers**: `onClick`, `onChange`, `onInput`, `onSubmit` bound to state updaters, async handlers, and router actions.
- **Zero-Warning Codegen**: Conditional `StateValue` and helper imports ensure generated AOT crates (`pingnative-app-aot`) compile with zero compiler warnings under `cargo clippy -- -D warnings`.

## Diagnostics (`PING-E1001` .. `PING-E1007`)
| Code | Summary | Explanation |
| :--- | :--- | :--- |
| `PING-E1001` | Top-level Syntax / Parse Error | Unrecognized JS/TS syntax or unclosed delimiter in source module. |
| `PING-E1002` | Unsupported Expression / Dynamic Call | Dynamic `eval`, prototype metaprogramming, or unsupported runtime reflection. |
| `PING-E1003` | Unsupported JSX Element / Fragment | Malformed JSX or unsupported DOM-specific intrinsic APIs outside supported UI tags. |
| `PING-E1004` | Unsupported TypeScript Annotation | Complex conditional/mapped utility types exceeding the subset supported by AOT lowering. |
| `PING-E1005` | Invalid Hook Usage | Hook called inside conditional blocks, loops, or unsupported nested scopes. |
| `PING-E1006` | Unresolved Import / Asset Path | Module import or static asset path cannot be resolved within project bounds. |
| `PING-E1007` | Code Generation Constraint | Statement or type construct cannot be lowered safely into static Rust AOT structs. |

## Remaining Compiler Limitations
- Complex third-party NPM React component libraries relying on mutable DOM refs (`document.getElementById`, raw CSS-in-JS DOM injection) are out of scope for native AOT without a native adapter.
- Class components (`class X extends React.Component`) and React context providers (`useContext` across arbitrarily deep external packages) require functional hook refactoring.
