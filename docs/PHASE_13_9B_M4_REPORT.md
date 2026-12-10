# PingNative — Phase 13.9B.M4 Report: Native JavaScript Collections

**Status:** M4 implemented and verified on macOS (`darwin-arm64`). Windows, Linux, Android, and iOS runs were not executed (unavailable in this local macOS environment).
**Environment:** macOS `arm64`, `rustc 1.99.1`, `Node v26.13.1`.
**Baseline Commit:** `fed456f` on branch `impl/phase13-9b-m0-m1`.
**Scope Honoured:** M4 only. `pingnative-js-runtime` remains isolated (`0` `pingnative_js_runtime` symbols in `aot-worker-136`, zero production crate dependencies). No `Map`/`Set` connection to production AOT codegen yet (deferred to M5), `#![forbid(unsafe_code)]`, zero production dependencies, no embedded JS engine, no WebView, no push/merge to `main`, no NPM publish.

---

## 1. Requirement Traceability

| ID | Requirement | Status | Details |
|---|---|---|---|
| M4-001 | `Map` | **Done** | Implemented `MapData` + `Realm` APIs (`new_map`, `new_map_from_iterable`, `map_set`, `map_get`, `map_has`, `map_delete`, `map_clear`, `map_size`, `map_keys`, `map_values`, `map_entries`, `map_for_each`). Uses `SameValueZero` (`SameValueZero(NaN, NaN)` is `true` while `NaN === NaN` remains `false`; `-0` normalized to `+0`; `ObjectId` identity without stringification), preserves insertion order, supports live mutation during iteration, and returns `id` for chaining. |
| M4-002 | `Set` | **Done** | Implemented `SetData` + `Realm` APIs (`new_set`, `new_set_from_iterable`, `set_add`, `set_has`, `set_delete`, `set_clear`, `set_size`, `set_keys`, `set_values`, `set_entries`, `set_for_each`). Documented unsupported ES2025 Set combinators (`union`, `intersection`, `difference`, `symmetricDifference`, `isSubsetOf`, `isSupersetOf`, `isDisjointFrom`) returning `Abrupt::Unsupported` via `set_unsupported_method`. |
| M4-003 | `WeakMap` | **Done** | Implemented `WeakMapData` + `Realm` APIs (`new_weak_map`, `new_weak_map_from_iterable`, `weak_map_set`, `weak_map_get`, `weak_map_has`, `weak_map_delete`). Rejects non-object keys on `set` with `TypeError`, returns `Undefined`/`false` on `get`/`has`/`delete` for non-objects, omits `size`/iteration APIs, and integrates with GC ephemeron fixed-point marking + weak key pruning (`heap.rs`). |
| M4-004 | `WeakSet` | **Done** | Implemented `WeakSetData` + `Realm` APIs (`new_weak_set`, `new_weak_set_from_iterable`, `weak_set_add`, `weak_set_has`, `weak_set_delete`). Rejects non-object values on `add` with `TypeError` and prunes unreachable entries during GC sweep. |
| M4-005 | Iteration runtime | **Done** | Implemented `IteratorData` (`MapKeys`, `MapValues`, `MapEntries`, `SetValues`, `SetEntries`, `ArrayValues`), `iterator_next`, `iterator_next_result` (`{ value, done }`), `array_values`, and `collect_iterable_items` (supporting `Array`, `Map`, `Set`, `Iterator`, UTF-16 code-point `String`, and custom `.next()` objects). Iterators keep targets alive via `Trace` until exhausted and coordinate `active_iterators` compaction. |
| M4-006 | Heap safety & memory accounting | **Done** | O(1) incremental `string_bytes` + container capacity (`Vec` + `HashMap` 7/8 load-factor resize prediction) in `MapData`, `SetData`, `WeakMapData`, `WeakSetData`. Verified `MemoryLimit` recovery and bounded memory across repeated create/clear/delete/GC cycles (`collection_gc.rs`). |
| M4-007 | Differential tests | **Done** | Added `tests/collection_differential.rs`: scripted scenarios + 40 deterministic random sequences × 120 ops (`4,800+` operations) comparing `Map` and `Set` directly against live `Node v26.13.1`. |
| M4-008 | GC stress tests | **Done** | Added `tests/collection_gc.rs` (6 stress tests covering strong retention, weak reclamation, ephemeron chains & cyclic key/value graphs, cyclic `Map`/`Set`, iterator lifetime, and bounded repeated cycles). |
| M4-009 | Performance measurements | **Done** | Added `examples/measure_collections.rs` (`Counting` `GlobalAlloc`, release on `darwin-arm64`) across `1,000`, `10,000`, `100,000`, and `1,000,000` entries with P50/P95/P99/max GC pauses and sample counts. |
| M4-010 | Regression verification | **Done** | Verified `cargo fmt --all -- --check`, strict `cargo clippy`, `247` workspace Rust tests (`116` in `pingnative-js-runtime`), Phase 13.7 AOT diff (`7/7`), Phase 13.9B 29-case baseline (`6/29` PASS, `0` regressions), `11/11` TS builds, `10/10` TS tests, `13/13` Next.js routes, and `aot-worker-136` binary isolation audit. |

---

## 2. Collection & Ephemeron GC Benchmarks (`measure_collections`)

Executed via `cargo run --release -p pingnative-js-runtime --example measure_collections` (`Counting` `GlobalAlloc`, `darwin-arm64`):

| Workload | Entries | Insert / Add | Get / Has | Iter | Delete | Bytes / Entry | GC Samples | GC Mark | GC Sweep | P50 Pause | P95 Pause | Max Pause |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `Map(prim)` | `1,000` | `132.5 ns` | `39.8 ns` | `19.2 ns` | `74.9 ns` | `122.7 B` | `15` | `0.001 ms` | `0.000 ms` | `0.001 ms` | `0.007 ms` | `0.010 ms` |
| `Map(prim)` | `10,000` | `189.1 ns` | `59.5 ns` | `25.8 ns` | `111.8 ns` | `133.3 B` | `10` | `0.010 ms` | `0.000 ms` | `0.015 ms` | `0.028 ms` | `0.028 ms` |
| `Map(prim)` | `100,000` | `116.3 ns` | `51.6 ns` | `18.0 ns` | `88.1 ns` | `106.2 B` | `5` | `0.067 ms` | `0.001 ms` | `0.069 ms` | `0.076 ms` | `0.076 ms` |
| `Map(prim)` | `1,000,000` | `138.5 ns` | `141.1 ns` | `18.0 ns` | `162.3 ns` | `119.5 B` | `3` | `0.882 ms` | `0.003 ms` | `0.801 ms` | `0.886 ms` | `0.886 ms` |
| `Map(obj)` | `1,000` | `144.0 ns` | `44.1 ns` | — | — | — | `10` | `0.017 ms` | `0.004 ms` | `0.021 ms` | `0.031 ms` | `0.031 ms` |
| `Map(obj)` | `10,000` | `147.1 ns` | `45.6 ns` | — | — | — | `5` | `0.144 ms` | `0.036 ms` | `0.180 ms` | `0.277 ms` | `0.277 ms` |
| `Map(obj)` | `100,000` | `143.6 ns` | `61.0 ns` | — | — | — | `3` | `2.638 ms` | `0.451 ms` | `3.090 ms` | `6.566 ms` | `6.566 ms` |
| `Set(prim)` | `1,000` | `117.2 ns` | `18.6 ns` | — | — | — | `10` | — | — | `0.001 ms` | `0.004 ms` | `0.004 ms` |
| `Set(prim)` | `10,000` | `112.9 ns` | `20.8 ns` | — | — | — | `5` | — | — | `0.005 ms` | `0.005 ms` | `0.005 ms` |
| `Set(prim)` | `100,000` | `104.6 ns` | `23.8 ns` | — | — | — | `3` | — | — | `0.041 ms` | `0.041 ms` | `0.041 ms` |
| `WeakMap` (50% live / 50% dead) | `1,000` | `94.4 ns` | `24.8 ns` | — | — | — | `10` | — | — | `0.053 ms` | `0.063 ms` | `0.063 ms` |
| `WeakMap` (50% live / 50% dead) | `10,000` | `86.5 ns` | `29.3 ns` | — | — | — | `5` | — | — | `0.525 ms` | `0.533 ms` | `0.533 ms` |
| `WeakMap` (50% live / 50% dead) | `100,000` | `80.9 ns` | `35.1 ns` | — | — | — | `3` | — | — | `5.781 ms` | `6.134 ms` | `6.134 ms` |

---

## 3. Verification Results & Limitations

| Check | Result | Scope / Notes |
|---|---|---|
| `cargo fmt --all -- --check` | **Passed** | Full Rust workspace |
| `cargo clippy --workspace --all-targets -- -D warnings` | **Passed** | Zero warnings across workspace |
| `cargo test -p pingnative-js-runtime` | **116/116 passed** | `42` unit + `2` arch + `2` collection diff + `6` collection GC + `13` heap GC + `1` Node primitive diff + `2` Node object diff + `8` ownership + `40` realm semantics |
| `cargo test --workspace` | **247 passed, 0 failed, 2 ignored** | `live_e2e_desktop_pay_with_razorpay_creates_real_order` & `macos_live_https_urlsession_post` ignored; Keychain E2E passed on host macOS |
| `npm run build:ts` & `npm test --workspaces --if-present` | **11/11 builds, 10/10 tests passed** | All TypeScript workspace packages |
| `npm --workspace=my-app run build` | **13/13 routes passed** | Next.js 16.5.0 Turbopack production build |
| `node benchmarks/phase13_7/run_phase13_7_diff.mjs` | **7/7 parity, 1/1 diagnostic passed** | Production AOT differential suite |
| `node benchmarks/phase13_9b/run_baseline.mjs` | **6/29 PASS, 23 XFAIL, 0 REGRESSION** | Production semantic baseline unchanged prior to M5 |
| Binary isolation audit (`aot-worker-136`) | **Passed** | `nm -U` shows `0` `pingnative_js_runtime` symbols; `otool -L` shows only standard macOS frameworks |
| Windows / Linux / Android / iOS | **Not executed** | Unavailable in this local macOS environment |

### Documented Limitations
- **Weak symbol keys**: Non-registered `Symbol` keys in `WeakMap`/`WeakSet` are currently rejected with `TypeError` (object-only weak keys in M4).
- **ES2025 Set combinators**: `union`, `intersection`, `difference`, `symmetricDifference`, `isSubsetOf`, `isSupersetOf`, and `isDisjointFrom` are not implemented in M4 (`Abrupt::Unsupported`).
- **Logical vs process memory**: `HeapStats::bytes_in_use` enforces logical heap limits (`Limits::max_bytes`), not OS process RSS.
- **Production AOT wiring**: `Map`, `Set`, `WeakMap`, and `WeakSet` remain isolated in `pingnative-js-runtime` until M5.
