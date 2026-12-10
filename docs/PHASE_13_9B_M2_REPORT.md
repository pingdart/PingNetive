# PingNative — Phase 13.9B.M2 Report: Native Object Heap and Reference Identity

**Status:** M2 implemented and verified on macOS (arm64 and x86_64); **submitted for review before M3.** Windows and Linux runs were not possible (no runner available here).
**Environment:** Darwin 25.6.0 arm64, rustc 1.99.1, Node v26.13.1. Base `799de09` (M1) on branch `impl/phase13-9b-m0-m1`. Commit `b666254` remains unrecovered; nothing here depends on it.
**Scope honoured:** M2 only. No garbage collector, no `Map`/`Set`/weak collections, no React or compiler changes, nothing wired to generated code. Not pushed or merged.

## 1. What was built

Extends the isolated `crates/pingnative-js-runtime` crate. Still **no production dependencies, `#![forbid(unsafe_code)]`, no `Rc`, and no interpreter, bytecode or `eval`.**

| Module | Contents |
|---|---|
| `handle.rs` | `ObjectId { index: u32, generation: u16, realm: RealmId }` (8 bytes, `Copy`), `RealmId`, `SymbolId`. Replaces M1's `ObjRef`. |
| `heap.rs` | `JsHeap`: generational slots, free list, object-count and byte limits, accounting, controlled deallocation, stale/foreign-handle detection, `HeapStats`. Shared (`&`) access only. |
| `object.rs` | `HeapObject`, `ObjectKind { Ordinary, Array, Function, Scope, Error }`, `ArrayData` (dense + sparse), `FunctionData`, `ScopeData`, `CodeId`. Private fields, crate-private mutators. |
| `property.rs` | `PropKey` (index / string / symbol, canonicalized), `Property`, `PropertyDescriptor`, and `PropertyMap` with JavaScript key ordering built into its structure. |
| `realm.rs`, `objects.rs`, `arrays.rs`, `functions.rs` | `Realm`: allocation, `[[Get]]`/`[[Set]]`/`[[Delete]]`/`[[DefineOwnProperty]]`, prototypes, extensibility, arrays, function objects, closure scopes, native calls, error construction. |
| `error.rs` | `Abrupt { Throw, Unsupported, InvalidHandle, MemoryLimit }`, `HeapError`, `MemoryLimit`, codes `PING-E1310/E1313/E1314/E1315`. |
| `trace.rs` | `Trace` trait: every holder of handles reports them to a visitor (preparation for M3). |

### Key design decisions

| Decision | Detail |
|---|---|
| **Handle layout** | 16-bit generation and 16-bit realm id keep `JsValue` at 16 bytes. A slot at generation `u16::MAX` is **retired** (never reused), so a handle can never be revived by wrap-around; the cost is ~16 bytes per 65,535 reuses of one slot. Realm ids wrap after 65,536 realms created in one process (two live realms colliding would defeat cross-realm detection; realms are few). |
| **Ownership** | `Realm` is `Send` and deliberately `!Sync` (checked by a test that fails to compile for a `Sync` type). Mutation takes `&mut Realm`, so exclusivity is compile-time enforced; sharing needs a `Mutex`. Native callbacks receive `&mut Realm`. |
| **No raw heap references leak** | `Realm` exposes `heap()` read-only; `JsHeap::get_mut` is crate-private. Forging an `ObjectId` is harmless because every use is validated. |
| **Five error channels** | `Undefined` / `Null` are values; `Throw` is a JavaScript exception; `Unsupported` is a feature PingNative lacks; `InvalidHandle` is an engine bug and is **never catchable**; `MemoryLimit` is a heap limit. `Realm::into_exception` converts `Unsupported` → `TypeError` (`PING-E1310`) and `MemoryLimit` → `RangeError` (`PING-E1314`) only on request. Nothing returns `Null` for an unsupported operation. |
| **Property order** | indices ascending (`BTreeMap`), then strings, then symbols, each in insertion order. Delete-then-reinsert moves a key to the end; reassigning keeps its position. |
| **Arrays** | Elements are `Option<JsValue>` (`None` = hole, distinct from `undefined`). Dense storage until a write lands >1024 past the dense end, then sparse (`BTreeMap`), so `a[2_000_000] = 1` charges ~80 bytes, not 32 MB. |
| **Functions** | A function object stores a `CodeId` and a closure `Scope`; bodies are static native Rust invoked through a registered `NativeDispatch` fn pointer. Identity is the `ObjectId`. Closures that share a `Scope` share bindings by reference; uninitialized bindings throw `ReferenceError` (TDZ). |
| **Limits** | `Limits { max_objects, max_bytes }` (defaults 16 M objects / 512 MiB). The check happens *before* mutating, so a refused push or property add changes nothing. |
| **GC preparation** | `Trace` enumerates prototype, property values, accessors, array elements, a function's environment and a scope's parent and bindings. Cycles are only edges. `Realm::free_object` is the controlled deallocation the collector will call. No collector exists. |
| **Spec-correct intrinsics** | `Function.prototype` has own `length` (0) and `name` (""); `Array.prototype` is an array. Found by comparing with Node's behaviour for `delete f.length; f.length`. |

## 2. Requirement traceability

| ID | Requirement | Status |
|---|---|---|
| M2-001 | `JsHeap`, `HeapObject`, `ObjectId`, generations, lookup, controlled deallocation, stale and cross-realm detection, no unsafe, no raw mutable refs | **Done** |
| M2-002 | Property read/write/delete, own checks, ordering, descriptors, enumerable, prototypes, cycles | **Done**; limits in section 5 |
| M2-003 | Arrays: identity, indexed access, length, `push`/`pop`/`shift`/`unshift`, sparse, holes vs `undefined`, nested | **Done**; limits in section 5 |
| M2-004 | Function identity, properties, closure scope references, code ids, aliases, equality, captured mutable bindings | **Done**; no automatic `prototype` object yet |
| M2-005 | Realm ownership, exclusive access, thread movement, callback ownership, isolation, invalid handles | **Done** (7 tests); Windows/Linux not run |
| M2-006 | Separate undefined/null/exception/unsupported/invalid-handle/memory-limit channels | **Done** |
| M2-007 | Tracing interface, cycles, allocation limits, no GC | **Done** |
| M2-008 | Node differential incl. randomized sequences | **Done**, section 3 |
| M2-009 | Measurements | **Done**, section 4 |
| M2-010 | Verification | **Done**, section 6 |

## 3. Differential testing against Node

`tests/object_differential.rs` runs the same operation sequences on `Realm` and on real JavaScript objects in strict mode and compares every observation. Operations: create object/array/function, alias, set, get, delete (strict), `in`, `hasOwn`, `defineProperty` with all flag combinations, `getOwnPropertyDescriptor`, `Object.keys`, `Reflect.ownKeys`, `===`, `setPrototypeOf` (incl. cycles), `preventExtensions`, `push`, `pop`, `shift`, `unshift`, `length` assignment (valid and invalid), and a state dump (kind, extensibility, prototype, length, keys, values). Keys include integer-like, non-canonical numeric strings (`"01"`, `"-1"`, `"1.5"`), `"4294967294"` (largest index), `"4294967295"`, `"length"`, and two symbols.

| Run | Sequences | Observations | Result |
|---|---|---|---|
| Scripted (alias, circular refs, ordering/delete/reinsert, holes vs undefined, sparse, array aliases and nesting, function identity/properties, descriptors/extensibility, prototype chains) | 9 | 133 | identical |
| Random, default (deterministic seeds 1–120, 220 ops each) | 120 | 27,120 | identical |
| Random, one-off search (`PN_DIFF_SEEDS=4000`, release) | 4,000 | 904,000 | identical |
| M1 primitive differential (kept passing) | — | 14,474 | identical |

**What it found:** the first run exposed a real bug — `Array.prototype.shift` on a non-extensible array must throw `TypeError` when an element has to move into a hole (and keeps earlier moves); the fast path did not. Fixed with the specification's element-by-element algorithm and a focused regression test whose expected values were taken from Node. (The intrinsic-prototype corrections in section 1 came from reasoning about `delete f.length` while writing the generator, not from a failing run.)

**The test can fail:** I temporarily changed the maximum array index from `2^32-2` to `2^32-1`; the random differential failed. Reverted and re-run green.

**Not covered by the differential (deliberately):** accessors (need native bodies; covered by 3 hand-written tests with the dispatcher), array elements with non-default attributes, `setPrototypeOf` on arrays, and `unshift` on non-extensible arrays. A passing differential is evidence for the tested operations only, not complete ECMAScript compliance.

## 4. Measurements

`cargo run --release -p pingnative-js-runtime --example measure_heap` (counting global allocator; best of 5). Microbenchmarks of this crate; the `StateValue` rows are the current runtime's model for contrast. Raw output: session `files/phase13_9b_m2/measure_heap.txt`.

### Per-object footprint (measured, 20,000 objects each)

| Object | Allocations | Bytes requested | Heap's own estimate |
|---|---|---|---|
| empty object | 1 | 228 | 208 |
| 1 property | 3 | 460 | 288 |
| 3 properties | 5 | 476 | 448 |
| 10 properties | 17 | 2,600 | 1,008 |
| empty array | 1 | 228 | 208 |
| array of 10 numbers | 1 | 388 | 368 |
| array of 1,000 numbers | 1 | 16,176 | 16,208 |
| function (`length`, `name`) | 8 | 531 | 368 |
| scope, 4 bindings | 2 | 345 | 272 |
| *`StateValue` object, 3 props (contrast)* | 4 | 638 | — |
| *`StateValue` object, 10 props (contrast)* | 11 | 652 | — |

### Timings (ns/op)

| Operation | ns |
|---|---|
| handle lookup `heap.get(id)` | 1.3 |
| get own property (3 props / 100 props) | 10.1 / 21.6 |
| get inherited (3 levels) / get missing (4-deep chain) | 24.5 / 25.0 |
| put existing property (3 props / 100 props) | 77.0 / 138.8 |
| *`StateValue::get_prop` (contrast)* | 5.4 |
| *`StateValue::clone`, 3 props (contrast; this is the cost of copy semantics)* | 115.2 |
| `new_object` / `new_array` | 35.8 / 41.4 |
| `new_object` + 3 puts | 331.8 |
| allocate + free (slot reuse) | 40.2 |
| `array_element` (dense) | 2.9 |
| put existing array index | 49.5 |
| `array_push` (amortized) / push+pop pair | 14.0 / 20.6 |
| shift+push, unshift+pop on a 100-element array (O(n)) | 40.7 / 51.4 |
| sparse write to a new index | 300.6 |

### Large graphs

| Graph | Objects | Build | Real bytes | Heap estimate | Trace all |
|---|---|---|---|---|---|
| linked list | 1,000,007 | 230 ms (230 ns/object) | 444.7 MiB (466 B/object) | 351.0 MiB | 43 ms (43 ns/object) |
| binary tree, depth 19 | 524,295 | 119 ms (227 ns/object) | 244.0 MiB (488 B/object) | 184.0 MiB | 10 ms (20 ns/object) |

### What the numbers say (and don't)
- **The heap's byte accounting underestimates real memory by about 25%** on large graphs (466 B actual vs 351 B estimated per list node), mainly `Vec` capacity slack. The byte limit is therefore approximate; M3 should recalibrate.
- **Property-heavy objects are expensive:** 10 properties cost ~2.6 KB and 17 allocations, about 4× the `StateValue` equivalent, because of `Vec` growth plus a hash index. Three-property objects are cheaper than `StateValue` (476 vs 638 B). Shapes or inline storage are an M7 candidate.
- **Writes are ~7× slower than reads** (no in-place fast path: `put` re-reads and re-validates the property several times). Not optimized in M2.
- **`new_function` allocates 8 times** because it rebuilds the `length`/`name` keys on each call; generated code would use interned keys. M7.
- **Copy semantics were not free:** cloning a 3-property `StateValue` costs 115 ns, whereas passing a handle is a `Copy`.
- The "trace all" figure is a **lower bound** for marking (sequential scan, no mark bits). At 43 ns/object, 8.3 ms (one 120 Hz frame) covers roughly 190,000 objects: relevant to the M3 pause-time risk.

## 5. Limitations and what is not implemented

| Item | Behaviour |
|---|---|
| Garbage collection | none; only explicit `free_object` and the limits |
| `Map`/`Set`/`WeakMap`/`WeakSet`, `Symbol` well-knowns, iterators, `Proxy`, BigInt | not implemented |
| `ToPrimitive` of objects (`valueOf`/`toString`) | reported `Unsupported`; so `==` between an object and a primitive is `Unsupported`, not guessed |
| Built-in methods on prototypes (`Array.prototype.map`, …) | absent; prototypes are empty apart from the properties listed above |
| Array elements with non-default attributes or accessors; non-writable `length` | `Unsupported` |
| `setPrototypeOf` of an array to an object with indexed properties | `Unsupported` (array mutators don't consult indexed prototype properties) |
| `push`/`unshift` past `2^32-1` | `RangeError` before mutating (ECMAScript mutates first) |
| `unshift` on a non-extensible array | throws `TypeError` before mutating (ECMAScript may partly mutate); excluded from the differential |
| `shift` on a non-extensible array longer than 1,000,000 | `Unsupported` |
| Automatic `prototype` object for non-arrow functions | not created |
| Call depth default (1000) | a proposal, **not** tied to measured native stack usage |
| Realm id wrap | after 65,536 realms in one process |
| Windows, Linux, Android, iOS runtime | not run |

## 6. Verification

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass, 0 warnings |
| `cargo test --workspace` (`PN_REQUIRE_NODE=1`) | **223 passed, 0 failed, 2 ignored** (161 before M2 + 62 new) |
| Runtime crate tests | **92**: 40 unit (`string` 12, `number` 6, `equality` 6, `value` 4, `heap` 7, `property` 5), 40 `realm_semantics`, 7 `ownership`, 2 `object_differential`, 1 `node_differential` (M1), 2 `architecture_boundary` |
| Phase 13.7 production AOT differential | 7/7 parity, 1/1 diagnostic |
| Phase 13.8 core parity | 3/3 |
| Nine-package matrix | **9/9 compiled, 9/9 mounted, 7/9 interactive** (unchanged) |
| `react-select` | fails — **genuine runtime failure** (keyboard selection) |
| `@floating-ui/react` | fails — **reference-harness failure** (`window is not defined` in the Node probe; native output unverified against a browser) |
| Production baseline (`benchmarks/phase13_9b`) | 29 cases: 6 pass, 23 expected-fail, **0 regressions** — unchanged (the heap is not connected) |
| TypeScript / Web | 11/11 builds, 10/10 tests, Next.js 13/13 routes |
| macOS release `.app` | **3,374,160 B, SHA-256 `43956abb…bf24` — byte-identical to before M1 and M2**; Apple system frameworks only; 0 forbidden strings (now also `JsHeap`, `ObjectId`); 0 `.js` files |
| New crate dependents | none (`cargo tree` shows no production dependencies; no crate depends on it) |

### Platform evidence

| Platform | Evidence |
|---|---|
| macOS arm64 (Darwin 25.6.0) | full suite above |
| macOS x86_64 (Rosetta) | runtime crate tests **92 passed** (`cargo test --target x86_64-apple-darwin`) |
| iOS simulator (`aarch64-apple-ios-sim`) | compiles, tests included (compile only) |
| `wasm32-wasip2` (32-bit `usize`) | library compiles (compile only; guards 32-bit assumptions) |
| Windows, Linux | **not run**: no runner is available in this environment. `.github/workflows/ci.yml` has `ubuntu-latest`, `macos-latest` and `windows-latest` jobs that will run `cargo test --workspace` (and so these tests) once pushed, but no authenticated CI result exists |
| Android, iOS device | not run |

Logs, result JSON, raw measurements and the binary audit are in the session folder `files/phase13_9b_m2/`.

## 7. Contracts carried into M3

- Every `ObjectId` holder implements `Trace`; the collector walks from roots through `HeapObject::trace`.
- `Realm::free_object` frees one object and makes all its handles stale; the generation protects against aliasing.
- Allocation limits bound growth until collection exists; they are estimates (see section 4).
- Roots to define in M3: module scopes, active call frames (including generated function locals and temporaries), React state, native-callback queues, pending requests, DOM handles, promise reactions, timers (M0 audit section 3, A4).

## 8. Review requests before M3

1. Accept the handle layout (16-bit generation with slot retirement, 16-bit realm id) or request 32-bit generation at the cost of a larger `ObjectId`.
2. Decide whether M3 should recalibrate byte accounting first (the ~25% underestimate) or only after real collection exists.
3. Decide whether to prioritise write-path and property-storage optimizations (section 4) before M3 or leave them for M7.
4. Windows and Linux runs: please run `cargo test -p pingnative-js-runtime` on those hosts (or push the branch to CI) before M3 if you want them as a gate.
