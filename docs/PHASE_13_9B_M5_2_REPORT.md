# PingNative Phase 13.9B — M5.2 Production Object and Array Integration Report

- **Branch:** `impl/phase13-9b-m0-m1`
- **Base Commit (M5.1):** `b40b024`
- **Host Verified:** macOS ARM64 (`darwin-arm64`), Node `v26.13.1`
- **Status:** M5.2 complete; M5.3–M5.7 deferred pending review.

---

## 1. M5.1 Baseline Reconciliation (`M5.2-001`)

### Three Previously Passing Legacy Scenarios Not Passing in M5.1 Heap Mode
In M5.1 (`b40b024`), Legacy passed 6/29 while Heap passed 12/29 (9 new M1 cases + 3 existing cases), because 3 cases that passed in Legacy were explicitly rejected in M5.1 Heap mode with `PING-E1310` diagnostics (`diag:RUSTC_ERROR`):
1. `I2b_object_is_alias` — M5.1 deferred object literals to M5.2 (now **fixed & passing** in M5.2).
2. `I7b_closure_mutates_object` — Deferred to **M5.3** (closure environment capture/mutation).
3. `I7c_function_identity` — Deferred to **M5.3** (first-class function object identity).

### Remaining Non-Diagnostic Outcome
- `R3_ref_object_alias_write` (`XFAIL`, `outcome: VALUE`, `expected: "ref:7|n:1"`, `actual: "ref:0|n:1"`): compiled by the **M6** React `useRef` handler lowering in `parser.rs` (`HandlerActionIr`), not `js_aot_heap.rs`.

### Separate XFAIL Registries
- Legacy continues to use `benchmarks/phase13_9b/xfail.json` (`23` XFAILs).
- Heap mode now uses `benchmarks/phase13_9b/xfail_heap.json` (`10` remaining XFAILs after M5.2).

---

## 2. Implemented Changes (`M5.2-002` – `M5.2-007`)

- **AST & Parser Additions (`crates/pingnative-compiler/src/js_aot.rs`, `js_aot_emit.rs`):**
  - Added `JsExpr::UnaryDelete(Box<JsExpr>)` (previously `delete` was collapsed with `void`).
  - Added `JsArrayItem::Hole` (previously elided commas `[1, , 3]` were skipped instead of preserving holes).
  - Preserved `Legacy` behavior in `js_aot.rs` and `js_aot_emit.rs`.
- **Object & Array Heap Codegen (`crates/pingnative-compiler/src/js_aot_heap.rs`):**
  - Instantiates a `pingnative_js_runtime::Realm` per dispatch with `GcConfig { auto_collect: false, .. }` so automatic GC remains suppressed until M5.5 root tracking is established, while heap limits still bound allocations.
  - **Objects:** empty/literal/nested objects, computed property keys (preserving left-to-right evaluation), property shorthand, object spread (`{ ...src }`), property reads/writes/computed access/compound assignments (`+=`, `-=`, etc.), `delete obj.k` / `delete obj[k]`, `"k" in obj`, `obj.hasOwnProperty(k)`, `Object.keys`, `Object.values`, `Object.entries`, `Object.assign`, `Object.is`, and `===`/`!==` on `ObjectId` reference identity (no JSON/structural fallback).
  - **Arrays:** array literals, indexed reads/writes, `.length`, `.push`, `.pop`, `.shift`, `.unshift`, `.join`, `.slice`, `.concat`, `.indexOf`, `.includes`, `Array.isArray`, array spread (`[...arr]`), and sparse arrays with true holes vs explicit `undefined`.
  - **Boundary & Diagnostics:** `Object` and `Symbol` handles cannot cross the `StateValue` boundary (`PING-E1310`); M5.3+ closures, collections, and `try`/`catch` fail explicitly with `PING-E1310` without silent fallback to `Legacy`.

---

## 3. Production AOT Differential Results (`M5.2-008`)

### Phase 13.9B 29-Case Production Baseline
| Mode | Total | PASS | XFAIL | XPASS | REGRESSION | Explicit Diagnostics |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `--js-semantics=legacy` (default) | 29 | 6 (20.7%) | 23 | 0 | 0 | 1 |
| `--js-semantics=heap` (M5.2) | 29 | **19 (65.5%)** | 10 | 0 | 0 | 9 |

- **All 7 M5.2 object/array cases now pass in production heap binaries** (`I1_alias_mutation`, `I2_strict_equality_objects`, `I2b_object_is_alias`, `I5_array_alias_push`, `I5b_nested_alias_push`, `I6_circular_reference`, `I8_key_order`), alongside **all 9 M1 primitive cases** (`I3a`, `I3b`, `I4`, `S1`–`S4`, `N1`, `N2`), `E2_recursion_depth`, `R1_ref_primitive_persists`, and `R2_ref_survives_rerender`.
- **Remaining 10 Heap XFAILs (`xfail_heap.json`):**
  - `M5.3` (3): `I7a_closure_factory`, `I7b_closure_mutates_object`, `I7c_function_identity` (`PING-E1310` diagnostic).
  - `M5.4` (4): `C1_map_object_keys`, `C2_set_object_values`, `C3_map_key_types`, `C4_set_same_value_zero` (`PING-E1310` diagnostic).
  - `M5.6` (1): `E1_unknown_method_throws` (`PING-E1310` diagnostic).
  - `M6` (2): `R3_ref_object_alias_write`, `R4_ref_object_member_write`.

### Dedicated M5.2 Differential Test
- `cargo test -p pingnative-compiler --test aot_boundary m5_2_heap_objects_and_arrays_compile_execute_and_match_node`: **PASSED** against live Node `v26.13.1` (covering object aliases, strict equality & `Object.is`, property ordering, `delete` + reinsert, computed properties, object spread, `Object.assign`/`keys`/`values`, circular references, array aliases/`push`/`pop`/`unshift`/`shift`/`join`, sparse holes vs `undefined`, array spread, `hasOwnProperty`, `in`, and `Array.isArray`).

---

## 4. Typechecked Release Binary & Performance Audit (`M5.2-009`)

Both modes compiled the identical typechecked TSX application (1,000-object allocation + property read/write loop, **without `--skip-typecheck`**) via `pingnative build macos --release --js-semantics=<mode>`:

| Metric | `--js-semantics=legacy` | `--js-semantics=heap` |
| --- | ---: | ---: |
| TypeScript validation (`tsc`) | Passed (no `--skip-typecheck`) | Passed (no `--skip-typecheck`) |
| Build duration (`tsc` + release `rustc`) | 11,859 ms | 12,097 ms |
| Executable size (`pingnative_desktop`) | 2,643,824 bytes (2.52 MiB) | 2,483,296 bytes (2.37 MiB) |
| Full SHA-256 | `7f55aa87e917d6690708ccf611216a4b11c596c14a9bb78663c962411ce69cd6` | `e949e4230da6c13e6bf19e1de47a84dc50b8f8c430a113ba23681dc510bc9325` |
| `pingnative-js-runtime` in `Cargo.toml` | `false` | `true` |
| `pingnative-compiler` in `Cargo.toml` | `false` | `false` |
| Forbidden symbols (`WebKit`, `JavaScriptCore`, `Hermes`, `V8`, `IrNativeApp`, `eval_*`) | `0` hits | `0` hits |
| Linked dylibs (`otool -L`) | 16 Apple system frameworks | 16 Apple system frameworks |
| Startup + 1,000-object loop + first frame | 10,300 µs (10.30 ms) | 10,773 µs (10.77 ms) |
| Peak RSS (`/usr/bin/time -l`) | 16,695,296 bytes (15.92 MiB) | 17,170,432 bytes (16.38 MiB) |
| GC behavior | N/A | Auto-GC suppressed (`auto_collect = false`) pending M5.5 |

---

## 5. Full Regression Verification (`M5.2-010`)

- `cargo fmt --all -- --check`: **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings`: **Passed (0 warnings)**
- `cargo test --workspace`: **249 passed, 0 failed, 2 ignored** (`live_e2e_desktop_pay_with_razorpay_creates_real_order`, `macos_live_https_urlsession_post`), including **116/116** `pingnative-js-runtime` tests and **7/7** `aot_boundary` tests.
- `npm run build:ts`: **11/11** TypeScript packages built.
- `npm test --workspaces --if-present`: **10/10** TypeScript tests passed.
- `npm --workspace=my-app run build`: **13/13** Next.js routes built.
- `node benchmarks/phase13_7/run_phase13_7_diff.mjs`: **7/7** parity, **1/1** diagnostic, **8/8** UI compiled.
- `node benchmarks/phase13_8/run_phase13_8.mjs`: **3/3** core, **9/9** UI compiled & mounted, **7/9** interactive passed.
- `node benchmarks/phase13_9b/run_baseline.mjs` (Legacy): **6 PASS, 23 XFAIL, 0 REGRESSION**.
- `node benchmarks/phase13_9b/run_baseline.mjs --js-semantics=heap` (Heap): **19 PASS, 10 XFAIL, 0 REGRESSION**.

### Platform Limitations
All checks and binary audits above were executed on **macOS ARM64 (`darwin-arm64`)**. Windows, Linux, Android, and iOS CI/native runs were not executed in this local macOS environment.
