# Native API Matrix (Phase 2 Method-Level Audit)

*Distinguishes TypeScript declarations ([packages/core/src/native/*](file:///e:/Ravindra%20Projucts/PingNetive/packages/core/src/native/types.ts)), Web browser adapters, Rust runtime ([native.rs](file:///e:/Ravindra%20Projucts/PingNetive/crates/pingnative-runtime/src/native.rs)), and actual platform execution handlers (`PingNativeNativeFeatures.kt`, `PingNativeNative.swift`, Win32).*

## 1. Capability Separation & Method-Level Honesty (Pending Device & Unit Test Verification)
- `NativeCapabilities` now separates:
  - `supported` (OS capability in principle)
  - `implemented` (whether PingNative has a real runtime/native handler wired on that target)
  - `hardwareAvailable` (device/hardware probe)
  - `available` (`supported && implemented && hardwareAvailable`)
  - `method` (optional method scope for method-level checks via `get_method_capabilities` / `is_method_implemented` / `getCapabilities(method?)`), `permissionStatus`, `backend` / `backend_api`, `limitations`
- Specific `P0-005` honesty fixes applied:
  - **Windows `haptics` / `vibration`**: Removed audio `MessageBeep` fallback and set `implemented = false, available = false` (PCs lack haptic actuators).
  - **Windows `toast`**: Set `implemented = false, available = false` until real WinRT ToastNotification UI is wired (`last_status` assignment alone is not a toast notification).
  - **Method-level scoping**: `windows.dialog.alert` / `android.dialog.alert` / `ios.dialog.alert` report `available = true`, whereas `dialog.confirm` and `dialog.prompt` report `available = false`; `android.camera.capture` and `android.bluetoothLE.scan` report `available = false`.
  - **`filesystem` vs `Stor` KV separation**: `filesystem` (`readFile`, `writeFile`, `deleteFile`, `exists`, `listDir`) runs canonicalized, symlink-escape-protected `std::fs` file I/O in `NativeRuntime` (`files_root = <storage_dir>/files`) and `context.filesDir` on Android, rejecting `..`, host absolute paths, and external symlinks.
  - **iOS `network`**: Replaced the static `"wifi"` placeholder in [PingNativeNative.swift](file:///e:/Ravindra%20Projucts/PingNetive/packages/ios/template/Sources/PingNativeKit/PingNativeNative.swift) with `Network.framework` `NWPathMonitor` detection (unverified on Xcode/Simulator).
  - **HTTP/HTTPS `fetch`**: Added `PendingAsyncCall` async callback routing (`resolve_async_full` + `on_reject_event`) backed by `winhttp.dll` (OS TLS certificate validation) for `https://` + `TcpStream` HTTP on Windows, `HttpURLConnection` on Android, and `URLSession` on iOS (unified Rust `reqwest`/rustls crate evaluation tracked for Phase 3).

## 2. Status Legend
- **Wired**: Real OS/Browser API call exists in this codebase for that target (unverified on physical hardware/Xcode where noted).
- **Intent / Settings Only**: Opens system settings or system app intent (`implemented: false` until structured async data returns to AOT state).
- **Stub / Unimplemented**: TypeScript contract + capability table only (`implemented = false, available = false`).

## 3. Platform & Adapter Matrix

| Module / Method Scope | TypeScript API & Web Adapter | `isAvailable()` Native Reporting | Android (`PingNativeNativeFeatures.kt`) | iOS (`PingNativeNative.swift`) | Desktop (Windows Win32) | macOS / Linux |
| --- | --- | --- | --- | --- | --- | --- |
| `device.getInfo` | Wired (`os` metadata + `stor` UUID) | Implemented (`Win`/`Android`/`iOS`) | Wired (`Build.*` info passed at init) | Wired (`UIDevice.current`) | Wired (`OsInfo` defaults) | Unimplemented (`false`) |
| `battery.getInfo` | Wired (`navigator.getBattery`) | Implemented (`Win`/`Android`/`iOS`) | Wired (`BatteryManager` + async callback) | Wired (`UIDevice.current` + async callback) | Wired (`GetSystemPowerStatus`) | Unimplemented (`false`) |
| `network.getStatus` | Wired (`navigator.onLine`, `connection`) | Implemented (`Android`/`iOS`); Unimplemented (`Win`) | Wired (`ConnectivityManager` + async callback) | Wired (`NWPathMonitor` `wifi`/`cellular`/`ethernet`/`none`, unverified on Xcode) | Unimplemented (`false`) | Unimplemented (`false`) |
| `fetch` (`request`/`json`/`text`) | Browser `fetch` | Implemented (`Win`/`Android`/`iOS`) | Wired (`HttpURLConnection` + async callback) | Wired (`URLSession` + async callback) | Wired (`winhttp.dll` OS TLS for HTTPS + `TcpStream` HTTP) | Unimplemented (`false`) |
| `clipboard` (`read`/`write`) | Wired (`navigator.clipboard`) | Implemented (`Win`/`Android`/`iOS`) | Wired (`ClipboardManager` + async callback) | Wired (`UIPasteboard` + async callback) | Wired (`OpenClipboard` / `SetClipboardData` / `GetClipboardData`) | Unimplemented (`false`) |
| `toast.show` | Wired (DOM overlay) | Implemented (`Android`/`iOS`); Unimplemented (`Win`) | Wired (`Toast.makeText`) | Partial (`UIAlertController` fallback) | Unimplemented (`false` — status text only) | Unimplemented (`false`) |
| `dialog` (`alert` vs `confirm`/`prompt`) | Wired (`alert`, `confirm`, `prompt`) | Method-level: `alert` = `true`, `confirm`/`prompt` = `false` | Wired (`AlertDialog` for `alert`) | Wired (`UIAlertController` for `alert`) | Wired (`MessageBoxW` for `alert` only) | Unimplemented (`false`) |
| `haptics` / `vibration` | Wired (`navigator.vibrate`) | Implemented (`Android`/`iOS`); Unimplemented (`Win`) | Wired (`Vibrator` / `VibrationEffect`) | Wired (`UIImpactFeedbackGenerator` / `AudioServicesPlaySystemSound`) | Unimplemented (`false`; audio beep removed) | Unimplemented (`false`) |
| `flashlight` | Unavailable (`NativeApiError`) | Implemented (`Android`/`iOS`) | Wired (`CameraManager.setTorchMode`) | Wired (`AVCaptureDevice.torchMode`) | Unimplemented (`false`) | Unimplemented (`false`) |
| `camera` | Wired (`getUserMedia` + canvas frame) | Unimplemented on native (`false`) | Intent Only (`ACTION_IMAGE_CAPTURE`, no bytes/URI return yet) | Stub (not wired) | Stub | Stub |
| `bluetooth` / `bluetoothLE` | Wired (`navigator.bluetooth`, Chromium HTTPS) | Unimplemented on native (`false`) | Settings Only (opens Bluetooth settings; no GATT/scan return) | Stub | Stub | Stub |
| `geolocation` | Wired (`navigator.geolocation`) | Unimplemented on native (`false`) | Stub (not wired) | Stub | Stub | Stub |
| `biometrics` / `faceID` / `touchID` | Stub (`UNAVAILABLE`) | Unimplemented (`false` until device/Xcode verification) | Stub (manifest permission only) | Wired (`LAContext.evaluatePolicy` + async callback) | Stub | Stub |
| `notifications` / `localNotifications` / `badge` | Wired (`Notification`, `setAppBadge`) | Implemented (`iOS`); Unimplemented (`Android`/`Win`) | Stub | Wired (`UNUserNotificationCenter` + `applicationIconBadgeNumber`) | Stub | Stub |
| `share` / `phone` / `sms` / `email` / `maps` / `deepLinks` / `app` / `permissions` | Browser URIs / Web APIs | Implemented where wired per method | Wired (`Intent.*` / `ActivityCompat`) | Wired (`share`/`phone`/`deepLinks`/`app.openSettings`) | Partial (`app.getInfo`) | Stub |
| `filesystem` (`readFile`/`writeFile`/`deleteFile`/`exists`/`listDir`) | Browser Web APIs | Implemented (`Win`/`Android`/`iOS` when storage dir set) | Wired (`context.filesDir/files/` sandboxed I/O) | Wired (`NativeRuntime` `std::fs` when `files_root` set) | Wired (`NativeRuntime` `std::fs` under `%LOCALAPPDATA%/.../files`) | Stub |
| `localStorage` / `preferences` / `cache` | `Stor`-backed (`localStorage`) | Implemented (`Win`/`Android`/`iOS`) | Backed by `Stor` | Backed by `Stor` | Backed by `Stor` | Stub |
| `secureStorage` | Unavailable (`NativeApiError("UNAVAILABLE")`) | Unimplemented (`false` across all platforms) | Stub (Keystore pending) | Stub (Keychain pending) | Stub (DPAPI pending) | Stub |
| Remaining ~60 declared modules | Web APIs where supported, else `NativeApiError("UNAVAILABLE")` | `implemented = false, available = false` | Not implemented | Not implemented | Not implemented | Not implemented |
