# Native Adapters & Security Guarantees (Selected APIs)

`PingBridge` (`crates/pingnative-compiler/src/adapters.rs`, `crates/pingnative-runtime/src/lib.rs`, `web_apis.rs`, `native.rs`, `socketio.rs`) binds standard NPM package APIs to native Rust implementations without any embedded JavaScript runtime.

Adapter behavior tests that run through `RuntimeHost`/`IrNativeApp` verify development-preview semantics. They do not independently establish generated executable behavior or six-target package parity; see [NPM_COMPATIBILITY.md](NPM_COMPATIBILITY.md) for the current evidence boundary.

## Adapter Implementation Summary

- **HTTP (`axios`)**: `http_fetch_detailed` + `HttpResponseDetails` in `native.rs`, wired through `resolve_async_full` and `StateStore::native_call_async_chained`, populate response `headers`, support request/response interceptors, map HTTP 4xx/5xx statuses to `AxiosError` (`ERR_BAD_REQUEST`, `ERR_BAD_RESPONSE`), and surface aborted requests as `ERR_CANCELED`. Verified by `axios_preserves_headers_and_4xx_error_semantics`.
- **State (`zustand`)**: Supports shared store identity, partial object merging in `set`, selectors, `subscribe` notifications, and binary delta updates (`BinOp::Sub`).
- **Validation (`zod`)**: `web_apis.rs` validates nested objects, `array`, `enum`, `literal`, `union`, `nullable`, `default`, `url`, `uuid`, and `regex` backed by pure-Rust `js_regex_test` / `js_regex_match`, producing structured `error.issues` arrays.
- **Forms (`react-hook-form`)**: `parser.rs` & runtime support `useForm`, `{...register(name, rules)}` attribute spreading, `watch`, validation `formState.errors`, and deferred `<form>` `handleSubmit`.
- **Utilities (`lodash` / `lodash-es`)**: Native helpers cover `camelCase`, `kebabCase`, `snakeCase`, `truncate`, `pick`, `omit`, `groupBy`, `sortBy`, `get`, alongside direct AOT compilation of pure JS/TS helpers.
- **Icons (`react-icons` / `lucide-react`)**: `extract_icon_svg_from_file` extracts authentic SVG paths/shapes from installed `GenIcon` and `createLucideIcon` sources in `node_modules`.
- **Animations (`framer-motion`)**: `ActiveMotion` + `advance_animations` drive real `initial` -> `animate` frame transitions on native UI elements.
- **Real-Time (`socket.io-client`)**: `crates/pingnative-runtime/src/socketio.rs` implements a persistent pure-Rust `SocketIoClient` (RFC-6455 WebSocket + Engine.IO v4 handshake, ping/pong heartbeat, namespace/auth connection, ACK roundtrips, outbox gating on `st.connected`, exponential backoff reconnect, and clean `disconnect()`). Verified by `live_socketio_handshake_heartbeat_events_ack_and_reconnect` and `rfc6455_accept_key_matches_standard_vector`.

## Security & OS Integration

- **OS CSPRNG (`crypto.randomUUID()`)**: `fill_os_csprng_bytes` in `web_apis.rs` calls `BCryptGenRandom` (`bcrypt.dll`, `BCRYPT_USE_SYSTEM_PREFERRED_RNG = 0x0000_0002`) on Windows and reads `/dev/urandom` on Unix.
- **Client Secret Protection (`PING-E1306`)**: Importing `firebase-admin` or passing `key_secret` into `new Razorpay({ key_secret })` in client-compiled bundles emits diagnostic `PING-E1306` so server credentials never compile into native binaries.
- **Linux Keyring & TLS**: `crates/pingnative-runtime/src/linux_services.c` fixes `PnSecretSchema` (`reserved` + `reserved1..7` fields) and exports `pn_linux_tls_connect`/`write`/`read`/`close` using OpenSSL for `wss://` Socket.IO connections.
