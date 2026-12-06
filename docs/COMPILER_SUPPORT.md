# PingCompiler Support Matrix (`crates/pingnative-compiler`)

*Updated after Phase 4 stabilization (`cargo clippy --workspace --all-targets -- -D warnings` and `16/16` compiler tests passed).*

## 1. Compiler Pipeline
```text
TSX Source (.tsx / .ts)
  -> Tokenizer (lexer.rs: `...`, `??`, template literals, operators)
  -> Hand-written Recursive Descent Parser (parser.rs) + File Import Inliner
  -> Structured Diagnostics (PING-E1001 .. PING-E1007 with file:line:col)
  -> ComponentIr (StateHookIr, RefHookIr, EffectIr, EventHandlerIr, ExprIr, JsxNodeIr)
  -> Target Optimizer (eval_const_bool / is_compile_time_unavailable for os.* & native.*.isAvailable())
  ├──► Live Interpreter (interpreter.rs -> RenderNode) for DesktopShellApp & Android Live UI Server
  └──► Rust Codegen (codegen.rs -> pingnative-app-aot crate + pingnative-router) -> rustc/LLVM native binary (.so / .a / .exe)
```

## 2. Supported TypeScript & Expression Constructs
- Scalar & structured literals: `null`/`undefined` (`StateValue::Null`), `i64`, `f64`, `bool`, strings, arrays `[...a, b]`, objects `{ k: v, ...other, shorthand }` (`StateValue::Array` / `StateValue::Object`).
- Operators: unary `!`, `-`; arithmetic `+`, `-`, `*`, `/`, `%`; comparisons `<`, `<=`, `>`, `>=`; equality `===`, `!==`, `==`, `!=`; logical `&&`, `||`, nullish coalescing `??`; ternary `cond ? a : b`.
- Member/index & string/JSON helpers: `obj.prop`, `arr[idx]`, `.length` (`StateValue::len()` on both arrays and strings), `.trim()`, `.toLowerCase()`, `.toUpperCase()`, `.includes()`, `.startsWith()`, `.split()`, `JSON.parse()`, `JSON.stringify()`, and template literals `` `...${expr}...` ``.
- Order-preserving inline JSX text flattening across nested `<strong>`, `<span>`, `<b>`, `<em>`, `<i>`, `<code>`, `<small>` tags.
- Multi-argument `native.<mod>.<method>(k, v)` structured JSON serialization (`{"key": ..., "value": ..., "args": [...]}` — eliminating `"|"` collisions) and `await native.<mod>.<method>(...)` sequential async continuation lowering (`NativeAsyncToSlot`).
- Immutable functional array updates & rendering: `.map()`, `.filter()`, `.find()`, `.some()`, `.every()`, `.reduce()`, `.includes()`, `.join()`, plus dynamic JSX `{items.filter(...).map((item) => <Card key={item.id} ... />)}` and local `{ const ...; return ...; }` blocks in `useMemo` and callbacks.
- Hooks & React context: `useState(init)` + functional updater `setState(prev => ...)`, `useEffect` (mount, deps array, cleanup closure), `useRef` (`.current` read/write), `createContext` / `useContext` / `<Ctx.Provider value={...}>`, `useMemo`, `useCallback`, `useReducer`, and imported custom hooks (`hooks/useAuth.ts`, `hooks/useCounter.ts`).
- Router & media: `useRouter()` (`push`, `replace`, `back`, `canGoBack`), `useParams()`, `useSearchParams()`, `usePathname()`, dynamic `<Link href={...}>` (`on_click_nav`), `<img src={...}>` / `<Image src={...}>`, and inline `<svg viewBox="...">...</svg>`.
- Async / error handling / native bridge: sequential `async`/`await` continuation events (`ContEvent`), general `try`/`catch`/`finally` + `throw`, structured `fetch(url, { method, headers, body, timeoutMs })` + `.json()`/`.text()`, `stor.*`, `os.*` DCE, `native.<module>.isAvailable()` + `.getCapabilities()` + async native calls.

## 3. Explicit Diagnostics (No Silent Skipping of Unsupported Flow)
| Diagnostic Code | Meaning |
| --- | --- |
| `PING-E1001` | Malformed `try`/`catch` / unsupported async error construct |
| `PING-E1002` | `switch` statements are not supported yet in AOT |
| `PING-E1003` | `for` / `while` / `do` runtime loops are not supported yet (use `.map()`/`.filter()`/`.reduce()`) |
| `PING-E1005` | Unsupported statement inside an event handler block |
| `PING-E1006` | Unexpected syntax inside component body (`parse_module`) |
| `PING-E1007` | Unsupported syntax in component render setup (e.g., `class`, generator `yield`) |

*(Note: `PING-E1004` is no longer triggered for `useEffect`, `useRef`, `useContext`, `useMemo`, `useCallback`, or `useReducer` because those hooks now lower to IR.)*

## 4. Remaining Limitations & TypeScript Integration Gap
1. **No embedded `tsc` compiler API (`tsc`) AST/type-checking yet**: Run `tsc --noEmit` alongside PingNative CLI builds for full TypeScript type verification.
2. **Still unsupported in AOT**: runtime `for`/`while`/`do` loops (`PING-E1003`), `switch` (`PING-E1002`), classes/`yield` (`PING-E1007`), arbitrary closures mutating captured outer `let` variables across re-renders, JSX prop spread `{...props}`, and custom `.then()` promise adapters outside `async`/`await`.
