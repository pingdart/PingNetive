# PingNative Phase 13.9B — M5.3 Production Functions and Closure Integration Report

- **Branch:** `impl/phase13-9b-m0-m1`
- **Base Commit (M5.2):** `76d3ff0`
- **Host Verified:** macOS ARM64 (`darwin-arm64`), Node `v26.13.1`
- **Status:** M5.3 complete; M5.4–M5.7 deferred pending review. Automatic GC remains disabled (`auto_collect = false`) until M5.5.

---

## 1. Implemented Changes (`M5.3-001` – `M5.3-007`)

- **IR & Parser Additions (`crates/pingnative-compiler/src/js_aot.rs`, `js_aot_emit.rs`):**
  - Added `JsFuncIr.is_arrow: bool` to distinguish arrow functions (lexical `this`) from `function` declarations/expressions (dynamic `this`).
  - Added `JsStmt::FnDecl { name: String, fn_id: usize }` so nested `function f() {}` declarations hoist to their enclosing scope and bind a single `ObjectId` per scope activation.
  - Added prefix `++` and `--` support to `parse_unary` in `js_aot.rs` (previously only supported as statements or postfix).
  - Preserved `Legacy` behavior in `js_aot.rs` and `js_aot_emit.rs`.
- **Native Function Objects, Lexical Scopes & Closures (`crates/pingnative-compiler/src/js_aot_heap.rs`):**
  - **Function objects & static native dispatch:** Emits `__ping_heap_dispatch` registered via `Realm::set_dispatcher`, invoking compiled Rust functions `__ping_js_heap_fn_{id}` via `CodeId(id)` and `Realm::call` (no interpreter, no bytecode VM). Each `new_function` allocation receives a distinct `ObjectId` with `name` and `length` own properties.
  - **Lexical scopes & TDZ:** Static `HeapScopeChain` resolves `(depth, slot)` pairs at compile time across function scopes, block scopes (`{ ... }`), and `for` loop scopes onto `Realm::new_scope`, `scope_initialize`, `scope_get`, and `scope_set` (throwing `ReferenceError` in TDZ).
  - **Closures & shared captures:** Returned closures, closure factories, nested closures, shared object/array captures, variable shadowing, and hoisted `FnDecl`s share heap `Scope` objects by `ObjectId`.
  - **Invocation & `this`:** Direct calls, alias calls, method calls (`this = recv`), lexical `this` in arrows, `.call()`, `.apply()`, `.bind()` (via sentinel `CodeId(u32::MAX)` bound-scope dispatch), recursion and mutual recursion (with `Realm::call` `max_call_depth` `PING-E1315` protection), default parameters, and `...rest` parameters.
  - **Evaluation order & error boundaries:** Left-to-right operand evaluation and compound assignment read-before-RHS (`obj.count += update()`). Automatic GC remains disabled (`GcConfig { auto_collect: false, .. }`) until M5.5; `Symbol`/`Object`/`Function` handles cannot cross `StateValue`, and M5.4+ features emit `PING-E1310` diagnostics.

---

## 2. Production AOT Differential Results (`M5.3-008`)

### Phase 13.9B 29-Case Production Baseline
| Mode | Total | PASS | XFAIL | XPASS | REGRESSION | Explicit Diagnostics |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `--js-semantics=legacy` | 29 | 7 (24.1%) | 22 | 0 | 0 | 1 |
| `--js-semantics=heap` (M5.3) | 29 | **22 (75.9%)** | 7 | 0 | 0 | 6 |

- **Resolved M5.3 cases in Heap mode:** `I7a_closure_factory` (`"3"`), `I7b_closure_mutates_object` (`"2"`), and `I7c_function_identity` (`"true/false"`) all pass, alongside all 9 M1 primitive cases and all 7 M5.2 object/array cases.
- **Note on Legacy baseline:** Fixing prefix `++`/`--` in `parse_unary` also caused `I7a_closure_factory` to XPASS in Legacy (`7 PASS, 22 XFAIL, 0 REGRESSION`, recorded in `benchmarks/phase13_9b/xfail.json`).
- **Remaining 7 Heap XFAILs (`benchmarks/phase13_9b/xfail_heap.json`):**
  - `M5.4` (4): `C1_map_object_keys`, `C2_set_object_values`, `C3_map_key_types`, `C4_set_same_value_zero` (`PING-E1310`).
  - `M5.6` (1): `E1_unknown_method_throws` (`PING-E1310`).
  - `M6` (2): `R3_ref_object_alias_write`, `R4_ref_object_member_write`.

### Dedicated M5.3 Differential Test
- `cargo test -p pingnative-compiler --test aot_boundary m5_3_heap_functions_closures_and_eval_order_match_node`: **PASSED** against live Node `v26.13.1` (covering independent closure factories, shared-scope closure pairs, function identity/aliasing, function properties, default & rest parameters, object/array mutation in closures, callbacks, block shadowing, mutual recursion, method `this`, arrow lexical `this`, `.call`/`.apply`/`.bind`, and `obj.count += sideEffect()` evaluation order).

---

## 3. Typechecked Release Binary & Performance Audit (`M5.3-010`)

Both modes compiled the identical typechecked TSX application (500-call closure accumulator loop, **without `--skip-typecheck`**) via `pingnative build macos --release --js-semantics=<mode>`, with 5 startup samples (`perf_probe`):

| Metric | `--js-semantics=legacy` | `--js-semantics=heap` |
| --- | ---: | ---: |
| TypeScript validation (`tsc`) | Passed (no `--skip-typecheck`) | Passed (no `--skip-typecheck`) |
| Build duration (`tsc` + release `rustc`) | 13,135 ms | 11,764 ms |
| Executable size (`pingnative_desktop`) | 2,663,376 bytes (2.54 MiB) | 2,483,296 bytes (2.37 MiB) |
| Full SHA-256 | `4033bdab7a927c005264c15df0996a21ebe475ca74ae9f715f6216a1bcd1dfa1` | `7a3568b2356c2464e58361a4d8ed79d7f354d64410c2cc054d59f824d472d4db` |
| `pingnative-js-runtime` in `Cargo.toml` | `false` | `true` |
| `pingnative-compiler` in `Cargo.toml` | `false` | `false` |
| Forbidden symbols (`WebKit`, `WKWebView`, `JavaScriptCore`, `Hermes`, `V8`, `IrNativeApp`, `eval_*`) | `0` hits | `0` hits |
| Linked dylibs (`otool -L`) | 16 Apple system frameworks | 16 Apple system frameworks |
| Startup + 500-call closure loop (5 samples, µs) | 14,997 / 11,579 / 9,053 / 7,814 / 6,937 | 14,113 / 10,266 / 9,353 / 7,716 / 7,061 |
| Median startup + loop | 9,053 µs (9.05 ms) | 9,353 µs (9.35 ms) |
| Peak RSS (`/usr/bin/time -l`) | 16,744,448 bytes (15.97 MiB) | 16,990,208 bytes (16.20 MiB) |

---

## 4. Full Regression Verification (`M5.3-009`)

- `cargo fmt --all -- --check`: **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings`: **Passed (0 warnings)**
- `cargo test --workspace`: **250 passed, 0 failed, 2 ignored** (`live_e2e_desktop_pay_with_razorpay_creates_real_order`, `macos_live_https_urlsession_post`), including **116/116** `pingnative-js-runtime` tests and **8/8** `aot_boundary` tests.
- `npm run build:ts`: **11/11** TypeScript packages built.
- `npm test --workspaces --if-present`: **10/10** TypeScript tests passed.
- `npm --workspace=my-app run build`: **13/13** Next.js routes built.
- `node benchmarks/phase13_7/run_phase13_7_diff.mjs`: **7/7** parity, **1/1** diagnostic, **8/8** UI compiled.
- `node benchmarks/phase13_8/run_phase13_8.mjs`: **3/3** core, **9/9** UI compiled & mounted, **7/9** interactive passed.
- `node benchmarks/phase13_9b/run_baseline.mjs` (Legacy): **7 PASS, 22 XFAIL, 0 REGRESSION**.
- `node benchmarks/phase13_9b/run_baseline.mjs --js-semantics=heap` (Heap): **22 PASS, 7 XFAIL, 0 REGRESSION**.

### Platform Limitations
All checks and binary audits above were executed on **macOS ARM64 (`darwin-arm64`)**. Windows, Linux, Android, and iOS CI/native runs were not executed in this local macOS environment.
