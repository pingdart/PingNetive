# Native API Matrix (Phase 4 Method-Level Audit)

*Distinguishes TypeScript declarations ([packages/core/src/native/*](file:///e:/Ravindra%20Projucts/PingNetive/packages/core/src/native/types.ts)), Web browser adapters, Rust runtime ([native.rs](file:///e:/Ravindra%20Projucts/PingNetive/crates/pingnative-runtime/src/native.rs)), and platform handlers (`PingNativeNativeFeatures.kt`, `PingNativeNative.swift`, Win32).*

## 1. Capability Separation, Method-Level Honesty & Phase 4 Additions
- **`NativeCapabilities`** separates `supported`, `implemented`, `hardwareAvailable`, `available`, `method`, `permissionStatus`, `backend`, and `limitations` (`13/13` `pingnative-runtime` & `5/5` `@pingnative/core` tests verified).
- **Structured JSON Arg Transport & Async Lifecycle**: Multi-arg native calls use JSON (`{"key": ..., "value": ..., "args": [...]}`) across compiler, Rust runtime (`parse_kv_args`), Android (`parseKeyAndValue`), and Swift (`parseKeyAndValue`) with pipe-character preservation verified in Rust & Android instrumentation tests. Async queue guarantees single-completion, `cancel_all_async()` teardown cancellation, `sweep_expired_async()` deadlines, redacted `PingNativeNative` log output (`argLen` only), and bounded (`<= 32`) iterative drain loops.
- **Windows DPAPI / Android Keystore / Apple Keychain `secureStorage` (No Plaintext Fallback)**:
  - **Windows (`native.rs`)**: Real DPAPI (`CryptProtectData` / `CryptUnprotectData` via `crypt32.dll` + `LocalFree`), stores sealed ciphertext blobs under `secure_root`; tampered ciphertexts fail cleanly (`windows_dpapi_secure_storage_encrypts_and_rejects_tampering` verified). Reports `implemented = true`.
  - **Android (`PingNativeNativeFeatures.kt`)**: Real `AndroidKeyStore` AES-256-GCM symmetric cipher (`pingnative_secure_key_v1`) encrypting key/value payloads into base64 IV+ciphertext inside dedicated `pingnative_secure_keystore` prefs (**verified via `PingNativeInstrumentedTest` on `emulator-5554`**: seals/unseals pipe+emoji payload `"pn_tok|alpha|β🚀"` and `auth_token` without exposing raw token in logs or UI). Reports `implemented = true`.
  - **iOS (`PingNativeNative.swift`)**: `Security` framework Keychain (`SecItemAdd`/`SecItemCopyMatching`/`SecItemDelete` with `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, uncompiled/unverified without macOS + Xcode). Reports `implemented = true`.
  - **Web (`storage_device.ts`)**: Intentionally reports `isAvailable() === false` and rejects `.set()`/`.get()` with `NativeApiError("UNAVAILABLE")` — never falls back to `localStorage` (`5/5` `@pingnative/core` tests verified).
- **HTTP/HTTPS `fetch` Request Spec**: Accepts URL string or JSON `{ url, method, headers, body, timeoutMs }` via `http_fetch_arg` / `http_fetch_bytes`, backed by WinHTTP (`winhttp.dll` custom headers + timeouts + HTTPS) on Windows, `HttpURLConnection` on Android, and `URLSession` on iOS (`http_fetch_supports_json_spec_headers_post_and_timeout` verified).

## 2. Platform & Adapter Matrix

| Module / Method Scope | TypeScript API & Web Adapter | `isAvailable()` Native Reporting | Android (`PingNativeNativeFeatures.kt`) | iOS (`PingNativeNative.swift`) | Desktop (Windows Win32) | macOS / Linux |
| --- | --- | --- | --- | --- | --- | --- |
| `secureStorage` / `keystore` / `keychain` | Fail-closed (`NativeApiError("UNAVAILABLE")`) | Implemented (`Win`/`Android`/`iOS`), Unimplemented (`Web`) | Verified (`AndroidKeyStore` AES-256-GCM seal+unseal on `emulator-5554`) | Wired (`Security` Keychain; unverified without Xcode) | Verified (`crypt32.dll` DPAPI + tamper test passes) | Stub |
| `fetch` (`request`/`json`/`text`) | Browser `fetch` | Implemented (`Win`/`Android`/`iOS`) | **Verified** (`HttpURLConnection` live HTTPS `POST` to `https://httpbin.org/post` & offline/DNS error verified on `emulator-5554`) | Wired (`URLSession`, JSON headers/method/body/timeout) | Verified (`winhttp.dll` OS TLS + `TcpStream` HTTP) | Unimplemented |
| `device.getInfo` | Wired (`os` + `stor` UUID) | Implemented (`Win`/`Android`/`iOS`) | Wired (`Build.*`) | Wired (`UIDevice.current`) | Wired (`OsInfo`) | Unimplemented |
| `battery.getInfo` | Wired (`navigator.getBattery`) | Implemented (`Win`/`Android`/`iOS`) | Wired (`BatteryManager`) | Wired (`UIDevice.current`) | Wired (`GetSystemPowerStatus`) | Unimplemented |
| `network.getStatus` | Wired (`navigator.onLine`, `connection`) | Implemented (`Android`/`iOS`); Unimplemented (`Win`) | Wired (`ConnectivityManager`) | Wired (`NWPathMonitor`, unverified on Xcode) | Unimplemented (`false`) | Unimplemented |
| `clipboard` (`read`/`write`) | Wired (`navigator.clipboard`) | Implemented (`Win`/`Android`/`iOS`) | Wired (`ClipboardManager`) | Wired (`UIPasteboard`) | Wired (`OpenClipboard`/`GetClipboardData`/`SetClipboardData`) | Unimplemented |
| `toast.show` | Wired (DOM overlay) | Implemented (`Android`/`iOS`); Unimplemented (`Win`) | Wired (`Toast.makeText`) | Partial (`UIAlertController`) | Unimplemented (`false` — no toast UI) | Unimplemented |
| `dialog` (`alert` vs `confirm`/`prompt`) | Wired (`alert`, `confirm`, `prompt`) | `alert` = `true`, `confirm`/`prompt` = `false` | Wired (`AlertDialog` for `alert`) | Wired (`UIAlertController` for `alert`) | Wired (`MessageBoxW` for `alert`) | Unimplemented |
| `haptics` / `vibration` | Wired (`navigator.vibrate`) | Implemented (`Android`/`iOS`); Unimplemented (`Win`) | Wired (`Vibrator`/`VibrationEffect`) | Wired (`UIImpactFeedbackGenerator`) | Unimplemented (`false`) | Unimplemented |
| `flashlight` | Unavailable | Implemented (`Android`/`iOS`) | Wired (`CameraManager.setTorchMode`) | Wired (`AVCaptureDevice.torchMode`) | Unimplemented (`false`) | Unimplemented |
| `filesystem` (`readFile`/`writeFile`/`deleteFile`/`exists`/`listDir`) | Virtual `stor`-backed on Node/Web | Implemented (`Win`/`Android`/`iOS` when storage dir set) | Wired (`context.filesDir/files/`) | Wired (`NativeRuntime` `std::fs`) | Verified (`std::fs` sandbox + symlink/traversal tests pass) | Stub |
| `localStorage` / `preferences` / `cache` | `Stor`-backed | Implemented (`Win`/`Android`/`iOS`) | Backed by `Stor` | Backed by `Stor` | Backed by `Stor` | Stub |
| `camera` | Wired (`getUserMedia`) | Unimplemented (`false`) | Intent only (no structured bytes callback yet) | Stub | Stub | Stub |
| `bluetooth` / `bluetoothLE` | Wired (`navigator.bluetooth`, Chromium) | Unimplemented (`false`) | Settings intent only | Stub | Stub | Stub |
| `geolocation` | Wired (`navigator.geolocation`) | Unimplemented (`false`) | Stub | Stub | Stub | Stub |
| `biometrics` / `faceID` / `touchID` | Stub (`UNAVAILABLE`) | Unimplemented (`false` until verified) | Stub | Wired (`LAContext.evaluatePolicy`) | Stub | Stub |
| `notifications` / `badge` | Wired (`Notification`, `setAppBadge`) | Implemented (`iOS`); Unimplemented (`Android`/`Win`) | Stub | Wired (`UNUserNotificationCenter`) | Stub | Stub |
| `share` / `phone` / `sms` / `email` / `maps` / `deepLinks` / `app` | Browser URIs / Web APIs | Implemented where wired per method | Wired (`Intent.*`) | Wired (`share`/`phone`/`deepLinks`/`app.openSettings`) | Partial (`app.getInfo`) | Stub |
| Remaining ~60 declared modules | Web APIs where supported, else `NativeApiError("UNAVAILABLE")` | `implemented = false, available = false` | Not implemented | Not implemented | Not implemented | Not implemented |
