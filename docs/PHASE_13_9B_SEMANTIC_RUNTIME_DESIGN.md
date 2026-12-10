# PingNative — Phase 13.9B.0: JavaScript Semantic Runtime Design

**Status:** DESIGN PROPOSAL FOR REVIEW. Nothing in sections 3–12 is implemented.
**Baseline audited:** `recovery/phase13-9a` @ `0dd5d0e` (source `4777a9b`, based on `26abb01`), macOS arm64.
**Stage:** Phase 13.8 Advanced Alpha. Commit `b666254` (reported Phase 13.9) is unrecovered and unverified.
**Scope rule:** this phase changes documentation only. No compiler or runtime code was modified.

> **Superseded decisions (M0 review):** D3 (UTF-8 strings) is replaced by a `JsString` with UTF-16 code-unit semantics, and D8 (thread-confined `Rc` realm) is replaced by a `Send` realm with exclusive access and no `Rc`. Milestone numbering follows the approved roadmap. See `PHASE_13_9B_M0_AUDIT.md` sections 0, 1.2 and 3. Sections 3.2, 4.4, 11 and 15 of this document should be read with those amendments.

Every statement is labelled **[Measured]** (observed by running code), **[Code]** (read from source, file cited), or **[Proposed]** (design decision, not yet built).

---

## 0. Summary

PingNative's JavaScript values are Rust *value types*. `StateValue` is a cloneable enum whose objects and arrays are owned, deep-copied trees, and whose equality is the derived structural `PartialEq`. This cannot express JavaScript reference semantics, so production binaries compute wrong answers **silently** for aliasing, identity, `Map`/`Set`, property order and `undefined`.

The fix is not another special case. It is a general runtime: a native object heap with stable identity, a tracing garbage collector with weak semantics, identity-correct collections, and a code generator that emits calls into that runtime. It remains direct Rust/LLVM AOT, with no interpreter, bytecode evaluator, or embedded engine.

Recommended path: build the runtime as an isolated, unit-tested crate first (zero risk to the current pipeline), then migrate the emitter behind a flag, keeping the legacy path until the 9-package matrix and differential suite prove no regression.

---

## 1. Existing architecture audit

### 1.1 Value model [Code]

`crates/pingnative-runtime/src/lib.rs:48`:

```rust
#[derive(Debug, Clone, PartialEq)]
pub enum StateValue { Null, Int(i64), Float(f64), Bool(bool), Text(String),
                      Array(Vec<StateValue>), Object(BTreeMap<String, StateValue>) }
```

Consequences:

| Property | Current behaviour | JavaScript requirement |
|---|---|---|
| Object/array assignment | `clone()` deep-copies the tree | shared reference |
| `===` / `==` | derived structural `PartialEq` (`js_aot.rs` `__ping_js_binop`: `"==" => l == r`) | reference identity for objects |
| Property order | `BTreeMap<String,_>` sorts keys lexicographically | integer keys ascending, then insertion order |
| `undefined` | does not exist; `Null` is used for both | distinct from `null` |
| Numbers | `Int(i64)` and `Float(f64)` are distinct variants | one `Number` type; `1 === 1.0` |
| Functions | `Text("__ping_fn__:<packed>")` string tags | first-class objects with identity and properties |
| Builtins / DOM handles | `Text("__pn_builtin:…")`, objects carrying `__type` | host objects |
| Hidden state | magic keys `__type`, `__items`, `__map`, `__cls`, `__promise_id` inside user-visible property maps | internal slots |

A user string that happens to start with `__ping_fn__:` is indistinguishable from a function (`collect_fn_ids_from_value`, `browser.rs:2480`, scans every `Text`). The packed id is `((slot+1) << 20) | (fn_id & 0xF_FFFF)` (`js_aot.rs` `__ping_js_mk_cl`), so function ids above 1,048,575 are silently truncated.

### 1.2 Mutation model [Code]

Because values are copies, mutation is emulated by **write-back**: `obj.prop = v` clones the root variable, calls `with_prop`, and stores it back with `__ping_js_set` (`js_aot_emit.rs:126–215`). Array methods return `(result, Option<new_array>)` and the caller writes the array back (`__ping_js_call_method`, `js_aot.rs:10885`; `push` builds `__mut_wb`). Only access paths the emitter special-cases (`Var`, `Prop`, `Index`, a two-segment `Chain`) are handled; deeper chains emit an empty block (`chain_rs.push_str("}\n")`, `js_aot_emit.rs:~196`). An alias is a different copy, so a mutation through one name is invisible through another.

### 1.3 Closures and environments [Code]

`js_aot.rs:10180`. Closures live in a process-global `OnceLock<Mutex<__PingClosureTable>>`. Each is `(fn_id, Arc<Mutex<__PingJsEnv>>)` where `__PingJsEnv { vars: BTreeMap<String, StateValue>, parent }`. Variable access walks the parent chain, taking a `Mutex` lock and doing a string-keyed `BTreeMap` lookup per hop. The closure value handed to JS is `Text("__ping_fn__:<packed>")`.

### 1.4 Existing garbage collector [Code]

`__ping_js_gc_closures` mark-sweeps the *closure table only*. Roots are the union of:

- `BrowserHost::collect_live_fn_ids` (`browser.rs:545`): `raf_queue`, resize/intersection observers, `media_queries`, `pending_callbacks`, mutation observers, DOM listeners, `window_listeners`, promise reactions, `microtask_queue`, `timers`, `fn_props`, `react_hooks`, `react_class_states`;
- `StateStore` slots/refs via `StateRootsScope` (`browser.rs:1592`, `lib.rs:1377`);
- thread-local `__PING_ACTIVE_CLS` / `__PING_ACTIVE_ENVS` stacks.

Roots are *discovered by scanning strings for the `__ping_fn__:` prefix*. Collection triggers when `free.is_empty() && slots.len() >= 128` inside closure creation. Plain objects and arrays are not collected by tracing; they are Rust-owned and freed by `Drop`. This is why the 1,000-frame and 5,000-closure stress tests bound only the closure table (`mid <= 32`, `end <= mid`).

### 1.5 React state and hook storage [Code]

Two parallel stores:

1. **IR path** — `StateStore { slots: Vec<StateValue>, refs: Vec<StateValue>, effects: Vec<EffectSlotState> }`. Effect dependency change is `new_deps != old_deps.as_slice()` (`lib.rs:844`), i.e. *structural*.
2. **AOT-JS path** — `BrowserHost.react_hooks: HashMap<String, Vec<StateValue>>` keyed by a frame-key string, plus `react_class_states`. `aot_react_use_ref` returns `vec[slot].clone()` (`browser.rs:~1775`), a copy of the ref object. How `ref.current = x` persists across renders therefore depends on separate write-back paths, which this document did not audit.

Real React uses `Object.is` for dependency arrays and state bail-out. Structural comparison under-fires effects (a fresh object with equal content does not re-run) and over-bails state updates.

### 1.6 Native bridge serialization [Code]

`StateValue::to_json` / `parse_json` (`json.rs`) is the bridge format for `native.*`, fetch, storage and the Android/iOS/Windows hosts. Identity is irrelevant there (JSON is a copy by definition), which is what makes a staged migration feasible (section 10).

### 1.7 Measured behaviour of production binaries [Measured]

Probes were compiled through `aot-worker-136` into real native binaries (`binaryExecuted: true`, `evaluatorExcluded: true`) and compared with Node `v26.13.1`. Temporary probe files were deleted; no repository files changed.

| Probe | Node | PingNative binary | Silent? |
|---|---|---|---|
| `const a={id:1}; const alias=a; alias.id=5; a.id` | `5` | `1` | yes |
| `a === alias` (after mutation) / `a === b` (equal content) | `true` / `false` | `false` / `true` | yes |
| `new Map()`; `m.set(a,…); m.set(b,…); m.size` | `2` | *(empty)* | yes |
| `new Set()`; `s.add(a); s.add(b); s.size` | `2` | *(empty)* | yes |
| `arr2 = arr; arr2.push(2); arr.length` | `2` | `1` | yes |
| `Object.is(a, alias)` | `true` | `false` | yes |
| `s={list:[1]}; o=s; o.list.push(2); s.list.length` | `2` | `1` | yes |
| `Object.keys({b:1,a:2,10:"x",2:"y"})` | `2,10,b,a` | `10,2,a,b` | yes |
| `undefined === null` / `typeof undefined` | `false` / `undefined` | `true` / `object` | yes |
| `1 === 1.0` | `true` | `false` | yes |
| `NaN === NaN` | `false` | `true` | yes |
| closure factory `mk=()=>{let n=0;return()=>++n}; c=mk(); c();c(); c()` | `3` | *no output at all* | yes |
| `{n:0}` mutated through an arrow function closure | `2` | `2` | — (works) |
| function identity `f===g` / `f===function(){}` | `true` / `false` | `true` / `false` | — (works) |

All failures are silent: no diagnostic, wrong or empty output. This directly contradicts the project rule "no silent unsupported behaviour" and is the justification for treating this as foundational work.

Production `Map`/`Set` are absent: `js_aot_emit.rs` has no `"Map"`/`"Set"` branch in `JsExpr::New` (it falls through to a generic `__cls` object), and the production runtime template contains no `__items`/`__map` handling. The preview evaluator does implement them (`js_aot.rs:8085–8115`, `9187–9270`) but with `uniq.contains` structural equality and `display()`-stringified keys (so `1` and `"1"`, or any two equal-JSON objects, collide).

---

## 2. Gap analysis

| # | Capability | Status | Evidence |
|---|---|---|---|
| G1 | Reference identity / aliasing | Missing | 1.7 |
| G2 | Equality functions (`===`, `Object.is`, SameValueZero) | Wrong (structural) | 1.1 |
| G3 | `undefined` vs `null` | Missing | 1.7 |
| G4 | Single `Number` type, IEEE equality | Wrong | 1.7 |
| G5 | Property order | Wrong | 1.7 |
| G6 | `Map` / `Set` (production) | Missing | 1.7 |
| G7 | `WeakMap` / `WeakSet` | Missing (no code) | grep: no matches in `crates/` |
| G8 | Object/array tracing GC | Missing (closures only) | 1.4 |
| G9 | Function objects with properties | Partial (`fn_props` string-keyed side table) | `browser.rs:418` |
| G10 | Closure capture by reference, fast access | Name-keyed, mutex-locked, copy-in-copy-out | 1.3 |
| G11 | `Object.is`-based hook deps / bail-out | Structural | 1.5 |
| G12 | Errors | Thread-local `PENDING_AOT_THROW`; many paths return `Null` | `browser.rs:1557–1570` |
| G13 | Unsupported operations | Often silent | 1.7 |
| G14 | UTF-16 string semantics | UTF-8 `String`; `chars().count()` | `lib.rs:100–126` |
| G15 | Proxy, generators, iterators, Symbol, BigInt | Missing / `new Proxy` rejected `PING-E1301` | `js_aot.rs:2651` |

---

## 3. JavaScript value representation [Proposed]

New crate **`pingnative-jsrt`** (no dependencies, `#![forbid(unsafe_code)]` initially). `StateValue` remains the IR/bridge/render type (section 10).

```rust
/// 16 bytes. Deliberately NOT `PartialEq`: every comparison must call an explicit
/// spec function, so the compiler finds each structural-equality assumption during migration.
#[derive(Clone)]
pub enum JsValue {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),            // single numeric type; -0 and NaN preserved
    String(JsStr),          // see 3.2
    BigInt(Rc<BigIntBox>),  // see 3.3
    Symbol(SymbolId),
    Object(ObjRef),         // arrays, functions, Map, Set, Promise, host objects…
    Empty,                  // INTERNAL ONLY: array hole / TDZ marker; never escapes to user code
}

pub fn strict_equals(a: &JsValue, b: &JsValue) -> bool;     // ===
pub fn loose_equals(rt: &mut Realm, a: &JsValue, b: &JsValue) -> Result<bool, Thrown>;
pub fn same_value(a: &JsValue, b: &JsValue) -> bool;        // Object.is
pub fn same_value_zero(a: &JsValue, b: &JsValue) -> bool;   // Map/Set/includes
```

### 3.1 Numbers
Single `f64`. This removes the `Int`/`Float` split (G4). Loop counters remain cheap in LLVM; integer fast paths can be added later as an internal optimisation that is not observable. Risk: code that currently relies on `Int` formatting (`display()` prints `1` for `Int(1)`) needs a spec-correct `Number::toString`.

### 3.2 Strings
Recommendation: `JsStr = Rc<str>` (UTF-8) for phase 1, with documented deviations for non-BMP `length`/index semantics (G14). The renderer, CSS and DOM layers are UTF-8 today; moving to `Rc<[u16]>` immediately would touch all of them without helping identity. Revisit in M7. **Decision D3.**

### 3.3 BigInt
Not required for identity. Proposal: M1 parses `BigInt` literals and emits a compile-time diagnostic `PING-E1311` until an implementation is chosen (own implementation or `num-bigint`). **Decision D4.**

### 3.4 Symbols
`SymbolId(u32)` into a realm table with description; well-known symbols (`Symbol.iterator`, `toPrimitive`, `hasInstance`) pre-registered. Required before iterators/Proxy; deferred to M7 but keys are designed to support them now (`PropKey::Symbol`).

---

## 4. Native object heap [Proposed]

### 4.1 Handles

```rust
#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub struct ObjRef { index: u32, generation: u32 }   // 8 bytes, Copy

pub struct Heap {
    slots: Vec<Slot>,
    free: Vec<u32>,
    live: usize,
    bytes_since_gc: usize,
    gc_threshold: usize,
}
struct Slot { generation: u32, marked: bool, obj: Option<Box<JsObject>> }

pub struct JsObject {
    pub proto: Option<ObjRef>,
    pub props: PropertyMap,
    pub extensible: bool,
    pub kind: ObjectKind,
}

pub enum ObjectKind {
    Ordinary,
    Array(Vec<JsValue>),                 // dense; holes = JsValue::Empty; sparse fallback to props
    Function(FunctionData),              // code index, captured Env, this-mode, home object
    BoundFunction { target: ObjRef, this: JsValue, args: Vec<JsValue> },
    Scope(Scope),                        // closure environment; never visible to JS
    Map(OrderedTable), Set(OrderedTable),
    WeakMap(WeakTable), WeakSet(WeakTable),
    Promise(PromiseState),
    Error, Date(f64), RegExp(Box<RegExpData>),
    ArrayBuffer(Vec<u8>), TypedArray(TypedArrayData),
    Host(HostObject),                    // DOM node, CSSStyleSheet, observers: stable native id
    Proxy(ProxyData),                    // reserved; not implemented until M7
}
```

`generation` is bumped when a slot is freed and reused. A stale `ObjRef` held by a buggy host table fails `heap.get(r)` instead of aliasing a new object (G1 safety net). Debug builds assert; release builds throw a catchable internal error.

### 4.2 Property maps and ordering (G5)

```rust
pub enum PropKey { Index(u32), Atom(AtomId), Symbol(SymbolId) }   // atoms interned in the realm
pub struct PropertyMap { /* insertion-ordered; linear scan ≤8, hash index above */ }
pub struct Property { value: JsValue, flags: u8 /*writable|enumerable|configurable*/, accessor: Option<(Option<ObjRef>, Option<ObjRef>)> }
```

`OwnPropertyKeys` is produced per spec: ascending integer keys, then string keys in insertion order, then symbols. Descriptors, getters/setters, `Object.defineProperty`, `freeze`, `seal` are representable from day one. Hidden classes ("shapes") and inline caches are a later optimisation behind the same API (see risk R1).

### 4.3 Alternatives considered

| Option | Identity | Cycles | Weak refs | Cost | Verdict |
|---|---|---|---|---|---|
| `Rc<RefCell<Obj>>` | yes | **leaks** | needs `Weak` + cycle collector | simple; `RefCell` borrow panics on re-entrancy | rejected: cycles are ubiquitous (DOM ↔ closure ↔ React) |
| `Arc<Mutex<Obj>>` (status quo for envs) | yes | leaks | hard | lock per access | rejected |
| **Arena + generational index, non-moving mark-sweep** | yes | collected | natural (ephemerons) | one indirection per access; no pointer chasing hazards | **recommended** |
| Moving/copying GC | yes | collected | yes | needs precise stack maps; Rust cannot track raw pointers safely | rejected (requires `unsafe`, fights Rust) |
| Conservative stack scan | yes | collected | awkward | unsound with LLVM optimisations | rejected |

### 4.4 Threading assumption [to verify in M0]
The realm is thread-confined (`Rc`, no `Send`) and reached through a thread-local "current realm" like the existing `ACTIVE_HOST` pattern. Native async work (HTTP, sockets) completes on other threads today; its results must be marshalled to the realm thread as `StateValue`/JSON and turned into heap values there. M0 must confirm no JS-visible callbacks run off the realm thread.

---

## 5. Environments and closures [Proposed]

Variables are resolved **at compile time** to `(scope depth, slot index)`; no names at runtime.

- A variable captured by an inner function lives in a heap `Scope { slots: Vec<JsValue>, parent: Option<ObjRef> }`.
- A variable never captured lives in the function's shadow-stack frame (section 6.2).
- `let`/`const` per-iteration bindings and TDZ use `JsValue::Empty`.
- A function object stores `(code_index, env: Option<ObjRef>)`. `fn_props` side table disappears into the function's own `PropertyMap` (G9). Function identity is its `ObjRef`.
- Code is a static table in the generated crate: `static CODE: [CodeFn; N]` with `type CodeFn = fn(&mut Realm, this: &JsValue, args: &[JsValue], env: Option<ObjRef>) -> Completion`. The 20-bit id packing (1.1) is removed.

This replaces `Arc<Mutex<__PingJsEnv>>` and the string-keyed lookups (G10) and is expected to be faster, not slower, than the status quo.

---

## 6. Garbage collection [Proposed]

### 6.1 Algorithm
Non-moving stop-the-world **mark-sweep**, tri-colour worklist (no recursion; protects against the stack overflows previously seen in `js_aot.rs`). Sweep bumps `generation` and pushes to `free`. Trigger: `bytes_since_gc > gc_threshold` (adaptive: `max(1 MiB, 2 × live_bytes_after_last_gc)`).

### 6.2 Roots and rooting discipline
Precise roots only (no conservative scanning).

| Root class | Where it lives today | New representation |
|---|---|---|
| Module-level variables | `env_consts`, module `Scope` | root `Scope` ObjRefs in `Realm::module_roots` |
| Active function frames | Rust locals / `ACTIVE_ENVS` | **shadow stack** `Vec<JsValue>` in `Realm`, one frame per active call |
| Closure environments | `__PingClosureTable` | `Scope` objects (heap, traced from the function object) |
| React state / refs / hooks / class state | `StateStore.slots/refs`, `react_hooks`, `react_class_states` | traced `JsValue`s (section 9) |
| Event listeners | `DomNode.listeners`, `window_listeners` | `ObjRef` in listener records |
| Timers, rAF, observers, media-query listeners | `BrowserHost` queues | `ObjRef` in records, `impl Trace` |
| Promise reactions, microtask queue | `promises`, `microtask_queue` | `ObjRef`/`JsValue` in records, `impl Trace` |
| In-flight native async requests | request tables | root until completion/cancellation |
| Pending throw, arg write-back slots | `PENDING_AOT_THROW`, `ARG0_WB` | `Realm::pending_throw`; write-back removed (G1) |
| `fn_props` | string-keyed side table | removed |

Replaces `collect_fn_ids_from_value` string scanning with a typed `trait Trace { fn trace(&self, m: &mut Marker); }` implemented by every host structure. Forgetting a field is caught by the stress mode in 6.4, not by luck.

**Safepoint policy (staged):**
- **Stage A (M4):** collection runs **only at turn boundaries** (between host callbacks, microtask drains and frames) and never inside an allocation. At that point no Rust temporaries exist, so only realm roots matter. Generated code may keep Rust temporaries freely.
- **Stage B (M6):** add mid-turn safepoints at function-entry and loop back-edges. The emitter must *spill every value live across a potential safepoint into a frame slot*. This is needed for long single-turn loops, and matches the current mid-turn closure GC.

### 6.3 Weak semantics
- **WeakSet:** after marking, remove entries whose object is unmarked.
- **WeakMap (ephemeron):** keys are weak, values are strong *only while the key is reachable*. Marking iterates to a fixed point: for every marked WeakMap, for each entry whose key is marked, mark the value; repeat until no new marks; then drop entries with unmarked keys. This avoids the classic leak where a value references its own key.
- **WeakRef / FinalizationRegistry:** out of scope for M4–M5. If added: `deref()` keeps its target alive until the end of the current turn (spec "KeepDuringJob").
- Weak tables hold `ObjRef` keys only; primitives are rejected with a `TypeError`, as in the spec.

### 6.4 Stress and observability
- `PN_GC_STRESS=1` (test/CI builds): collect at every safepoint. The whole differential suite and the existing closure/DOM stress tests run under it. A missing root shows up as a stale-handle error.
- Weakness is not observable in portable JS. Tests use **test-only** hooks (`cfg(feature = "gc-test-hooks")`): `heap_live_count()`, `weak_entry_count(map)`, `force_gc()`. Production binary audits must assert these symbols are absent.
- Node reference for weakness uses `--expose-gc` + `FinalizationRegistry` only for sanity; assertions on PingNative are made through the test hooks.

### 6.5 Pause time
Stop-the-world GC at a turn boundary must fit the frame budget (8.33 ms at 120 Hz). Mitigations: run at idle frames, adaptive threshold, and (later) incremental marking with a write barrier. Measured heap sizes for the benchmark apps will decide (R3).

---

## 7. Collections [Proposed]

```rust
pub struct OrderedTable {
    entries: Vec<Option<(JsValue, JsValue)>>,   // insertion order; None = tombstone
    index: HashMap<KeyHash, SmallVec<usize>>,    // SameValueZero hash -> entry positions
    live: usize,
    epoch: u32,                                   // bumped on compaction
    remaps: Vec<(u32 /*epoch*/, Vec<usize> /*removed positions*/)>,
}
```

- **Key identity:** objects hash by `(index, generation)`; strings by content; numbers by normalised bits (`-0 → +0`, canonical NaN) so `NaN` is a valid key and equal to itself (SameValueZero); BigInt by value; symbols by id. No stringification, no structural equality. Distinct-but-equal objects are distinct keys.
- **Order:** insertion order; re-setting an existing key keeps its position; delete + re-add moves to the end.
- **Iteration during mutation (spec-live view):** an iterator stores `(position, epoch)`. Deleted entries are skipped; entries appended during iteration are visited; `clear()` terminates iterators after they drain. Compaction (when tombstones exceed half) records removed positions so an older-epoch iterator can translate its position. `forEach`, `for…of`, `entries()/keys()/values()` share this path.
- **`Set`** is `OrderedTable` with value = key. `Map`/`Set` mutation methods take `&mut Realm` and never write back, because the object is shared.
- **`WeakMap`/`WeakSet`:** `WeakTable { map: HashMap<ObjRef, JsValue> }`, no iteration, no `size`, traced by the ephemeron rule in 6.3.
- Required API: `Map`/`Set` constructors from iterables, `get/set/has/delete/clear/size/forEach/entries/keys/values/[Symbol.iterator]`, `Map.groupBy` optional.

Iterators require the iteration protocol (`Symbol.iterator`); until M7 the emitter lowers `for…of`/spread over `Array`, `Map`, `Set` and `String` through a closed set of built-in iterable kinds, and emits `PING-E1312` for user-defined iterables.

---

## 8. Compiler integration [Proposed]

### 8.1 Calling convention

```rust
pub type Completion = Result<JsValue, Thrown>;     // Thrown(JsValue); replaces PENDING_AOT_THROW
fn __js_fn_42(rt: &mut Realm, this: &JsValue, args: &[JsValue], env: Option<ObjRef>) -> Completion {
    let a = rt.new_object();                         // allocation never collects (Stage A)
    rt.put(&a, atom!("id"), JsValue::Number(1.0))?;  // `?` propagates JS exceptions
    let alias = a.clone();                           // copies the handle, not the object
    rt.put(&alias, atom!("id"), JsValue::Number(5.0))?;
    Ok(rt.get(&a, atom!("id"))?)                     // 5, like Node
}
```

Frames: `call()` wrappers push/pop the shadow-stack frame around the body so the body can use `?` freely without leaking frames.

### 8.2 Lowering table

| JS construct | Emitted |
|---|---|
| `{…}` / `[…]` | `rt.new_object()` / `rt.new_array(..)` then `put` |
| `a === b` | `strict_equals(&a, &b)`; never `==` on `JsValue` (not implemented) |
| `Object.is`, `includes`, `indexOf`, `Map` keys | `same_value`, `same_value_zero`, `strict_equals` |
| `o.p` / `o[k]` | `rt.get(&o, key)?` — proto chain, accessors, and (later) Proxy through one internal-method entry point |
| `o.p = v` | `rt.set(&o, key, v)?` — no write-back |
| `f(x)`, `o.m(x)` | `rt.call(&f, this, &[..])?` — callee type checked; non-callable throws `TypeError` |
| `new C(x)` | `rt.construct(&c, &[..])?` (`Map`, `Set`, `Promise`, `Date`, … are built-in constructors registered in the realm, not name-matched in the emitter) |
| closure | allocate `Scope` for captured vars, `rt.new_function(code_idx, env)` |
| `throw`/`try`/`catch` | `Err(Thrown)` / `match` on `Completion` |
| `typeof`, `instanceof`, `in`, `delete` | runtime helpers with spec semantics |

The emitter no longer matches built-in class names (`"Set" | "Map" | "Date" | …` at `js_aot.rs:4930`, `js_aot_emit.rs:735–835`); built-ins are realm-registered constructors, so third-party code can subclass or shadow them.

### 8.3 No interpreter
The generated crate contains compiled Rust for every function. The runtime crate provides object/GC/collection services; it does **not** parse or evaluate JavaScript, contains no bytecode, and has no `eval`. The existing boundary test (`generated_app_executes_package_aot_without_compiler_interpreter_dependency`) is extended to also forbid `pingnative-jsrt` from depending on `pingnative-compiler`, and the macOS/Windows/Linux binary audits keep their forbidden-string lists.

### 8.4 Errors and unsupported operations (G12, G13)
Three tiers; `Null`/`Undefined` is never used to signal "unsupported":
1. **Compile time:** static constructs the compiler cannot lower → diagnostic with code (existing `PING-E1301…E1306`).
2. **Run time, unsupported dynamic operation:** throw a JS `TypeError` carrying `PING-E1310: unsupported operation <name> at <file>:<line>`; catchable, always visible, logged by the host.
3. **JS-correct absence:** missing property returns `Undefined`; that is spec behaviour, not a fallback.

Reserve: `E1310` runtime unsupported op, `E1311` BigInt, `E1312` unsupported iterable, `E1313` stale/invalid handle (internal). **Decision D7.**

---

## 9. React compatibility [Proposed]

| Area | Today | New |
|---|---|---|
| `useState` | slot holds `StateValue` copy | slot holds `JsValue` (traced). Bail-out when `same_value(old, new)`. |
| `useRef` | returns a **clone** (1.5) | returns the *same heap object* every render; `ref.current = v` is an ordinary property write. |
| `useMemo` / `useCallback` | value copy; deps structural | deps compared with `same_value` per element, per React. |
| `useEffect` / `useLayoutEffect` deps | structural `!=` (`lib.rs:844`) | `same_value`; cleanup closures held as `ObjRef`. |
| `useReducer` | `StateValue` slots | `JsValue` slots; reducer identity stable. |
| Context | `react_context_stack: Vec<(String, StateValue)>` | `(ContextId, JsValue)`; provider value identity preserved so consumers re-render only on `Object.is` change. |
| Class components | `react_class_states` keyed by string | instance is a heap object; `this.state` an ordinary property; `setState` batches through the same path as hooks. |
| Reconciliation | vnode `StateValue` trees reconciled by `__ping_js_reconcile_vnode` | vnodes are heap objects; reconciliation compares `type` by identity and `key` by value. Render tree handed to the renderer is converted to the existing `RenderNode` (copy). |
| Batching | `StateStore::batch_depth` | unchanged; orthogonal to value model. |

**Behaviour change requiring a flag and tests (R6):** moving effect dependencies from structural to `Object.is` makes effects re-run when a fresh-but-equal object/array/function is created each render. That is correct React behaviour but can expose latent infinite loops in apps that accidentally relied on the structural comparison. The IR path (`StateStore`) switches only under `--js-semantics=heap`.

---

## 10. Native bridge boundaries [Proposed]

`StateValue` stays as the **wire/IR value**: JSON bridge, `StateStore` for IR-compiled TSX, renderer props, persisted storage. Conversion is explicit.

```rust
fn to_state_value(rt: &Realm, v: &JsValue, depth_limit: usize) -> Result<StateValue, Thrown>; // JSON.stringify semantics
fn from_state_value(rt: &mut Realm, v: &StateValue) -> JsValue;                               // fresh objects
```

| Boundary | Direction | Identity |
|---|---|---|
| `native.*` SDK calls, `fetch`/axios, `stor`, secure storage, filesystem, WebSocket payloads | args: `to_state_value`; results: `from_state_value` | **copied** (JSON semantics; cycles throw `TypeError`, `undefined`/functions dropped as `JSON.stringify` does) |
| Renderer props / `RenderNode` | JsValue → copy | copied each render |
| Host events (pointer, key, DOM events) | host → `from_state_value` | fresh event object per dispatch |
| React state/refs/context, hook memo, component props between components | stays in heap | **preserved** |
| DOM handles, `CSSStyleSheet`, observers, `window` | `ObjectKind::Host` with native id | handle identity preserved; same native node ⇒ same `ObjRef` via a realm `host_id → ObjRef` weak table, so `el === el2` after two `querySelector` calls (currently each lookup creates a new handle object) |
| `__type` magic keys on user-visible objects | present | removed; internal slots live in `ObjectKind` |

Explicit API-compatible adapters (axios, Firebase REST, Razorpay handoff, socket.io) remain permitted; they are bridge code, not language semantics.

---

## 11. Migration strategy [Proposed]

Principle: **never a big-bang rewrite; legacy path stays until the new one proves equal or better.**

| Step | Deliverable | Risk to current pipeline | Gate |
|---|---|---|---|
| **M0** | This review; decisions D1–D10; verify threading assumption (4.4); add *expected-fail* differential cases for every row in 1.7 so progress is measurable | none | review sign-off |
| **M1** | `pingnative-jsrt` crate: `JsValue`, equality functions, `Heap`, `PropertyMap`, `Realm`, `OrderedTable`, `WeakTable`, mark-sweep, `Trace`, unit tests + `PN_GC_STRESS`. **Not used by the compiler yet.** | none (isolated) | crate tests + fmt/clippy |
| **M2** | `to_state_value` / `from_state_value`; property-based round-trip tests | none | tests |
| **M3** | Emitter v2 behind `--js-semantics=heap` (default off): objects, arrays, functions/closures, equality, `typeof`, errors. Differential suite runs both modes | low (flagged) | all 1.7 identity rows pass in heap mode; legacy unchanged |
| **M4** | `Map`/`Set`/`WeakMap`/`WeakSet` + turn-boundary GC (Stage A) | low (flagged) | collection + weak-lifecycle suites; stress mode green |
| **M5** | Promises, microtasks, timers, rAF, listeners, observers hold `ObjRef` roots; retire `fn_props`, string fn tags, `__PingClosureTable`; DOM `host_id → ObjRef` | medium | existing 9-package matrix **no worse than 9/9 compiled, 9/9 mounted, 7/9 interactive**; closure-GC stress bounds hold |
| **M6** | React hooks/class/context on `JsValue`; `Object.is` deps; mid-turn safepoints (Stage B); flip default to heap | medium-high | matrix ≥ baseline on macOS + one other host; perf budgets (section 13) met |
| **M7** | `Symbol`, iterators/generators, `Proxy`, UTF-16, `WeakRef`, BigInt | scoped | per-feature suites |

**Rollback:** every step through M5 is behind the flag; reverting means leaving the flag off. After M6 the legacy emitter stays for one release cycle, then is removed only after two consecutive green matrix runs on three platforms.

**Preserved optimisations:** list virtualization, layout caches, display-list reuse, frame scheduler and the `StateStore` batching are untouched. The existing closure-GC stress assertions (`mid <= 32`, `end <= mid`) are retained and re-expressed against `heap_live_count()`.

---

## 12. Differential acceptance test plan

Harness: extend the proven `benchmarks/phase13_7/run_phase13_7_diff.mjs` pattern — compile each case with `aot-worker-136` to a standalone binary, run it, compare printed result with Node. Each case is a standalone TSX/JS probe (the same style used for the 1.7 measurements). Track an **xfail registry**: a case flips from expected-fail to required-pass at the milestone that should fix it; regressions fail CI.

| ID | Area | Case | Milestone |
|---|---|---|---|
| I1 | identity | alias mutation visible through both names | M3 |
| I2 | identity | `===` on distinct equal-content objects is `false`; on aliases `true` | M3 |
| I3 | identity | `Object.is(NaN, NaN)`, `Object.is(0, -0)`, `NaN === NaN`, `1 === 1.0` | M3 |
| I4 | identity | `undefined` vs `null`, `typeof`, default params, optional chaining | M3 |
| I5 | identity | array alias `push`/`splice`/index write; nested `o.list.push` | M3 |
| I6 | identity | circular references; `a.self = a`; `JSON.stringify` cycle throws | M3 |
| I7 | functions | identity, properties (`f.x = 1`), `bind`, factory closure counter, shared captured variable across sibling closures | M3 |
| I8 | order | `Object.keys/values/entries`, `for…in`, spread preserve spec order | M3 |
| C1 | Map | object keys (`2` entries for two equal-content objects), `NaN` key, `-0`/`+0`, `1` vs `"1"` | M4 |
| C2 | Set | object values, `Set([1,1.0,NaN,NaN]).size`, set ops | M4 |
| C3 | iteration | insertion order; delete + re-add; add during `forEach`; delete during iteration; `clear()` mid-iteration; iterator epoch after compaction | M4 |
| C4 | Weak | `WeakMap`/`WeakSet` reject primitive keys with `TypeError`; no `size`/iteration | M4 |
| W1 | Weak lifecycle | after `force_gc()` (test hook) entry count drops when key unreachable; value reachable only via key is collected (ephemeron); self-referential value does not leak | M4 |
| G1 | GC | 10k allocate/discard cycles keep `heap_live_count()` bounded; cyclic graph reclaimed | M4 |
| G2 | GC | `PN_GC_STRESS=1` over **entire** differential + existing suite | M4–M6 |
| G3 | GC | closure lifetime: listener removed ⇒ closure and captured scope reclaimed; rAF cancel; promise reaction after settle; unmount releases hook closures (re-express existing `mid <= 32`, `end <= mid`) | M5 |
| P1 | Promise | ordering of microtasks vs timers vs rAF; `then/catch/finally`, `all/race/allSettled`; unhandled rejection reported | M5 |
| R1 | React | state bail-out via `Object.is`; `useRef` identity stable across renders and `ref.current` writes persist; `useMemo`/`useCallback` identity stable when deps same, new when deps differ | M6 |
| R2 | React | effect deps with fresh equal object re-run; effect cleanup order; context value identity re-renders only on change | M6 |
| R3 | React | React Hook Form scenarios from section 12.1 | M6 |
| E1 | errors | unsupported dynamic op throws `PING-E1310` (never returns `Null`); recursion limit throws `RangeError`, not silent `Null`; stale handle ⇒ `PING-E1313` | M3 |
| B1 | bridge | `native.*`/fetch/storage round-trip copy semantics; cycle ⇒ `TypeError` | M2–M5 |
| A1 | audit | production binary contains no `gc-test-hooks` symbols, no JS engine/WebView strings, no `pingnative-compiler` symbols | every milestone |

### 12.1 React Hook Form fixture expansion
Use the existing `file_p138_ui_react_hook_form.tsx` shape with an explicit type for `onValid`. Steps: mount (defaults displayed) → submit empty email (`Err:yes`) → type valid email → submit (`Status:submitted:…`) → reset (defaults restored) → nested `user.name` update → repeat submission twice (stable state/callback count) → unmount (closures/listeners released, verified by `heap_live_count()` after `force_gc()`). Existing assertions are preserved; new ones are additive.

### 12.2 Performance and memory benchmarks (baseline-first)
Record **before** implementing: current `pingnative bench` figures (5,000-row list, text editing, 1,000-cycle RSS delta), phase13_8 compile-and-run times per package, release macOS binary size (`3,374,160 B`), and a new micro-suite: property read/write, method call, closure call, array push, `Map.get/set`, object allocation rate. Budgets in section 13.

---

## 13. Risk analysis

| ID | Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|---|
| R1 | Property access could be slower than expected: a hash or linear lookup per property instead of the status quo's name-keyed `BTreeMap` behind a `Mutex` chain (not measured; the new design is expected to be no slower) | Medium | Medium | interned atoms, ≤8-entry linear map, shapes + inline caches later behind same API; set budget: no regression vs 12.2 baseline on the micro-suite |
| R2 | Memory per object: `Slot` + `Box<JsObject>` + property storage ≈ 100–150 B minimum | High | Medium | small-object inline storage, arrays dense `Vec`, measure RSS delta on enterprise workload test |
| R3 | Stop-the-world GC pause vs 8.33 ms frame budget at 120 Hz | Medium | High | GC at idle frames; adaptive thresholds; incremental marking + write barrier as follow-up; measure with 100k-object heaps |
| R4 | Emitter complexity: spill-across-call discipline (Stage B) is easy to get subtly wrong | High | High | Stage A first; `PN_GC_STRESS`; golden generated-source tests |
| R5 | Generated code size and compile time grow (`?` on every operation) | Medium | Medium | track binary size and `compileAndRunMs` per package (currently 3–12 s) in the matrix |
| R6 | `Object.is` deps expose latent effect loops (section 9) | Medium | Medium | flagged rollout, test against `examples/my-app` and the 9 packages |
| R7 | UTF-8 vs UTF-16 mismatch (`length`, `charAt`, regex indices) for non-BMP text | Medium | Low–Medium | documented deviation in phase 1; D3 |
| R8 | Single `Number` type changes number formatting (`1` vs `1.0`, `1e21`) | Medium | Medium | implement spec `Number::toString`; differential tests |
| R9 | Thread assumption false (callbacks off the realm thread) | Low | High | verify in M0 before any code |
| R10 | Scope creep into Proxy/generators/BigInt | High | Medium | explicit M7; unsupported features throw `PING-E131x`, never silent |
| R11 | Partial migration leaves two value models alive for a long time | High | Medium | strict boundary functions (section 10); legacy removed only after gates |
| R12 | Increased binary size vs currently 3.37 MB macOS | Medium | Low | record per milestone; strip/LTO already available |

---

## 14. Estimated implementation complexity

Rough single-engineer estimates (±50%), including tests. Not a commitment.

| Subsystem | Estimate | Notes |
|---|---|---|
| `JsValue`, equality functions, atoms, `PropertyMap` (incl. descriptors/order) | 3 wk | well-specified |
| Heap, handles, mark-sweep, `Trace`, stress mode | 3 wk | |
| `OrderedTable` + iterators + `WeakTable`/ephemerons | 4 wk | iterator-epoch logic is the tricky part |
| Environments/closures + emitter v2 core (objects, arrays, functions, calls, errors) | 6–8 wk | largest single item; `js_aot_emit.rs` + `js_aot.rs` are ~12k lines |
| Promise/microtask/timer/rAF/listener/observer migration to `ObjRef` roots | 4 wk | touches `browser.rs` (5.8k lines), `dom.rs` |
| React hooks/class/context/reconciliation migration | 4 wk | |
| Bridge conversion + DOM `host_id → ObjRef` | 2 wk | |
| Differential harness, xfail registry, perf/memory suite | 3 wk | reuse existing runners |
| Mid-turn safepoints / spill discipline (Stage B) | 3 wk | |
| M7 items (Symbol, iterators, Proxy, UTF-16, BigInt) | 8+ wk | separate decision |
| **Total through M6** | **≈32–36 wk single engineer** | ≈4–5 months with two engineers |

---

## 15. Decisions requested from review

| # | Decision | Recommendation |
|---|---|---|
| D1 | New crate `pingnative-jsrt` vs module in `pingnative-runtime` | New crate (isolation, forbids compiler dep, clean rollback) |
| D2 | Single `f64` Number vs `Int` fast path | Single `f64` now; fast path later if profiling demands |
| D3 | UTF-8 `Rc<str>` vs UTF-16 strings | UTF-8 now, documented deviations, UTF-16 in M7 |
| D4 | BigInt: own impl / `num-bigint` / defer | Defer with `PING-E1311` |
| D5 | GC safepoints | Stage A (turn boundary) → Stage B (mid-turn) |
| D6 | Keep `StateValue` as IR/bridge type | Yes |
| D7 | Runtime unsupported-op code range `PING-E1310–E1313` | Approve |
| D8 | Realm thread-confined (`Rc`) | Yes, pending M0 verification |
| D9 | Proxy timeline | M7; keep internal-method indirection now |
| D10 | `Object.is` effect-deps behaviour change under `--js-semantics=heap` | Approve with flag |

No implementation begins until D1–D10 are answered.

---

## 16. Verification performed for this document

- Source audit of `lib.rs`, `browser.rs`, `js_aot.rs`, `js_aot_emit.rs`, `codegen.rs`, `parser.rs` (cited by file/line above).
- 8 compiled-binary probes against Node `v26.13.1` (section 1.7) using the existing `aot-worker-136`; temporary files removed.
- No production code, tests or benchmark results were modified.
- Not performed: Windows/Linux/Android/iOS runs; recovery of `b666254`; profiling of the proposed structures (all performance figures above are **estimates**, not measurements).
