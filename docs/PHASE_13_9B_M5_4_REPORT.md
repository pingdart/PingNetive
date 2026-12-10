# PingNative Phase 13.9B — M5.4 Production JavaScript Collections Integration Report

- **Branch:** `impl/phase13-9b-m0-m1`
- **Base Commit (M5.3):** `22534d1`
- **Host Verified:** macOS ARM64 (`darwin-arm64`), Node `v26.13.1`
- **Status:** M5.4 complete; M5.5–M5.7 deferred pending review. Automatic GC remains disabled (`auto_collect = false`) until M5.5.

---

## 1. Implemented Changes (`M5.4-001` – `M5.4-006`)

- **`Map` & `Set` Production Lowering (`crates/pingnative-compiler/src/js_aot_heap.rs`):**
  - Connected `new Map()` / `new Map(iterable)` and `new Set()` / `new Set(iterable)` to `Realm::new_map`, `new_map_from_iterable`, `new_set`, and `new_set_from_iterable`.
  - Lowered `.size` (`map_size` / `set_size`), `set`/`add` (returning receiver for chaining), `get`, `has`, `delete`, `clear`, `keys`, `values`, `entries`, and `forEach` (invoking M5.3 `Realm::call` with callback `thisArg`, closure captures, live mutation, and reentrancy).
  - Key/value matching uses `SameValueZero` in `pingnative-js-runtime` (preserving object/function/array `ObjectId` identity, distinguishing `"1"` vs `1`, treating `NaN` as equal to `NaN`, and normalizing `+0`/`-0`).
  - ES2025 Set combinators (`union`, `intersection`, `difference`, `symmetricDifference`, `isSubsetOf`, `isSupersetOf`, `isDisjointFrom`) emit explicit `Realm::set_unsupported_method` diagnostics.
- **`WeakMap` & `WeakSet` Lowering:**
  - Lowered `new WeakMap()`, `new WeakMap(iterable)`, `new WeakSet()`, `new WeakSet(iterable)`, `set`, `get`, `has`, `delete`, and `add` onto `Realm::weak_map_*` and `weak_set_*` (rejecting primitive keys/values with `TypeError`; non-registered `Symbol` weak keys remain unsupported; automatic weak-key reclamation is not claimed in production while `auto_collect = false`).
- **Iterators, `for...of`, Spread & Destructuring:**
  - Lowered `Iterator.prototype.next()` via `Realm::iterator_next_result` (`{ value, done }`, permanent exhaustion, live mutation during iteration).
  - Lowered `JsStmt::ForOf` and iterable array spread (`__ping_heap_open_iter` + `iterator_next`) across `Map`, `Set`, `Iterator`, `Array`, and `String`.
  - Implemented `emit_heap_bind_pattern` for array/object destructuring (including `for (const [k, v] of map.entries())`, defaults, and rest).
- **Scoping & `var`/`let`/`const` (`M5.4-008`):**
  - Added `is_var: bool` on `JsStmt::VarDecl` in `js_aot.rs` / `js_aot_emit.rs` (`Legacy` preserved).
  - In `js_aot_heap.rs`, `var` hoists to the enclosing function scope (`Undefined` at entry), `let`/`const` remain block-scoped with TDZ, and `for (let i = ...)` allocates a fresh per-iteration `Scope` while preserving outer parent chain depth.

---

## 2. Production AOT Differential Results (`M5.4-007` – `M5.4-008`)

### Phase 13.9B 29-Case Production Baseline
| Mode | Total | PASS | XFAIL | XPASS | REGRESSION | Explicit Diagnostics |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `--js-semantics=legacy` | 29 | 7 (24.1%) | 22 | 0 | 0 | 1 |
| `--js-semantics=heap` (M5.4) | 29 | **26 (89.7%)** | 3 | 0 | 0 | 2 |

- **Resolved M5.4 cases in Heap mode:** `C1_map_object_keys` (`"2"`), `C2_set_object_values` (`"2"`), `C3_map_key_types` (`"3/nan"`), and `C4_set_same_value_zero` (`"2"`), alongside all 9 M1 primitive cases, all 7 M5.2 object/array cases, all 3 M5.3 function/closure cases, `E2`, `R1`, and `R2`.
- **Remaining 3 Heap XFAILs (`benchmarks/phase13_9b/xfail_heap.json`):**
  - `M5.6` (1): `E1_unknown_method_throws` (`PING-E1310` compile-time rejection of `try/catch`).
  - `M6` (2): `R3_ref_object_alias_write`, `R4_ref_object_member_write`.

### Dedicated M5.4 Differential Test
- `cargo test -p pingnative-compiler --test aot_boundary m5_4_heap_collections_iterators_and_scoping_match_node`: **PASSED** against live Node `v26.13.1` (covering distinct object keys, object aliases, function/array keys, string vs number keys, `NaN`, `+0`/`-0`, insertion order, delete+reinsert, `for...of`, `forEach` with `thisArg` and live mutation, `Iterator.next()` exhaustion, `[...new Set(...)]`, `WeakMap`/`WeakSet`, per-iteration `for (let i = ...)` vs `for (var j = ...)`, and function hoisting).

---

## 3. Typechecked Release Binary & Performance Audit (`M5.4-009`)

Both modes compiled the identical typechecked TSX application (500-entry `Map` + `Set` insert/get loop, **without `--skip-typecheck`**) via `pingnative build macos --release --js-semantics=<mode>`, with 5 startup samples (`perf_probe`):

| Metric | `--js-semantics=legacy` | `--js-semantics=heap` |
| --- | ---: | ---: |
| TypeScript validation (`tsc`) | Passed (no `--skip-typecheck`) | Passed (no `--skip-typecheck`) |
| Build duration (`tsc` + release `rustc`) | 12,834 ms | 11,827 ms |
| Executable size (`pingnative_desktop`) | 2,893,744 bytes (2.76 MiB) | 2,605,488 bytes (2.48 MiB) |
| Full SHA-256 | `998566c666ff1516254435c7f89e5e62f47009d3f11fb5786b47205b0042678e` | `f075d9e367d097881df748f12b83667ca4f94d8d50b6e143e5adb0a9d004bbf2` |
| `pingnative-js-runtime` in `Cargo.toml` | `false` | `true` |
| `pingnative-compiler` in `Cargo.toml` | `false` | `false` |
| Forbidden symbols (`WebKit`, `WKWebView`, `JavaScriptCore`, `Hermes`, `V8`, `IrNativeApp`, `eval_*`) | `0` hits | `0` hits |
| Linked dylibs (`otool -L`) | 16 Apple system frameworks | 16 Apple system frameworks |
| Startup + 500-entry Map/Set loop (5 samples, µs) | 11,702 / 12,546 / 9,678 / 8,296 / 7,336 | 8,123 / 12,893 / 10,115 / 8,636 / 7,401 |
| Median startup + loop | 9,678 µs (9.68 ms) | 8,636 µs (8.64 ms) |
| Peak RSS (`/usr/bin/time -l`) | 16,728,064 bytes (15.95 MiB) | 17,285,120 bytes (16.48 MiB) |

---

## 4. Full Regression Verification (`M5.4-010`)

- `cargo fmt --all -- --check`: **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings`: **Passed (0 warnings)**
- `cargo test --workspace`: **251 passed, 0 failed, 2 ignored** (`live_e2e_desktop_pay_with_razorpay_creates_real_order`, `macos_live_https_urlsession_post`), including **116/116** `pingnative-js-runtime` tests and **9/9** `aot_boundary` tests.
- `npm run build:ts`: **11/11** TypeScript packages built.
- `npm test --workspaces --if-present`: **10/10** TypeScript tests passed.
- `npm --workspace=my-app run build`: **13/13** Next.js routes built.
- `node benchmarks/phase13_7/run_phase13_7_diff.mjs` (**Legacy**): **7/7** parity, **1/1** diagnostic, **8/8** UI compiled.
- `node benchmarks/phase13_8/run_phase13_8.mjs` (**Legacy**): **3/3** core, **9/9** UI compiled & mounted, **7/9** interactive passed.
- `node benchmarks/phase13_9b/run_baseline.mjs` (**Legacy**): **7 PASS, 22 XFAIL, 0 REGRESSION**.
- `node benchmarks/phase13_9b/run_baseline.mjs --js-semantics=heap` (**Heap**): **26 PASS, 3 XFAIL, 0 REGRESSION**.

### Platform Limitations
All checks and binary audits above were executed on **macOS ARM64 (`darwin-arm64`)**. Windows, Linux, Android, and iOS CI/native runs were not executed in this local macOS environment.
