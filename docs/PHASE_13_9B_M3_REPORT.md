# PingNative — Phase 13.9B.M3 Report: Native Garbage Collection and Heap Safety

**Status:** M3 implemented and verified on macOS (`darwin-arm64`). Windows, Linux, Android, and iOS runs were not executed (unavailable in this local macOS environment).
**Environment:** macOS `arm64`, `rustc 1.99.1`, `Node v26.13.1`.
**Git State at Start:** Branch `impl/phase13-9b-m0-m1`, base commit `799de09` (`feat(js-runtime): add M1 JavaScript primitive value, string, number and equality semantics`) with uncommitted M2 work in `crates/pingnative-js-runtime/` and `docs/PHASE_13_9B_M2_REPORT.md`.
**Scope Honoured:** M3 only. No `Map`/`Set`/weak collection APIs (deferred to M4), no production AOT compiler/runtime integration (deferred to M5), `#![forbid(unsafe_code)]`, zero production dependencies, no embedded JS engine, no WebView, no push/merge to `main`, no NPM publish.

---

## 1. Requirement Traceability

| ID | Requirement | Status | Details |
|---|---|---|---|
| M3-001 | Realm identity safety | **Done** | Upgraded `RealmId` from `u16` to monotonic 64-bit `RealmId(u64)` with explicit `RealmIdentityExhausted` via `try_update` (`Realm::try_new`, `Realm::try_with_config`, `RealmId::try_fresh_from`). Tested across `66,000` sequential realm creations/destructions (`ownership.rs`) + saturation exhaustion unit test (`handle.rs`). |
| M3-002 | Tracing garbage collector | **Done** | Safe Rust iterative mark-and-sweep collector (`gc.rs`, `heap.rs`) using `u64` mark bitset + bounded `Vec<u32>` worklist (mark-on-push invariant). Traces prototypes, property values, accessors, dense/sparse arrays, functions, closure scopes, error objects, and cycles without recursion. |
| M3-003 | Root management | **Done** | Generational `RootId` persistent roots tagged by `RootKind` (`Module`, `ReactState`, `HookFrame`, `Closure`, `EventListener`, `DomRef`, `PromiseCallback`, `AsyncRequest`, `Host`), RAII `RootScope<'a>` (`Realm::root_scope`, `Realm::with_root_scope`), stack-disciplined `frame_roots`, and automatic rooting of `callee`/`this`/`args` in `Realm::call`. |
| M3-004 | Heap memory accounting | **Done** | Replaced flat estimates with capacity-based accounting across `PropertyMap` (`named.capacity()`, `HashMap` `lookup` capacity, `BTreeMap` `indexed` nodes), `ArrayData` (dense `Vec` capacity + sparse `BTreeMap`), `ScopeData` (`slots.capacity()`), `JsString` shared `Arc` payload rule (`alloc_bytes / strong_count`), and `JsHeap` metadata (`slots`, `free`, `gc_marks`, `gc_worklist`, `gc_edge_buf`, `RootTable`). |
| M3-005 | GC scheduling | **Done** | `GcConfig` dynamic thresholds (`initial_object_threshold`, `initial_byte_threshold`, `growth_factor_percent`), `Realm::safepoint()`, auto-GC before `MemoryLimit` failure, RAII `GcSuppressGuard` (`Realm::suppress_gc`), and nested-GC rejection (`GcError::NestedCollection`). |
| M3-006 | Weak collection preparation | **Done** | `WeakTracer` trait (`trace_ephemerons` fixed-point loop + `sweep_weak`) integrated into `JsHeap::collect_with_roots` and `Realm::collect_garbage_with_weak` without treating weak keys as strong roots. |
| M3-007 | Heap safety | **Done** | Validated edge handles during GC (`GcError::InvalidHandle`), stale/foreign `RootId` detection (`GcError::InvalidRoot`), `Realm::alloc` and growth paths root transient `ObjectId`s prior to pre-alloc GC, and failed allocations preserve valid heap state without exceeding `max_bytes`. |
| M3-008 | GC tests | **Done** | Added `tests/gc_semantics.rs` (13 integration tests) + unit tests in `handle.rs` and `realm.rs` + `ownership.rs` 66,000-realm test (+16 new M3 tests total). |
| M3-009 | Performance benchmarks | **Done** | Added `examples/measure_gc.rs` using `Counting` global allocator across `1,000`, `10,000`, `100,000`, `1,000,000` objects + 20 repeated cycles. |
| M3-010 | Regression verification | **Done** | Verified `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `239` workspace Rust tests (`108` in `pingnative-js-runtime`), `11/11` TS builds, `10/10` TS tests, `13/13` Next.js routes. |

---

## 2. Design Notes & Trade-offs

### Realm Identity (`RealmId`) vs `JsValue` Size
- M2's 16-bit `RealmId` wrapped after 65,536 realms, risking cross-realm handle collisions if >65,536 realms are created in one process while stale handles are retained.
- M3 prioritizes correctness by widening `RealmId` to a monotonic, non-reused `u64` (`try_update` with `checked_add(1)` returning `RealmIdentityExhausted` at `u64::MAX`).
- As a direct consequence, `ObjectId` is now `16` bytes (`realm: u64`, `index: u32`, `generation: u16`) and `JsValue` is `24` bytes (up from `16` bytes in M1/M2). Both remain `Send + Sync` (`value::tests::value_is_compact_and_send_sync`).

### Shared-Allocation Accounting Rules (`M3-004`)
- **Object bytes (`HeapStats::object_bytes`)**: sum of `HeapObject::accounted` across all live slots, updated on allocation, property mutation (`sync_object_bytes`), array mutation, and reconciled during GC sweep.
- **Container metadata (`HeapStats::metadata_bytes`)**: `slots.capacity() * size_of::<Slot>() + 16`, `free.capacity() * size_of::<u32>() + 16`, `gc_marks`, `gc_worklist`, `gc_edge_buf`, and `RootTable` capacities.
- **String payloads (`JsString::shared_bytes_estimate`)**: `JsString` is `Arc<Repr>`-shared across clones. Each stored `JsString` reference charges `(16 + size_of::<Repr>() + 16 + payload_bytes) / Arc::strong_count` at estimation/sync time, avoiding N-fold overcharging for shared property keys (e.g. `"next"` across 1M nodes) while charging 100% for uniquely owned strings.
- **Logical vs Real vs RSS**: `HeapStats::bytes_in_use = object_bytes + metadata_bytes` is the logical heap-accounted bound enforced against `Limits::max_bytes`, distinct from allocator live bytes (measured via `Counting` `GlobalAlloc`) and OS process RSS.

---

## 3. GC Pause & Accounting Benchmarks (`measure_gc`)

Executed via `cargo run --release -p pingnative-js-runtime --example measure_gc` with a `Counting` `GlobalAlloc` on `darwin-arm64`. Each scale benchmark allocates `N/2` objects in a rooted linked list and `N/2` unreachable objects, then runs full mark-and-sweep:

| Scale (objs) | Alloc Throughput | Mark | Sweep | P50 Pause | P95 Pause | P99 Pause | Max Pause | Live | Reclaimed | Heap Est vs Real | Peak Real |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|
| `1,000` | `7.98 M/s` | `0.011 ms` | `0.020 ms` | `0.031 ms` | `0.034 ms` | `0.057 ms` | `0.057 ms` | `507` | `500` | `0.51 MiB` vs `0.48 MiB` (`106.5%`) | `0.48 MiB` |
| `10,000` | `4.64 M/s` | `0.168 ms` | `0.341 ms` | `0.368 ms` | `0.631 ms` | `0.692 ms` | `0.692 ms` | `5,007` | `5,000` | `5.14 MiB` vs `4.83 MiB` (`106.3%`) | `4.83 MiB` |
| `100,000` | `7.98 M/s` | `2.439 ms` | `2.490 ms` | `4.971 ms` | `9.985 ms` | `9.985 ms` | `9.985 ms` | `50,007` | `50,000` | `50.83 MiB` vs `47.78 MiB` (`106.4%`) | `47.79 MiB` |
| `1,000,000` | `8.06 M/s` | `24.969 ms` | `29.514 ms` | `54.556 ms` | `118.267 ms` | `118.267 ms` | `118.267 ms` | `500,007` | `500,000` | `504.29 MiB` vs `473.77 MiB` (`106.4%`) | `473.89 MiB` |

### Repeated Cycles (20 cycles × 25,000 objects = 500,000 total allocations)
- Cycle 1: `reclaimed=25000`, `live=8`, `total_pause=0.855 ms`, `est=663,116 B`, `real=662,613 B`
- Cycle 10: `reclaimed=25000`, `live=8`, `total_pause=0.805 ms`, `est=663,116 B`, `real=662,613 B`
- Cycle 20: `reclaimed=25000`, `live=8`, `total_pause=0.811 ms`, `est=663,116 B`, `real=662,613 B`

### 60 Hz / 120 Hz Pause Evaluation & Limitations
- **Accounting accuracy**: Corrected M2's 21.1% underestimation (`351 MiB` vs `444.7 MiB`) to `106.3%–106.5%` (slightly conservative) across all tested scales, and `0.08%` delta on repeated-cycle steady state.
- **Pause-time limitation**: Stop-the-world full mark-and-sweep stays within both 120 Hz (`8.33 ms`) and 60 Hz (`16.67 ms`) budgets up to `~10,000`–`50,000` objects (`0.368 ms` P50 at 10k; `4.971 ms` P50 / `9.985 ms` P95 at 100k), but `1,000,000` objects takes `54.556 ms` P50 / `118.267 ms` P95 (`exceeded_pause_budget = true`). Before production workloads sustain hundreds of thousands of live objects at 60/120 Hz, incremental/tri-color marking or generational collection will be required.

---

## 4. Verification Results

| Check | Result | Scope / Notes |
|---|---|---|
| `cargo fmt --all -- --check` | **Passed** | Full Rust workspace |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed** | Zero warnings across workspace |
| `cargo test -p pingnative-js-runtime` | **108/108 passed** | `42` unit + `2` arch + `13` GC + `1` Node primitive diff + `2` Node object diff + `8` ownership + `40` realm semantics |
| `cargo test --workspace` | **239 passed, 0 failed, 2 ignored** | `live_e2e_desktop_pay_with_razorpay_creates_real_order` (needs network + keys) and `macos_live_https_urlsession_post` (live HTTPS) ignored; Keychain E2E ran on host macOS |
| `npm run build:ts` | **11/11 passed** | All TypeScript workspace packages |
| `npm test --workspaces --if-present` | **10/10 passed** | `2` compiler + `8` core tests |
| `npm --workspace=my-app run build` | **13/13 routes passed** | Next.js 16.5.0 Turbopack production build |
| `node benchmarks/phase13_8/run_phase13_8.mjs` | **3/3 core, 9/9 compile, 9/9 mount, 7/9 interactive** | Production AOT UI baseline preserved |
| Windows / Linux / Android / iOS | **Not executed** | Unavailable in this local macOS environment |
