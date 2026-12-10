# PingNative Phase 13.9B — M5.1 Primitive AOT Code Generation Report

- **Branch:** `impl/phase13-9b-m0-m1`
- **Previous Commit (M5.0):** `3a8de98`
- **Host Verified:** macOS ARM64 (`darwin-arm64`), Node `v26.13.1`
- **Status:** M5.1 complete; M5.2–M5.7 deferred pending review.

---

## 1. Implemented Changes

### Opt-in `--js-semantics=heap` Mode
- Added `JsSemanticsMode` (`#[default] Legacy`, `Heap`) and `ComponentIr.js_semantics` in `crates/pingnative-compiler/src/ir.rs`.
- Added `compile_tsx_with_semantics` and `compile_tsx_file_for_target_with_semantics` in `crates/pingnative-compiler/src/parser.rs` (re-exported from `crates/pingnative-compiler/src/lib.rs`).
- Added `--js-semantics=legacy|heap` flag parsing (rejecting unknown values) in `crates/pingnative-cli/src/main.rs` and `benchmarks/phase13_6/aot_worker/src/main.rs`.
- Updated `crates/pingnative-compiler/src/codegen.rs` to:
  - Emit `pingnative-js-runtime` dependency in generated `Cargo.toml` **only** when `JsSemanticsMode::Heap` is active (leaving `Legacy` crates untouched).
  - Dispatch JS bundle code generation to `emit_rust_js_bundle_heap` when `JsSemanticsMode::Heap` is active, emitting `compile_error!` on unsupported M5.2+ constructs rather than silently falling back to `Legacy`.

### Separate `undefined` & `===`/`!==` AST Representation
- Added `JsExpr::Undefined` in `crates/pingnative-compiler/src/js_aot.rs` (previously `undefined` was collapsed to `StateValue::Null` at parse time).
- Added `JsBinOp::StrictEq` and `JsBinOp::StrictNotEq` in `crates/pingnative-compiler/src/js_aot.rs` (previously `===`/`!==` were collapsed into `JsBinOp::Eq`/`NotEq`).
- Added scientific notation exponent scanning (`[eE][+-]?[0-9_]+`) to the JS lexer in `crates/pingnative-compiler/src/js_aot.rs` so literals such as `1e21` and `1e-7` lex accurately.
- Preserved `Legacy` behavior in `crates/pingnative-compiler/src/js_aot.rs` and `crates/pingnative-compiler/src/js_aot_emit.rs`.

### M5.1 Primitive Heap Codegen (`crates/pingnative-compiler/src/js_aot_heap.rs`)
- Generates statically compiled Rust functions invoking `pingnative_js_runtime`:
  - `JsValue::{Undefined, Null, Bool, Number, String}` (UTF-16 `JsString`).
  - `equality::{strict_equals, loose_equals, same_value}` (`===`, `!==`, `==`, `!=`, `Object.is`).
  - `typeof` (`"undefined"`, `"object"` for `null`, `"boolean"`, `"number"`, `"string"`, `"symbol"`).
  - `String(x)`, `Number(x)`, `Boolean(x)`, `isNaN(x)`, `Number.isNaN(x)`, `Number.isFinite(x)`.
  - `+` (string concatenation vs numeric addition), `-`, `*`, `/`, `%` (`number::remainder`), `**` (`number::exponentiate`), bitwise ops (`to_int32` / `to_uint32`), UTF-16 code-unit vs numeric `<`/`<=`/`>`/`>=`, unary `!`/`-`/`+`/`~`.
  - UTF-16 string properties/methods: `.length`, `.charCodeAt()`, `.codePointAt()`, `.charAt()`, `.slice()`, `.substring()`, `.indexOf()`, `.lastIndexOf()`, `.includes()`, `.startsWith()`, `.endsWith()`, `.trim()`, `.trimStart()`, `.trimEnd()`, `.toLowerCase()`, `.toUpperCase()`, and primitive array `.join()`.
  - Explicit `PING-E1310` diagnostics for M5.2+ constructs (objects, arrays, closures, collections, `try`/`catch`) with **no** silent fallback to `Legacy`.

---

## 2. M5.1 Acceptance & Production Baseline Results

### Dedicated M5.1 Standalone Binary Test
`cargo test -p pingnative-compiler --test aot_boundary m5_1_heap_primitives_compile_execute_and_audit_cleanly` — **PASSED**:
- Verified in a real compiled standalone native binary (`--js-semantics=heap`):
  - `undefined === null` -> `false`
  - `typeof undefined` -> `"undefined"`
  - `typeof null` -> `"object"`
  - `1 === 1.0` -> `true`
  - `NaN === NaN` -> `false`
  - `Object.is(NaN, NaN)` -> `true`
  - `Object.is(0, -0)` -> `false`
  - `"😀".length` -> `2`, `"😀".charCodeAt(0)` -> `55357`, `"😀".codePointAt(0)` -> `128512`
  - `String(1e21)` -> `"1e+21"`, `String(-0)` -> `"0"`, `String(1e-7)` -> `"1e-7"`
  - `Number("0x10")` -> `16`, `Number("12px")` -> `NaN`, `Number("  12  ")` -> `12`
- Verified `Cargo.toml` includes `pingnative-js-runtime` only in `Heap` mode and excludes `pingnative-compiler`.
- Verified M5.2+ object literal `{ a: 1 }` fails explicitly with `PING-E1310` in `Heap` mode.

### Phase 13.9B 29-Case Production Baseline Comparison
| Mode | Total | PASS | XPASS (vs legacy xfail.json) | XFAIL | REGRESSION (vs legacy xfail.json) | Explicit Diagnostics |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `--js-semantics=legacy` (default) | 29 | 6 | 0 | 23 | 0 | 1 |
| `--js-semantics=heap` (M5.1) | 29 | 3 | **9** (all 9 M1 cases) | 14 | 3 (`I2b`, `I7b`, `I7c` — M5.2+ object/closure constructs rejected with `PING-E1310`) | 16 |

All 9 M1 cases (`I3a_nan_strict_equality`, `I3b_int_float_equal`, `I4_undefined_vs_null`, `S1_utf16_length`, `S2_char_code_and_code_point`, `S3_code_unit_ordering`, `S4_slice_by_code_unit`, `N1_number_to_string`, `N2_string_to_number`) passed **9/9** in `--js-semantics=heap` against live Node `v26.13.1`.
Results recorded in `benchmarks/phase13_9b/baseline_results_heap_darwin.json` and `benchmarks/phase13_9b/baseline_results_darwin.json`.

---

## 3. Release Heap-Mode Binary Audit (`darwin-arm64`)
Built via `target/debug/pingnative build macos --app <tmp> --skip-typecheck --release --js-semantics=heap`:
- **Binary:** `pingnative_desktop` (`aarch64-apple-darwin` release)
- **Size:** `2,343,040` bytes
- **SHA-256:** `70e0d43c2aa23a9eceed5487e16d4f14b9df21537d636f94f9d38538f6ca0a88`
- **Cargo manifest:** `pingnative-js-runtime` present (`true`), `pingnative-compiler` absent (`false`)
- **Symbol & dynamic library audit (`otool -L`, `nm -gU`):** `0` forbidden hits (`WebKit`, `WKWebView`, `JavaScriptCore`, `Hermes`, `V8`, `IrNativeApp`, `eval_compiled_js_fn`, `eval_js_fn_in_frame`, `pingnative_compiler`); only Apple system frameworks linked.

---

## 4. Full Regression Suite Results (macOS ARM64)
- `cargo fmt --all -- --check`: **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings`: **Passed (0 warnings)**
- `cargo test --workspace`: **248 passed, 0 failed, 2 ignored** (`live_e2e_desktop_pay_with_razorpay_creates_real_order`, `macos_live_https_urlsession_post`), including all **116/116** `pingnative-js-runtime` tests and **6/6** `aot_boundary` tests
- `npm run build:ts`: **11/11** TypeScript packages built
- `npm test --workspaces --if-present`: **10/10** TypeScript tests passed
- `npm --workspace=my-app run build`: **13/13** Next.js routes built
- `node benchmarks/phase13_7/run_phase13_7_diff.mjs`: **7/7** parity, **1/1** diagnostic, **8/8** UI compiled
- `node benchmarks/phase13_8/run_phase13_8.mjs`: **3/3** core, **9/9** UI compiled & mounted, **7/9** interactive passed

### Platform Verification Note
All tests and binary audits above were executed on **macOS ARM64 (`darwin-arm64`)**. Windows, Linux, Android, and iOS CI/native executions were not run in this local macOS environment.
