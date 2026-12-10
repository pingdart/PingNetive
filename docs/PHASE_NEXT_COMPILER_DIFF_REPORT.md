# PingNative — Compiler Correctness & Automated Differential Testing Report

- **Base Commit:** `bbc2372` (`main`)
- **Host Verified:** macOS ARM64 (`darwin-arm64`), Node `v26.13.1`
- **Architecture:** Direct Rust/LLVM AOT (`--js-semantics=heap`), zero embedded JS engine, zero WebView, no runtime JS fallback.

---

## 1. Repository & Compiler Audit Summary

- `impl/phase13-9b-m0-m1` (M0–M4 and M5.0–M5.4) was merged into `main` at `bbc2372`.
- `--js-semantics=heap` previously covered primitives/UTF-16/numbers (M5.1), objects/arrays (M5.2), closures/lexical scopes (M5.3), and `Map`/`Set`/`WeakMap`/`WeakSet`/iterators (M5.4) — **26/29** on the Phase 13.9B baseline, while `--js-semantics=legacy` remained the default (`7/29`).
- **Identified Gaps Blocking TypeScript Business Logic (`processRecords` & Phase 2–4):**
  1. Missing Array higher-order methods in `js_aot_heap.rs`: `.filter()`, `.map()`, `.sort()`, `.reduce()`, `.forEach()`, `.find()`, `.findIndex()`, `.some()`, `.every()`, `.reverse()`.
  2. Missing `JSON.stringify()`, `JSON.parse()`, `console.log()`, and `Math.*` in `js_aot_heap.rs`.
  3. In-function TypeScript `interface` / `type` declarations in `js_aot.rs::parse_statement`.
  4. Missing unified `pingnative test` CLI runner and CI differential gate.

---

## 2. Implemented Compiler, CLI & CI Changes

### Compiler & Runtime Additions
- **`crates/pingnative-compiler/src/js_aot.rs`:** Added skipping for in-function TypeScript `interface` and `type` declarations in `parse_statement`.
- **`crates/pingnative-compiler/src/js_aot_heap.rs`:**
  - Added Array higher-order methods in `__ping_heap_method_call`: `filter`, `map`, `sort` (custom comparator & default UTF-16 order), `reduce` (with & without `initialValue`), `forEach`, `find`, `findIndex`, `some`, `every`, `reverse`, `values`.
  - Added pure-Rust `JSON.stringify` (with circular reference `TypeError` detection) and `JSON.parse` (building `Realm` heap objects/arrays/primitives).
  - Added `console.log`/`warn`/`error` and `Math.{abs, floor, ceil, round, trunc, sqrt, pow, max, min}`.

### Unified `pingnative test` CLI & Corpus
- **`crates/pingnative-cli/src/test_cmd.rs` & `main.rs`:** Implemented `pingnative test` supporting:
  - `--suite compiler|differential|all`
  - `--platform macos|linux|windows|android|ios|web|all`
  - `--native-only` (verifies zero `WebKit`/`JavaScriptCore`/`Hermes`/`V8`/`pingnative-compiler`/`IrNativeApp`)
  - `--report json|human`
  - `--js-semantics heap|legacy`
- **`tests/differential/corpus.json`:** Added 6 end-to-end TypeScript differential test cases including `ts_business_process_records` (the exact `interface Record` + `.filter().map().sort()` + `.reduce()` + `JSON.stringify()` acceptance test), `ts_json_parse_transform`, `ts_array_hof_pipeline`, `ts_closures_per_iteration_let`, `ts_collections_map_set_groupby`, and `ts_primitives_utf16_math`.
- **`.github/workflows/ci.yml`:** Added `cargo run -p pingnative-cli -- test --suite differential --platform <os> --native-only --report json` to `linux-native-and-web`, `macos-and-ios-simulator`, and `windows` jobs.

---

## 3. Compatibility Matrix & Verification Results

### `pingnative test --suite differential --platform all --report json`
| Platform | Cases | PASS | FAIL | UNVERIFIED_ON_HOST | Native-Only Clean |
| --- | ---: | ---: | ---: | ---: | --- |
| `macos` (host) | 6 | **6** | 0 | 0 | Yes (`0` JS engine / WebView hits) |
| `web` (Node `v26.13.1`) | 6 | **6** | 0 | 0 | N/A |
| `linux` | 6 | 0 | 0 | 6 | Requires Linux CI/runner |
| `windows` | 6 | 0 | 0 | 6 | Requires Windows CI/runner |
| `android` | 6 | 0 | 0 | 6 | Requires Android NDK/emulator |
| `ios` | 6 | 0 | 0 | 6 | Requires iOS Simulator runner |
| **Total** | **36** | **12** | **0** | **24** | — |

### Full Workspace Regressions (`darwin-arm64`)
- `cargo fmt --all -- --check`: **Passed**
- `cargo clippy --workspace --all-targets -- -D warnings`: **Passed (0 warnings)**
- `cargo test --workspace`: **251 passed, 0 failed, 2 ignored** (`live_e2e_desktop_pay_with_razorpay_creates_real_order`, `macos_live_https_urlsession_post`)
- `npm run build:ts`: **11/11** TypeScript packages built
- `npm test --workspaces --if-present`: **10/10** TypeScript tests passed
- `npm --workspace=my-app run build`: **13/13** Next.js routes built

---

## 4. Pending Tasks & Platform Limitations

- **M5.5–M5.7:** Automatic production GC (`auto_collect = true` with complete generated root frames), `try`/`catch`/`throw` exception lowering (`E1_unknown_method_throws`), and full six-platform Heap-mode parity.
- **M6 (React Heap Integration):** `R3_ref_object_alias_write` and `R4_ref_object_member_write` (`useRef` handler lowering in `parser.rs`).
- **Corpus Expansion:** Grow `tests/differential/corpus.json` beyond the initial 6 end-to-end cases toward the planned 3,300-case cross-category corpus.
- **Cross-Platform Runners:** Linux, Windows, Android, and iOS executions of `pingnative test` are wired into `.github/workflows/ci.yml` for Linux/macOS/Windows, and remain unverified locally on this `darwin-arm64` host; Android NDK and iOS Simulator differential runners remain to be wired.
