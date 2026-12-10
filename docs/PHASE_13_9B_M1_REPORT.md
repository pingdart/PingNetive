# PingNative — Phase 13.9B.M1 Report: Primitive Values, Strings, Numbers, Equality

**Status:** M1 complete and verified on macOS arm64; **submitted for review before M2.** Cross-platform runs not performed.
**Environment:** Darwin 25.6.0 arm64, rustc 1.99.1, Node v26.13.1. M0 base `a9573a4` on branch `impl/phase13-9b-m0-m1` (from `design/phase13-9b` `11226da`, `recovery/phase13-9a` `0dd5d0e`, `26abb01`). Commit `b666254` remains unrecovered; nothing here depends on it.
**Scope honoured:** M0 and M1 only. No compiler, runtime-crate, React or generated-code changes. Nothing is pushed or merged.

## 1. What was built

New crate `crates/pingnative-js-runtime` (workspace member). **No production dependencies, `#![forbid(unsafe_code)]`, `Send + Sync` throughout, no `Rc`.** No crate depends on it yet, so production binaries cannot change.

| Module | Contents |
|---|---|
| `value.rs` | `JsValue { Undefined, Null, Bool, Number(f64), String(JsString), Symbol, Object(ObjRef) }` — 16 bytes. **No `PartialEq`**, so structural comparison cannot be reintroduced. No BigInt variant (unsupported until implemented). `typeof` (primitives), `ToBoolean`, `ToNumber`/`ToString` for primitives with explicit `ConversionError` for Symbols and objects. |
| `string.rs` | `JsString`: UTF-16 code-unit semantics. `length`, `charCodeAt`, `codePointAt`, `charAt`, `slice`, `substring`, `concat`, `indexOf`, `lastIndexOf`, `includes`, `startsWith`, `endsWith`, `trim*` (ECMAScript whitespace set), `isWellFormed`, code-unit ordering, `fromCodePoint`. Unpaired surrogates are preserved. ASCII strings stored as bytes; others as `u16`; representation is canonical so equality/hash are content-based. |
| `number.rs` | `Number::toString` (radix 10, spec layout), `StringToNumber` (strict grammar incl. `0x`/`0o`/`0b`, `Infinity`), `ToIntegerOrInfinity`, `ToInt32`, `ToUint32`, `%`, `**` (differs from `powf` at `±1`/`NaN`/`Infinity`), SameValueZero key normalization. |
| `equality.rs` | **Four separate operations:** `strict_equals`, `loose_equals`, `same_value` (`Object.is`), `same_value_zero`. Loose equality of object vs primitive goes through an `ObjectCoercion` trait that the realm implements in M2. |
| `handle.rs` | `ObjRef { index, generation }` (8 bytes, `Copy`), `SymbolId`. The heap itself is M2. |

### Equality table (tested, and cross-checked against Node)

| Operands | `===` | `Object.is` | SameValueZero |
|---|---|---|---|
| `NaN`, `NaN` | false | true | true |
| `+0`, `-0` | true | false | true |
| `1`, `1.0` | true | true | true |
| distinct equal-content objects | false | false | false |
| same object / same-generation handle | true | true | true |

## 2. Verification

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass, 0 warnings |
| `cargo test --workspace` (with `PN_REQUIRE_NODE=1`) | **161 passed, 0 failed, 2 ignored** (131 existing unchanged + 30 new) |
| New: unit tests | 27 (`string` 12, `number` 6, `equality` 5, `value` 4) |
| New: Node differential (`tests/node_differential.rs`) | **14,474 lines identical to Node v26.13.1** (see 2.1) |
| New: architecture boundary (`tests/architecture_boundary.rs`) | 2 — empty production dependency list, never depends on `pingnative-compiler`, `forbid(unsafe_code)` present |
| Phase 13.7 production AOT differential | 7/7 parity, 1/1 diagnostic |
| Phase 13.8 core parity | 3/3 |
| Nine-package matrix | **9/9 compiled, 9/9 mounted, 7/9 interactive** (unchanged) |
| React Hook Form / Radix Dialog / Radix Popover / MUI / Emotion / Framer Motion / TanStack Virtual | pass (7) |
| **`react-select`** | **fails — genuine runtime failure** (keyboard selection never changes `Selected`) |
| **`@floating-ui/react`** | **fails — reference-harness failure** (Node probe throws `window is not defined`; native output `bottom:60,98` is produced but unverified against a real browser) |
| Hook-state regression | pass |
| TypeScript | 11/11 builds, 10/10 tests (2 compiler + 8 core), Next.js 13/13 routes |
| Production baseline (`benchmarks/phase13_9b`) | 29 cases: 6 pass, 23 expected-fail, **0 regressions, 0 unexpected passes** — identical to the M0 baseline |
| macOS release `.app` | **3,374,160 B, SHA-256 `43956abb…bf24` — byte-identical to before M1**; Apple system frameworks only; 0 forbidden strings (now also checking `pingnative_js_runtime`); 0 `.js` files |

The two interactive failures are reported separately and are **not** affected by M1.

### 2.1 What the Node differential covers
One `node -` process evaluates the same generated case set as the Rust code; every case is compared line by line (Node is the sole source of expected values).

| Area | Cases |
|---|---|
| `Number::toString` | about 3,100 doubles: curated boundaries (`1e21`, `1e20`, `1e-6`, `1e-7`, `5e-324`, `MAX`, `2^53`, `0.1+0.2`, …), 1,500 random 64-bit patterns (incl. NaN payloads, subnormals), 800 decimal-like values, 800 integer and fractional values |
| `|0` / `>>>0` | same doubles (`ToInt32`/`ToUint32`) |
| `StringToNumber` | about 60 strings: whitespace/Unicode whitespace, signs, hex/octal/binary, `Infinity`, malformed literals, 400-digit input, `\u0663` (Arabic-Indic digit → NaN), unpaired surrogate |
| Equality | all 27×27 ordered pairs of 27 primitive values × `===`, `Object.is`, SameValueZero, `==` |
| Strings | 17 strings (emoji, Telugu, unpaired/reversed surrogates, whitespace sets) × `length`, `isWellFormed`, `charCodeAt`/`codePointAt` at −1…len+1, `slice`/`substring` over an 8×8 argument grid including `Infinity`/`NaN`, `trim*`, and for every string pair `<`, `concat`, and `indexOf`/`lastIndexOf`/`includes`/`startsWith`/`endsWith` over 5 position arguments |

**The test can fail.** I deliberately changed the `Number::toString` fixed-notation threshold from 21 to 20 digits; the differential test failed (panic on `1e20`). The change was reverted and the suite re-run green. (A first attempt at this check was invalid because the edit, test and revert ran in parallel; it was redone sequentially.)

If `node` is absent the test prints a notice and passes unless `PN_REQUIRE_NODE=1` is set (use that in CI). It ran only on this macOS host.

## 3. Measured memory and performance

From `cargo run --release -p pingnative-js-runtime --example measure` (counting global allocator for allocation figures; best of 7 tight-loop runs for timings). Microbenchmarks of the new crate against plain `std` equivalents; **not** comparable to the existing runtime, which has no equivalent operations. Raw output: session `files/phase13_9b_m0_m1/measure_final.txt`.

| Size | Bytes |
|---|---|
| `JsValue` | 16 |
| `JsString` handle | 8 |
| `ObjRef` | 8 |
| current `StateValue` (contrast) | 32 |

| Per string, 100,000 strings | Allocations | Bytes requested |
|---|---|---|
| 16 ASCII chars | 2 | 56 |
| 16 non-ASCII units | 2 | 72 |
| `String::from` (16 ASCII, reference) | 1 | 16 |

| Operation | ns/op | `std` reference |
|---|---|---|
| `strict_equals(Number, Number)` | 1.4 | — |
| `JsString ==` (16 ASCII) | 1.9 | `String ==` 1.6 |
| `JsString::new` (16 ASCII) | 50.7 | `String::from` 23.0 |
| `slice(2,10)` ASCII | 54.6 | `&str[2..10].to_string()` 26.6 |
| `slice(1,12)` wide | 61.5 | — |
| `concat` ASCII | 58.6 | `format!` 73.6 |
| `index_of` (wide, 5-unit needle) | 30.8 | — |
| `number_to_string(123.456)` | 172.9 | `f64` Display 68.0 |
| `number_to_string(1e21)` | 143.9 | — |
| `string_to_number("123.456")` | 20.6 | `str::parse::<f64>` 9.3 |

**Optimization applied during M1:** the first measurement showed `string_to_number` at 149.8 ns because it allocated a lossy copy and a normalizing string. Borrowing the ASCII text (`as_ascii_str`) and parsing directly when already well-formed reduced it to 20.6 ns; the Node differential still passes.

### Known costs (not fixed in M1)
- **`JsString` costs two allocations per string** (an `Arc` plus a boxed buffer) and is about 2× slower to construct than `String`. This keeps the handle at 8 bytes (so `JsValue` is 16). A single-allocation or small-string-inline layout is an M7 optimization; the public API will not change.
- `number_to_string` is about 2.5× slower than Rust's `Display` (string formatting round-trip through `{:e}`).
- `index_of` and friends are naive O(n·m).

## 4. Deviations, limitations and not-yet-implemented

| Item | Status |
|---|---|
| Crate name | `pingnative-js-runtime` (as requested); the design document said `pingnative-jsrt` |
| Case conversion, `normalize`, `localeCompare`, `padStart`, `at`, regexp, `split`, `replace` | not implemented |
| `Number.prototype.toString(radix)`, `toFixed`, `toPrecision`, `parseInt`, `parseFloat` | not implemented (`parseInt`/`parseFloat` are not `StringToNumber`) |
| Hex/octal/binary literals longer than 128 bits | accumulated in `f64`; last-ulp rounding may differ from Node (72-bit input is tested and matches) |
| `ToPrimitive` for objects | requires the M2 heap; expressed as the `ObjectCoercion` trait |
| BigInt, Symbol registry/well-knowns | unsupported (no `BigInt` variant; BigInt will be `PING-E1311`) |
| Cross-platform | differential and benchmarks run only on macOS arm64 |
| Production behaviour | **unchanged by design**: all 23 baseline expected-failures remain, binary is byte-identical |

## 5. Contracts carried into M2

- The realm is `Send`, accessed exclusively; no `Rc`; no JS on worker threads (M0 section 1.2).
- `ObjRef` equality is identity; a reused slot has a new generation, so a stale handle never equals a live object (tested).
- Equality functions are the only way to compare `JsValue`s.
- `ObjectCoercion` is the hook through which M2 supplies `ToPrimitive`.

## 6. Review requests before M2

1. Accept the `JsString` double-allocation trade-off for M1, or request the single-allocation layout now.
2. Confirm the Node differential is sufficient evidence for string/number semantics, or request additional areas before relying on it.
3. Confirm M2 scope: object heap and property maps (insertion-ordered, integer keys first), arrays, shared references, function objects, `ObjectCoercion` implementation, and the heap-side `typeof`.
4. Windows/Linux/Android/iOS regression for this crate is not done; decide whether to require it before M2 or at M7.
