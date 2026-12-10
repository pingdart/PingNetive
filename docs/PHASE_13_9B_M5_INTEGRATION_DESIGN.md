# PingNative — Phase 13.9B M5.0: Production AOT Integration Architecture & Design

**Baseline:** Commit `70df057` on branch `impl/phase13-9b-m0-m1`.
**Scope:** M5.0 architecture audit, conversion/ownership/GC contracts, staged migration plan (`M5.0`–`M5.7`), and M4 documentation corrections.

---

## 1. Existing Compiler & Runtime Integration Audit

| Component | Location | Current Responsibility | Migration Boundary for Heap Mode (`--js-semantics=heap`) |
|---|---|---|---|
| `JsAotBundle` / `js_aot.rs` | `crates/pingnative-compiler/src/js_aot.rs` | Parses JS/TS modules, builds `JsFuncIr`, emits `__ping_js_dispatch_this_fn`, `__PingClosureTable`, `__PingJsEnv`, and `StateValue` runtime helpers. | Keep `legacy` mode untouched as temporary rollback path; add `JsSemanticsMode::Heap` codegen lowering for primitives/equality first (`M5.1`), then objects/arrays (`M5.2`), functions/closures (`M5.3`), collections (`M5.4`). |
| `js_aot_emit.rs` | `crates/pingnative-compiler/src/js_aot_emit.rs` | Emits Rust expressions/statements (`emit_js_expr_rust`, `emit_js_stmt_rust`) operating on `StateValue` and `__PingJsEnv`. | Parallel `JsSemanticsMode::Heap` expression/statement emitters calling `pingnative_js_runtime` (`JsValue`, `JsString`, `number`, `equality`) without silent fallback to `StateValue`. |
| `codegen.rs` | `crates/pingnative-compiler/src/codegen.rs` | Generates `NativeApp` (`init_state`, `render`, `dispatch`, `sync_effects`, `unmount_effects`) and writes standalone `Cargo.toml` (`emit_native_cargo_crate`, `emit_full_app_crate`). | Add `pingnative-js-runtime` dependency to generated `Cargo.toml` **only** when `js_semantics == JsSemanticsMode::Heap` (preserving zero dependency in `legacy` mode). |
| `StateValue` | `crates/pingnative-runtime/src/lib.rs` | 7-variant copy-semantics value (`Null`, `Int`, `Float`, `Bool`, `Text`, `Array`, `Object(BTreeMap)`). Conflates `undefined`/`null`, `int`/`float`, UTF-8 `String`, and copies objects on clone. | Stays on `RenderNode`, `Stor`, networking, and legacy `StateStore` slots; explicit boundary adapters convert `JsValue` ↔ `RenderNode`/host primitives only at IO/UI edges. |
| `StateStore` & `RuntimeHost` | `crates/pingnative-runtime/src/lib.rs` | Owns reactive slots, refs, effects, and `Arc<Mutex<BrowserHost>>`. | In heap mode, `StateStore` / generated app owns a `pingnative_js_runtime::Realm` (or `Mutex<Realm>` when shared across `render`/`dispatch`). |
| `BrowserHost` & React hooks | `crates/pingnative-runtime/src/browser.rs` | Stores `react_hooks: HashMap<String, Vec<StateValue>>`, `react_class_states_live`, DOM nodes, timers, microtasks, promises. | Hook slots and class states remain `StateValue` until `M6`; `M5.1`–`M5.5` migrate JS expressions, objects, functions, and collections first. |
| `ClosureTable` (`__PingClosureTable`) | `crates/pingnative-compiler/src/js_aot.rs` | Global `OnceLock<Mutex<__PingClosureTable>>` storing `(fn_id, Arc<Mutex<__PingJsEnv>>)` with packed `usize` tags in `StateValue::Text("__ping_fn__:...")`. | Replaced in `M5.3` by `Realm::new_function` + `Realm::new_scope` heap objects (`ObjectId` identity + `RootKind::Closure` GC roots). |
| Generated `Cargo.toml` | `crates/pingnative-compiler/src/codegen.rs` | Depends on `pingnative-css`, `pingnative-runtime`, `pingnative-renderer` (and `pingnative-router` for multi-route). | Conditionally adds `pingnative-js-runtime = { path = "..." }` in `--js-semantics=heap` builds. |

---

## 2. Staged Migration Roadmap (`M5.0`–`M5.7`)

| Milestone | Scope | Rollback / Isolation |
|---|---|---|
| **M5.0** | Architecture audit, ownership/boundary/GC/error contracts, CLI `--js-semantics=legacy|heap` design | Zero runtime behavior change |
| **M5.1** | Primitives (`Undefined`, `Null`, `Bool`, `Number`, UTF-16 `JsString`), `===`/`!==`, `==`/`!=`, `Object.is`, `SameValueZero`, `typeof`, numeric/string conversions, arithmetic, string methods | Opt-in `--js-semantics=heap`; `legacy` remains default |
| **M5.2** | Object & array allocation, `ObjectId` references, shared mutation, property order, sparse arrays, prototypes | Opt-in `--js-semantics=heap` |
| **M5.3** | `CodeId` dispatch, function identity, lexical `ScopeData` environments, closures | Opt-in `--js-semantics=heap` |
| **M5.4** | `Map`, `Set`, `WeakMap`, `WeakSet`, collection iterators, `forEach`, iterable init | Opt-in `--js-semantics=heap` |
| **M5.5** | Generated function `RootScope`, argument/local/temp/module/callback/promise roots, safe-point GC | GC disabled/restricted until all root contracts verified |
| **M5.6** | Catchable JS `Throw` unwinding, `Unsupported` (`PING-E1310`), `InvalidHandle` (`PING-E1313`), `MemoryLimit` (`PING-E1314`) | No silent `Null` fallback |
| **M5.7** | Full 29-case production differential & release binary audit | Promote `--js-semantics=heap` after all gates pass |

---

## 3. Ownership, Boundary & Conversion Rules

1. **Opt-in Compiler Mode (`--js-semantics=heap`)**:
   - `JsSemanticsMode::Legacy` (default during M5.0–M5.6) preserves existing `StateValue` codegen so all `247` workspace tests and UI probes remain green.
   - `JsSemanticsMode::Heap` (`--js-semantics=heap` in `pingnative` CLI & `aot-worker-136`, `CompileOptions::js_semantics`) emits `pingnative_js_runtime` calls. Unsupported operations in heap mode MUST fail compilation or emit explicit `Abrupt::Unsupported` diagnostics rather than silently falling back to `Legacy` semantics.
2. **No Silent Deep-Copy Across Boundaries**:
   - `ObjectId` handles must **never** be flattened into `StateValue::Object(BTreeMap)` copies inside JS execution.
   - `ObjectId` handles must **never** be serialized through `StateValue::to_json()` (attempting to serialize a heap object handle without explicit `JSON.stringify` rules is rejected or handled by explicit serializer).
3. **Explicit Host Conversion Contracts**:
   - **Renderer (`RenderNode`)**: Only primitive display text (`JsValue::to_string_primitive` / `number_to_string`), numeric layout props, booleans, and registered event callback `EventId`s cross into `RenderNode`.
   - **Networking / Storage / Filesystem / Native SDKs**: Explicit boundary marshaling converts `JsValue` primitives (and explicit plain-data DTOs) at the native call boundary; native SDKs never receive raw `ObjectId`s or hold heap references across threads.
4. **GC Root & Safe-Point Contracts (`M5.5` Gate)**:
   - Before automatic GC is enabled in generated heap-mode binaries, generated code must root: function arguments, locals, temporary expressions, module-level bindings (`RootKind::Module`), closure scopes (`RootKind::Closure`), returned objects (`RootScope`), native callbacks, event listeners (`RootKind::EventListener`), and pending promises (`RootKind::PromiseCallback`).
   - Until `M5.5` completes, `GcConfig::auto_collect` in generated apps remains disabled (`false`) or restricted to proven `RootScope`-protected safe points so no temporary or returned `ObjectId` can be collected prematurely.
5. **6-Channel Error Model**:
   - `Undefined`, `Null`, catchable JS `Abrupt::Throw`, `Abrupt::Unsupported` (`PING-E1310`), `Abrupt::InvalidHandle` (`PING-E1313`, never catchable by JS), and `Abrupt::MemoryLimit` (`PING-E1314`) remain strictly separated.

---

## 4. M4 Documentation & Audit Corrections

- **`NaN` Equality (`docs/PHASE_13_9B_M4_REPORT.md`)**: Corrected `NaN === NaN` wording. In ECMAScript, `NaN === NaN` is `false` (strict equality), whereas `SameValueZero(NaN, NaN)` (used by `Map` and `Set` keys) and `Object.is(NaN, NaN)` are `true`.
- **Custom Iterable & `IteratorClose` Status**: `collect_iterable_items` in `crates/pingnative-js-runtime/src/collections.rs` supports `Array`, `Map`, `Set`, `Iterator`, UTF-16 code-point `String`, and custom objects with a callable `.next()` method. Full `Symbol.iterator` lookup on arbitrary objects and `IteratorClose` on abrupt completion are deferred to `M5.4`.
- **Weak `Symbol` Keys**: Non-registered `Symbol` keys in `WeakMap`/`WeakSet` are currently unsupported and rejected with `TypeError` (object-only weak keys in M4).
- **Iterator Lifetime & Exhaustion**: `IteratorData::exhausted` becomes `true` permanently once `iterator_next` reaches `done: true` (`finish_iterator`), decrementing `active_iterators` on the target `Map`/`Set` and stopping `HeapObject::trace` from retaining the target collection.
- **Capacity Prediction & Auto-GC**: `PropertyMap` and collection `predict_*_growth` account for `hashbrown` 7/8 load-factor resizes (`(len + 1) * 8 >= cap * 7`), and `map_set`/`set_add`/`weak_map_set`/`weak_set_add` run auto-GC before `MemoryLimit` refusal while rooting transient arguments in `frame_roots`.
- **Benchmark Sample Size**: M4 `n=3` samples at `100k`/`1M` entries establish order-of-magnitude bounds only; higher sample counts (`>=20`) with warm-up are required before tail-latency (`P95`/`P99`) claims.
