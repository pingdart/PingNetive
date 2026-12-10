# PingNative — Phase 13.9B.M0: Audit, Contracts and Baselines

**Status:** M0 deliverable for review. Amends `PHASE_13_9B_SEMANTIC_RUNTIME_DESIGN.md` (commit `11226da`) where stated.
**Base:** branch `impl/phase13-9b-m0-m1` from `design/phase13-9b` (`11226da`), macOS arm64, rustc 1.99.1, Node v26.13.1.
**Labels:** **[Measured]** observed by running code; **[Code]** read from source; **[Proposed]** decision for review.

## 0. Roadmap numbering (reconciles the design document)

The approved roadmap replaces the design document's M0–M7 numbering:

| Milestone | Scope |
|---|---|
| M0 | Threading audit, decisions, baselines (this document) |
| M1 | `JsValue`, `JsString`, Number semantics, equality |
| M2 | Object heap, handles, arrays, shared references |
| M3 | Garbage collection and root management |
| M4 | `Map`, `Set`, `WeakMap`, `WeakSet` |
| M5 | Generated Rust AOT integration |
| M6 | React hooks and state migration |
| M7 | Performance, compatibility, cross-platform regression |

Design-document sections 11–12 should be read with this mapping. Production binaries can only pass heap/collection/string cases after **M5**; React ref behaviour after **M6**.

---

## 1. Threading and callback ownership audit

### 1.1 Findings

| # | Finding | Evidence |
|---|---|---|
| T1 | Non-test code spawns threads only in `socketio.rs` (`pingnative-socketio` worker), `checkout_server.rs` (loopback HTTP listener), and CLI dev servers. The `std::thread::spawn` calls in `native.rs` are test mock HTTP servers. | **[Code]** `socketio.rs:156`, `checkout_server.rs:34,148`, `native.rs:5034,5296,5577` (all inside `mod tests`) |
| T2 | Those background threads exchange **text / `StateValue` wire values** through `Arc<Mutex<…>>` queues. They do not hold or run JavaScript. `SocketListener = Arc<dyn Fn(&StateValue) + Send + Sync>` receives wire values on the socket thread; its only registrations are in tests. | **[Code]** `socketio.rs:23,203,1002` |
| T3 | Native async calls are a **request queue polled by the host**: the engine exposes `nativeCallCount/Id/Module/Method/Arg`; the host performs the work (Android `bgExecutor`) and resolves with `nativeResolveCall(handle, id, ok, valueText, errorText)` after `post {}` to the UI thread. Results arrive as text, not JS values. | **[Code]** `PingNativeSurfaceView.kt:1075–1112`, `PingNativeNativeFeatures.kt:94–95` |
| T4 | **Android creates the engine on a background thread** (`engineInitExecutor` → `nativeCreate`) and then calls it from the UI thread (`nativeResize`, `nativeTouchDown`, `nativeResolveCall`). The engine therefore **migrates between threads** across calls. | **[Code]** `PingNativeSurfaceView.kt:146,689,704–711,887,913,1099`; `c_abi.rs:552–566` uses `handle.as_mut()` with no lock |
| T5 | Desktop hosts drive the engine from their UI thread through C callbacks (`cb_click`, `cb_draw`, … in `macos_preview.rs`, `linux_preview.rs`); Windows uses the Win32 message loop. **Not independently verified at runtime** for Windows/Linux/iOS in this audit. | **[Code]** `macos_preview.rs:439–508` |
| T6 | `BrowserHost` is shared as `Arc<Mutex<BrowserHost>>` and bound to the *current thread* per call with a RAII scope (`BrowserContextScope`, `ACTIVE_HOST`, `StateRootsScope`). Thread-locals hold only per-call scoped data plus `FALLBACK_THREAD_HOST` and `PENDING_AOT_THROW`. | **[Code]** `browser.rs:1569–1573` |
| T7 | The closure table is **process-global** (`OnceLock<Mutex<…>>`) and variable environments are `Arc<Mutex<…>>`: today's design is already `Send`-compatible by construction. | **[Code]** `js_aot.rs:10180–10330` |
| T8 | No concurrent entry into one engine was observed in the audited Android paths (all post to the UI thread), but nothing in Rust enforces it: `c_abi` dereferences a raw pointer without synchronization. This is a **pre-existing** hazard, not introduced by this work. | **[Code]** `c_abi.rs:552–566` |

### 1.2 Conclusion — amends design decision D8

The design proposed a **thread-confined** realm built on `Rc`. **That is rejected.** T4 shows an engine created on one thread and used on another, so a heap owning `Rc` values or relying on thread-local ownership would be unsound in practice and would not compile once the realm is stored in `Send` host structures.

**Decision [Proposed → needs approval]:**
1. The realm and heap are **`Send`, not `Sync`**, with **exclusive access** (`&mut Realm`) for the duration of any JS-visible execution.
2. **No `Rc`.** Shared immutable data (strings) uses `Arc`.
3. **No heap-resident value may live in thread-local storage across a call.** Today's per-call scoped thread-locals (`ACTIVE_HOST`, active-env stacks) remain acceptable because they are pushed and popped inside one call.
4. **JavaScript never runs on host worker threads** (socket thread, HTTP threads, Android `bgExecutor`). Worker threads produce `StateValue`/text, which is queued and converted to heap values on the thread that holds the realm.
5. The realm is stored inside the same mutex-guarded host object that already serializes access (`BrowserHost`), not in a separate `static`.
6. Concurrent entry into one engine remains unsupported (T8). A debug-build re-entrancy/ownership assertion is added in M5 when the realm is wired to the host. Fixing `c_abi` locking is out of scope.

---

## 2. `useRef` persistence and write-back audit

### 2.1 Mechanism **[Code]**
Two implementations exist:
- **IR path** (TSX components compiled by `parser.rs`/`codegen.rs`): refs live in `StateStore.refs: Vec<StateValue>`, written by IR actions (`HandlerActionIr::SetRef`, `lib.rs`).
- **AOT-JS path** (`node_modules` code such as react-hook-form): `aot_react_use_ref` stores `{current: init}` in `BrowserHost.react_hooks[frame_key][slot]` and **returns `vec[slot].clone()`** (`browser.rs:1768–1786`). A returned copy is not the stored object, so persistence of `ref.current = v` depends on separate write-back paths that this audit did not trace.

### 2.2 Measured behaviour (production binaries via `aot-worker-136`, real click actions) **[Measured]**

| Probe | React/JS specifies | PingNative | Result |
|---|---|---|---|
| `r.current = r.current + 1` in handler, then re-render | `ref:2\|n:2` | `ref:2\|n:2` | pass |
| ref changed without re-render, later re-render | `ref:2\|n:1` | `ref:2\|n:1` | pass |
| `const a = r; a.current = 7` | `ref:7\|n:1` | `ref:0\|n:1` | **silent wrong value** |
| `r.current.v += 1` (object held in ref) | `ref:2\|n:2` | explicit `PING-E1005` "Unsupported statement `r` inside event handler" | explicit diagnostic |

### 2.3 Conclusion
Primitive `.current` works on the IR path. Aliasing a ref object silently diverges (G1 again), and mutating an object stored in a ref is rejected with an explicit diagnostic rather than silently mis-executed. In the heap model `useRef` returns the **same heap object** every render and `.current` is an ordinary property, which removes both cases. This is M6 work; the cases are registered as expected-fail (`R3`, `R4`).

---

## 3. Final value representation (amendments A1–A10)

These implement the ten amendments in the approval. M1 implements A1, A2, A8 (value model only); the rest are contracts for later milestones.

### A1 — `JsString` preserves UTF-16 code-unit semantics **[Implemented in M1]**
`JsString` is an immutable, `Arc`-shared string whose **observable semantics are UTF-16**: `length` counts code units; indexing, `charCodeAt`, `codePointAt`, `slice`, `substring`, `indexOf`, and comparison all work on code units; lone surrogates are representable and preserved. Internally: ASCII strings are stored as bytes (code-unit index = byte index, fast path); all others as `u16` units. Representation is **canonical** (a string with only ASCII units is always the ASCII form) so equality and hashing are content-based and representation-independent. Conversion to Rust `String` is explicit (`to_string_lossy` replaces lone surrogates with U+FFFD; `to_utf8_strict` returns `None`). This supersedes design decision D3 ("UTF-8 now"). Case conversion, normalization, `localeCompare`, and regexp indices are later work.

### A2 — Four distinct equality operations **[Implemented in M1]**
`strict_equals` (`===`), `loose_equals` (`==`), `same_value` (`Object.is`), `same_value_zero` (Map/Set/`includes`) are separate functions. `JsValue` deliberately does **not** implement `PartialEq`, so structural comparison cannot be reintroduced by accident. Object operands compare by `ObjRef` identity. Loose equality of an object against a primitive needs `ToPrimitive`, which needs the heap; it is expressed through an `ObjectCoercion` trait that the realm implements in M2.

| Operands | `===` | `Object.is` | SameValueZero |
|---|---|---|---|
| `NaN`, `NaN` | false | true | true |
| `+0`, `-0` | true | false | true |
| `1`, `1.0` | true | true | true |
| distinct equal-content objects | false | false | false |

### A3 — Threading
Resolved in section 1: `Send`, exclusive access, no `Rc`, no JS on worker threads.

### A4 — GC roots (contract; implemented M3)
Every storage location that can hold a `JsValue` must be reachable from one of the root classes below. **Raw `JsValue`s stored in any other Rust structure are a bug.** Enforcement: (a) host structures implement `Trace` and are registered with the realm; (b) stale-handle generation checks fail loudly; (c) `PN_GC_STRESS=1` collects at every safepoint in CI.

| Root class | Contract |
|---|---|
| **Generated function frames** | Each call pushes a frame of N slots on the realm's shadow stack. Parameters, locals and every value live across a safepoint are stored in frame slots. |
| **Temporaries** | Between safepoints generated code may hold Rust temporaries freely, because allocation never collects (Stage A). Before any potential safepoint the emitter must spill every live temporary into a frame slot (Stage B). |
| **Module variables** | Module scope objects are permanent roots for the application lifetime. |
| **Closures** | Environments are heap `Scope` objects traced from the function object. |
| **React state** | Hook slots, refs, memo values, context stack and class state are traced from the per-component frame record; unmount drops the roots. |
| **Native callbacks (host → JS)** | Arguments are created inside a handle scope that roots them until the callback returns. |
| **Pending native requests** | Callback objects are rooted until resolve / cancel / timeout (`sweep_expired_async` already defines the lifetime). |
| **DOM handles** | `host_id → ObjRef` weak table gives stable identity; node listeners hold their callbacks strongly; node removal clears them. |
| **Promises** | Reactions and results are traced from the promise object; the microtask queue is a root set. |
| **Timers / rAF / observers / media-query listeners** | Records implement `Trace`; cancel removes the root. |
| **Pending exception** | Held in the realm, not a thread-local. |

### A5 — Safepoints and memory limits for long synchronous work **[Proposed]**
- **Stage A (M3):** collection only at turn boundaries (between host callbacks, microtask drains and frames).
- **Stage B (M5/M6):** safepoints at function entry and loop back-edges via a cheap counter (`safepoint_tick`), checked every 4096 ticks. A collection triggers when `bytes_allocated_since_gc > threshold`, with `threshold = max(1 MiB, 2 × live_after_last_gc)`.
- **Hard limit:** `heap_limit_bytes` (proposed defaults: 512 MiB desktop, 128 MiB mobile; overridable by `pingnative.config`). If a collection cannot bring live bytes under the limit, allocation throws a catchable `RangeError` carrying `PING-E1314`. It never aborts silently or returns `Null`.
- **Allocation inside a long loop in Stage A** is bounded only by the hard limit; this is a documented limitation until Stage B.

### A6/A7 — Valid `undefined`/`null`, exceptions, and unsupported diagnostics are three separate channels **[Contract]**

| Channel | Meaning | Mechanism |
|---|---|---|
| **JS value semantics** | Missing property, absent argument, `void 0` → `Undefined`; explicit `null` → `Null` | `JsValue::Undefined` / `JsValue::Null`; never conflated |
| **JS exception** | `throw`, `TypeError` (call of non-function, property of `undefined`), `RangeError` (recursion limit, heap limit) | `Err(Thrown(JsValue))`, catchable by JS |
| **Unsupported feature** | Construct or API PingNative cannot implement | compile-time `PING-E13xx` if static; otherwise a **thrown** `TypeError` carrying `PING-E1310` and a source location. **Never** returns `Null`/`Undefined` |

Recursion limits throw `RangeError: Maximum call stack size exceeded` (`PING-E1315`), not a silent `Null`. Reserved codes: `E1310` unsupported runtime operation, `E1311` BigInt, `E1312` unsupported iterable, `E1313` stale/invalid handle (internal), `E1314` heap limit, `E1315` call depth.

### A8 — BigInt and other deferred semantics
`JsValue` has **no BigInt variant** in M1. BigInt literals and `BigInt()` produce `PING-E1311` until implemented. Symbols, iterators/generators, Proxy, `WeakRef`, `Intl`, and UTF-16 regex indices are explicitly unsupported (diagnostic) until their milestones.

### A9 — `StateValue` migration boundaries
Unchanged from design section 10: `StateValue` remains the wire/IR type for the JSON bridge, native SDK, `StateStore` (IR path), renderer props and storage; conversion is explicit and copying (`JSON.stringify` semantics; cycles throw). Identity is preserved only inside the heap (state, refs, context, props, DOM handles). M1 does **not** touch `StateValue`.

### A10 — Production binary constraints
`pingnative-js-runtime` contains no parser, evaluator, bytecode, or `eval`; it has `#![forbid(unsafe_code)]`, **no dependencies**, and must never depend on `pingnative-compiler`. The existing boundary test and the macOS/Windows/Linux binary audits (forbidden strings; `otool -L`/`ldd`) remain mandatory per milestone. Test-only GC hooks (M3+) live behind a Cargo feature that must be absent from production builds; the audit asserts the symbols are not present.

---

## 4. Production AOT regression baseline **[Measured]**

`benchmarks/phase13_9b/` adds a reproducible differential harness (`run_baseline.mjs`, `cases.mjs`, `xfail.json`). It compiles each case to a standalone native binary with the Phase 13.6 worker (`binaryExecuted: true`, `evaluatorExcluded: true`), runs it, and compares with live Node (probes) or the documented React/JS specification (React pages). `xfail.json` records which cases are *expected* to fail; an unexpected pass (XPASS) or an unexpected failure (REGRESSION) both fail the run, so progress and regressions are explicit.

macOS arm64, Node v26.13.1, base `11226da` + this branch:

| Total | PASS | XFAIL (expected) | XPASS | REGRESSION | Silent wrong/missing output | Explicit diagnostic |
|---|---|---|---|---|---|---|
| 29 | 6 | 23 | 0 | 0 | 22 | 1 |

Run twice with identical results. Passing cases: `Object.is` on un-mutated alias, closure mutating a shared object, function identity, recursion depth 200, `useRef` primitive persistence (×2). Full results: `benchmarks/phase13_9b/baseline_results_darwin.json`. The string, number and equality rows are M1 targets for the *runtime crate*; their production-binary rows turn green only after M5 integration.

Command: `node benchmarks/phase13_9b/run_baseline.mjs` (needs `aot-worker-136` built: `cargo build --release --manifest-path benchmarks/phase13_6/aot_worker/Cargo.toml`).

---

## 5. Open items for review

1. Confirm rejection of the thread-confined/`Rc` assumption (section 1.2) and the `Send` + exclusive-access replacement.
2. Confirm heap limit defaults (512 MiB desktop / 128 MiB mobile) and the 4096-tick safepoint interval; both are **proposals without measurements**.
3. Windows, Linux (X11/Wayland), and iOS threading were read from source only; runtime confirmation is deferred to the M5 re-entrancy assertion on each platform.
4. `c_abi` unsynchronized raw-pointer access (T8) is a pre-existing hazard; decide whether to track it separately.
5. Windows commit `b666254` remains unrecovered; this milestone does not depend on it.
