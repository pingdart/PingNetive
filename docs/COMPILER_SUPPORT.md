# PingCompiler Support Matrix (`crates/pingnative-compiler`)

*Updated after Phase 2 Task 1 compiler stabilization edits (`cargo check --workspace --all-targets` passed; `cargo test --workspace` pending local execution).*

## 1. Compiler Pipeline
```text
TSX Source (.tsx / .ts)
  -> Tokenizer (lexer.rs)
  -> Hand-written Recursive Descent Parser (parser.rs) + File Import Inliner
  -> Structured Diagnostics (PING-E1001 .. PING-E1007 with file:line:col)
  -> ComponentIr (StateHookIr, EventHandlerIr, ExprIr, JsxNodeIr)
  -> Target Optimizer (eval_const_bool / is_compile_time_unavailable for os.* & native.*.isAvailable())
  ├──► Live Interpreter (interpreter.rs -> RenderNode) for DesktopShellApp & Android Live UI Server
  └──► Rust Codegen (codegen.rs -> pingnative-app-aot crate) -> rustc/LLVM native binary (.so / .a / .exe)
```

## 2. Supported TypeScript & Expression Constructs
- Scalar literals (`i64`, `f64`, `bool`, `"string"`, `'string'`), negative numbers, unary `!` and `-`.
- Binary operators: `+`, `-`, `*`, `/`, `%`, `<`, `<=`, `>`, `>=`, `&&`, `||`, `===`, `!==` (mapped to `Eq`/`NotEq`), `==`, `!=`.
- String & literal array `.length` (`ExprIr::StrLen` / constant length folding).
- Ternary expressions `cond ? thenExpr : elseExpr`.
- Template literals `` `...${expr}...` `` in `className` and text.
- Local `const x = expr;` aliases (immutable derived expressions) and `const { ... } = os` / `const { ... } = native` destructuring.
- Top-level/imported constant arrays of plain objects (`Array<Record<string, Primitive>>`) for indexed property access and `.map((item) => <JSX />)`.
- `stor.get/getString/getNumber/getBool/has/set/remove/clear`.
- `os.<prop>` compile-time DCE + runtime reads.
- `native.<module>.isAvailable()` (and `native.<module>.getCapabilities()`): eliminates branches only when the module has no implementation (`is_compile_time_unavailable`); otherwise lowers to runtime `state.native_available("<module>")` so hardware/permission checks occur at runtime.
- `native.<module>.<method>(...)` action/query lowering, plus `const res = await native.<module>.<method>(...); setSlot(res);` lowered to `HandlerActionIr::NativeAsyncToSlot` (`state.native_call_async`).
- Scoped `fetch(...)` + `try/catch` pattern: `try { const r = await fetch(url); const d = await r.json(); setSlot(d); } catch (e) { setError(...); }` lowers to `NativeAsyncToSlot` (`fetch`) wired to a catch `EventHandlerIr` (`reject_event`).
- Controlled `<input value={slot} placeholder="..." type="password" onChange={(e) => setSlot(e.target.value)} />` lowered with `ExprIr::EventValue`, `input_slot`, `on_change`, and `on_submit` (inside `<form onSubmit={...}>`).
- Static multi-file local imports (`components/`, `models/`, `hooks/`) compiled/inlined into the entry `ComponentIr`.

## 3. Explicit Diagnostics (No Silent Skipping of Unsupported Flow)
| Diagnostic Code | Meaning |
| --- | --- |
| `PING-E1001` | `try`/`catch` outside async `fetch` lowering, or `finally`/`throw` |
| `PING-E1002` | `switch` statements are not supported yet in AOT |
| `PING-E1003` | `for` / `while` / `do` runtime loops are not supported yet (use literal/const `.map()`) |
| `PING-E1004` | Unsupported React hooks (`useEffect`, `useRef`, `useContext`, `useMemo`, `useCallback`, `useReducer`) |
| `PING-E1005` | Unsupported statement inside an event handler block |
| `PING-E1006` | Unexpected syntax inside component body (`parse_module`) |
| `PING-E1007` | Unsupported statement before `return (<JSX />)` in component render setup |

## 4. Remaining Limitations & TypeScript Integration Gap
1. **No integrated TypeScript compiler API (`tsc`) AST/type-checking yet**: The compiler currently uses a hand-written recursive descent parser (`parser.rs`) rather than embedding/invoking the official TypeScript compiler API at build time; users must run `tsc --noEmit` alongside PingNative builds.
2. **Still unsupported in AOT**: dynamic objects and mutable object/array `useState`, runtime `for`/`while` loops and dynamic array `.map()`, generic functions, closures capturing mutable locals, spread props (`{...props}`), arbitrary `.then()` chains, sequential multi-step async continuations beyond `fetch` -> `.json()` -> `setSlot`, and `useEffect`/`useRef`/`useContext`.
