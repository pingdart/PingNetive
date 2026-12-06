# PingNative Native API Matrix

## Architecture Overview
- **Capability Separation**: `isAvailable(module)` reports static platform registration; `isMethodAvailable(module, method)` reports verified native host implementation status (`crates/pingnative-runtime/src/native.rs`). Unimplemented modules return `UNSUPPORTED_PLATFORM` cleanly without silent plaintext fallbacks.
- **Structured Transport**: All native calls pass JSON arguments from generated Rust code or C ABI hosts (`pingnative_call_native` / `pingnative_call_native_async`) and return structured envelopes `{ ok: boolean, data?, error? }`.
- **Secure Storage**: Hardware/OS-backed encryption per platform — Windows DPAPI, Android `EncryptedSharedPreferences`/Keystore, macOS Apple Keychain (`Security.framework`, scoped by FNV-1a hash of `secure_root`), and iOS Keychain (`PingNative.entitlements`).
- **HTTP Networking**: Native TLS HTTP requests via `NSURLSession` on macOS & iOS, `WinHTTP` on Windows, and `HttpURLConnection` on Android.

## Platform & Adapter Matrix
| Module / Method Scope | TypeScript API & Web Adapter | `isAvailable()` | Android (Kotlin) | iOS (Swift) | Windows (Win32) | macOS (AppKit / Objective-C) | Linux (Planned) |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`device`** (`getInfo`, `getBattery`) | `Native.device.*` | Yes | Implemented | Implemented | Implemented | Implemented (`NSProcessInfo` + `IOKit`) | Pending |
| **`storage`** (`get`, `set`, `remove`, `clear`) | `Native.storage.*` (`localStorage`) | Yes | Implemented | Implemented (`UserDefaults`) | Implemented (File JSON) | Implemented (File JSON in isolated app root) | Pending |
| **`secureStorage`** (`get`, `set`, `has`, `remove`, `clear`) | `Native.secureStorage.*` | Yes | Implemented (Keystore) | Implemented & XCTest-verified (Keychain) | Implemented (DPAPI) | Implemented & Tested (Keychain, FNV-1a scoped) | Pending |
| **`clipboard`** (`get`, `set`) | `Native.clipboard.*` | Yes | Implemented | Implemented | Implemented (`CF_UNICODETEXT`) | Implemented (`NSPasteboard`) | Pending |
| **`dialog`** (`alert`, `confirm`) | `Native.dialog.*` | Yes | Implemented | Implemented | Implemented (`MessageBoxW`) | Implemented (`NSAlert`) | Pending |
| **`filesystem`** (`readText`, `writeText`, `exists`, `delete`, `listDir`) | `Native.filesystem.*` | Yes | Implemented (Sandbox) | Implemented (App Sandbox) | Implemented (Sandbox) | Implemented (App Sandbox) | Pending |
| **`network`** (`getStatus`, `fetch`) | `Native.network.*` | Yes | Implemented (`HttpURLConnection`) | Implemented & XCTest-verified (`URLSession`) | Implemented (`WinHTTP`) | Implemented & TLS-tested (`NWPathMonitor` + `NSURLSession`) | Pending |
| **`notifications`** (`requestPermission`, `schedule`, `setBadge`) | `Native.notifications.*` | Partial | Implemented | Implemented (`UNUserNotificationCenter` / iOS 16+ `setBadgeCount`) | Implemented (Stub / Local) | Implemented (`UNUserNotificationCenter`) | Pending |
| **`filePicker`** (`pickFile`, `saveFile`) | `Native.filePicker.*` | Partial | Implemented | Implemented (`UIDocumentPicker`) | Implemented (`GetOpenFileNameW`) | Implemented (`NSOpenPanel` / `NSSavePanel`) | Pending |
| **`biometrics`** (`isSupported`, `authenticate`) | `Native.biometrics.*` | Partial | Implemented | Implemented (`LocalAuthentication`) | Pending | Planned (`LocalAuthentication`) | Pending |
| **`location`** (`getCurrent`, `requestPermission`) | `Native.location.*` | Partial | Implemented | Implemented (`CoreLocation`) | Pending | Planned (`CoreLocation`) | Pending |
| **`camera` / `microphone`** | `Native.camera.*` / `microphone.*` | Planned | Pending | Pending | Pending | Planned (`AVFoundation`) | Pending |
