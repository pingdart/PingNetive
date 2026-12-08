# Phase 13 Task Tracker (`DEPENDENCY_TASKS.md`)

> Standard NPM Dependency Compatibility Engine — preserves original NPM package names and imports without wrapper libraries (`@pingnative/*`), while enforcing zero embedded JS engine (`V8`/`Hermes`/`WebView`) in native binaries.

---

## Milestone Ledger

| Task ID | Workstream | Status | Verification Evidence |
| --- | --- | --- | --- |
| **P13-01** | **NPM Dependency Resolver (`PingResolver`)** — `node_modules` lookup, `package.json` `exports`/`imports`, conditional exports, ESM/CJS, TS `paths` aliases, transitive graph, circular cycle detection, `sideEffects`, hazard scanning | **Implemented & Tested** | `crates/pingnative-compiler/src/resolver.rs` (`resolves_package_exports_ts_paths_and_adapters` passed on Windows & Linux) |
| **P13-02** | **Browser & Node Runtime APIs (`PingDOM` / `PingNode`)** — `WebUrl`, `UrlSearchParams`, `TextEncoder`, `TextDecoder`, `NodeBuffer`, `EventEmitter`, `random_uuid_v4`, `SocketIoPacket`, `axios_response_object`, `zod_safe_parse_json_spec`, `lodash_*` | **Implemented & Tested** | `crates/pingnative-runtime/src/web_apis.rs` (`24/24` `pingnative-runtime` tests passed on Windows; unit logic tested on Linux) |
| **P13-03** | **Automatic Native Adapter Registry (`PingBridge`)** — Registry for `axios`, `lodash`, `zod`, `zustand`, `react-icons`, `lucide-react`, `react-hook-form`, `socket.io-client`, `firebase`, `razorpay`, `framer-motion`, plus `server-only` & `web-only` rules | **Implemented & Tested** | `crates/pingnative-compiler/src/adapters.rs` (`resolves_subpath_imports_to_registered_adapters` passed) |
| **P13-04** | **AOT Compiler Lowering** — Original imports lowered directly for `axios`, `zustand`, `zod`, `lodash`, `react-icons`, `motion.*`, `URL`, `crypto.randomUUID()`, plus `PING-E1301..E1304` diagnostics | **Implemented & Tested** | `crates/pingnative-compiler/src/lib.rs` (`25/25` compiler tests passed on Windows & Linux incl. `compiles_standard_npm_imports_without_wrapper_packages` & `rejects_unsupported_dynamic_js_and_server_only_imports`) |
| **P13-05** | **CLI `pingnative deps` Diagnostics** — `deps check`, `deps list`, `deps inspect <pkg>`, `deps report` (`--json` & human), plus `check` scanner upgrade | **Implemented & Tested** | `crates/pingnative-cli/src/deps_cmd.rs` (`21/21` CLI tests passed on Windows & Linux) |
| **P13-06** | **Independent Standard-NPM Verification + Zero-JS Binary Audit** — Standard Next.js app using `axios`, `zod`, `zustand`, `lodash`, `react-icons`, `framer-motion` built natively on Windows & Linux | **Verified (Windows & Linux)** | Windows `.exe` (`1,989,120 B`, `WIN_EXIT=0`, `FORBIDDEN_HITS=0`) & Linux ELF (`2,176,648 B`, Wayland & Xvfb smoke exit `0`, `ldd` 0 JS engines) |
| **P13-07** | **Phase 13 Architecture & Reference Docs** — `DEPENDENCY_ARCHITECTURE.md`, `NPM_COMPATIBILITY.md`, `NATIVE_ADAPTERS.md`, `JAVASCRIPT_SUPPORT.md`, `DEPENDENCY_TASKS.md`, roadmap sync | **Completed** | All docs updated on `main` |

---

## Next Phase 13 Work (Partial -> Complete)

* [ ] **P13-08 — `react-hook-form` Full JSX Spread Lowering:** Wire `{...register("field")}` JSX spread attributes directly to `input_slot` and `handleSubmit(fn)` -> `<form onSubmit>` dispatch.
* [ ] **P13-09 — `socket.io-client` Persistent Native WebSocket Loop:** Wire live `ws://`/`wss://` background socket frame reader into `EventEmitter` / state dispatch alongside `SocketIoPacket`.
* [ ] **P13-10 — Modular `firebase` & `razorpay` Compile-Time Adapters:** Lower `initializeApp`/`signInWithEmailAndPassword`/`getDocs` and native OS checkout calls cleanly from original imports without `@pingnative/*` helpers.
* [ ] **P13-11 — Full `npm install` Real Registry Verification Across All 6 Platforms:** Verify live `npm install axios zod zustand lodash react-icons` bundles on Android, iOS, macOS, Windows, Linux, and Next.js Web side-by-side parity tests.
