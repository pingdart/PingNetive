# Phase 13 — Standard NPM Dependency Compatibility Task Tracker

| Task ID | Workstream | Summary of Implementation & Verification | Status |
|---|---|---|---|
| `P13-01` | Parallel Test Isolation & OS CSPRNG | Guarded shared renderer layout/cache tests with `layout_test_guard()`; fixed `PnSecretSchema` + keyring concurrency in `linux_services.c`; implemented `fill_os_csprng_bytes` (`BCryptGenRandom` on Windows, `/dev/urandom` on Unix). | Done (Win `101/101`, Linux `96/96` parallel) |
| `P13-02` | NPM Resolver & Lockfiles (`resolver.rs`) | Implemented `node_modules`, `package.json`, `pnpm-lock.yaml`, `package-lock.json`, and `yarn.lock` resolution, `multi_version_packages`, CJS `AotCompatible`, and `WebOnly` classification. | Done |
| `P13-03` | Direct Package AOT Compiler (`js_aot.rs`) | Built `JsCompilerSession`, `JsParser`, `eval_compiled_js_fn`, `emit_rust_js_bundle`, and `ExprIr::JsModuleCall` lowering with ESM/CJS/TS, closures, classes, `Map`/`Set`, and differential `node` vs AOT parity tests. | Done |
| `P13-04` | Real SVG Icon Extraction | Added `extract_icon_svg_from_file` to compile authentic `GenIcon` (`react-icons`) and `createLucideIcon` (`lucide-react`) SVG definitions straight from installed `node_modules`. | Done |
| `P13-05` | Axios, Zod, Zustand & Lodash Expansion | Added `HttpResponseDetails`/`http_fetch_detailed` headers, interceptors, `AxiosError` (4xx/5xx/`ERR_CANCELED`); Zod `array`/`enum`/`literal`/`union`/`nullable`/`default`/`url`/`uuid`/`regex`/`issues` (pure-Rust `RegExp`); Zustand partial merge & `BinOp::Sub`; Lodash case/collection helpers. | Done |
| `P13-06` | React Hook Form & Framer Motion | Wired `{...register(...)}`, `watch`, `formState.errors`, deferred `<form>` `handleSubmit`, and `ActiveMotion` frame-scheduled `initial` -> `animate` transitions (`advance_animations`). | Done |
| `P13-07` | Live Socket.IO v4 Client & TLS (`socketio.rs`) | Built pure-Rust `SocketIoClient` (RFC-6455 WebSocket + Engine.IO v4 handshake, heartbeat, namespaces, auth, ACKs, reconnect backoff, `disconnect()`) + Linux OpenSSL `pn_linux_tls_*`. | Done |
| `P13-08` | Firebase, Razorpay & `PING-E1306` Security Guards | Separated client modular SDK / checkout flows from server secrets; blocked `firebase-admin` and `new Razorpay({ key_secret })` with `PING-E1306`. | Done |
| `P13-09` | Zero-JS Binary & Dependency Audit | Verified Windows release EXE (`2,903,552` bytes; `dumpbin /DEPENDENTS` clean, 0 JS engines) and Linux ELF (`20,624,232` bytes default build; `ldd` clean, `xvfb-run` smoke exit 0). | Done (Win + Linux) |
| `P13-10` | Android / iOS / macOS Live NPM Matrix | Run updated Phase 13.2 dependency suite across Android emulator, iOS simulator, and macOS Universal targets. | Pending (external Apple/mobile run) |
