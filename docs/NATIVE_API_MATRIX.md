# PingNative Native API Matrix

## Capability & Naming Model
- **Public TypeScript API (`@pingnative/core`)**: Exported as lowercase **`native`** (`import { native } from "@pingnative/core"`).
- **Capability Separation (`crates/pingnative-runtime/src/native.rs`)**:
  - `supported` (`get_module_capabilities`): Static OS platform applicability (`Supported` / `Limited` / `Unavailable`).
  - `implemented` (`is_module_implemented` / `is_method_implemented`): Whether a real native adapter is wired for the target platform.
  - `hardware_available`: Runtime hardware & OS permission state (`checkPermissions` queries live Apple TCC / Android / browser state when available).
  - `available` (`isAvailable()`): True **only** when `supported && implemented && hardware_available`. Unimplemented modules fail with `UNSUPPORTED` / `UNAVAILABLE` and never silently fall back to plaintext storage or fabricated sensor readings.
- **Standardized Structured Error Codes**: `UNAVAILABLE`, `PERMISSION_DENIED`, `CANCELLED`, `UNSUPPORTED`, `TIMEOUT`, `INVALID_ARGUMENT`, `HARDWARE_ERROR`.
- **Standardized Filesystem API**: `native.filesystem.readFile(path)`, `writeFile(path, data)`, `deleteFile(path)`, `exists(path)`, `listDir(path)` — strictly sandboxed via `canonicalize` + symlink-escape & `..` traversal rejection.
- **Cryptographic Vault Isolation & Redaction (`security.rs`)**:
  - **Android**: `AndroidKeyStore` AES-256-GCM sealing `EncryptedSharedPreferences`.
  - **iOS**: Apple Keychain (`kSecClassGenericPassword`, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, `CFBundleIdentifier` + optional `PINGNATIVE_KEYCHAIN_ACCESS_GROUP` -> `kSecAttrAccessGroup`).
  - **macOS**: Apple Keychain (`Security.framework`, domain-separated **SHA-256** of bundle ID + vault path, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, optional `kSecAttrAccessGroup`).
  - **Windows**: Win32 DPAPI (`CryptProtectData` / `CryptUnprotectData`).
  - **Linux**: Freedesktop Secret Service (`libsecret-1.so.0`, SHA-256 vault scoping, fails closed without keyring daemon — zero plaintext fallback).
  - **Log Redaction**: `redact_sensitive_for_log` scrubs Bearer tokens, `Authorization`, JSON `token`/`secret`/`password`/`apiKey` fields, and session prefixes (`pn_tok_*`) from error strings.

## Generated Capability Matrix (`pingnative docs-matrix`)
> Synced against `pingnative_runtime::{get_module_capabilities, is_method_implemented}` in `crates/pingnative-runtime/src/native.rs` (`pingnative docs-matrix`, `0.1.0-alpha.5`). Note: Windows `notifications`, `biometrics.authenticate`, `bluetooth.scan`/`bluetoothLE.scan`, and Linux `camera.capture` remain `Pending` rather than overclaiming probes/fallbacks as full hardware capture.

| Module (`native.<mod>`) | Web (`support`) | Android (`impl`) | iOS (`impl`) | Windows (`impl`) | macOS (`impl`) | Linux (`impl`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`native.device`** (Device Hardware Info) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.battery`** (Battery Level & Charging) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.network`** (Network Reachability) | limited | Implemented | Implemented | Pending | Implemented | Implemented |
| **`native.fetch`** (HTTP / TLS Networking) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.filesystem`** (Sandboxed Filesystem (`readFile`, `writeFile`, `deleteFile`, `exists`, `listDir`)) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.secureStorage`** (Encrypted Key-Value Vault) | unavailable | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.clipboard`** (System Clipboard) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.dialog`** (Native Modal Dialogs) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.notifications`** (Local Desktop / Push Notifications) | limited | Implemented | Implemented | Pending | Implemented | Implemented |
| **`native.filePicker`** (Native File Open / Save Picker) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.haptics`** (Haptic Feedback) | limited | Implemented | Implemented | Unavailable | Unavailable | Unavailable |
| **`native.geolocation`** (GPS / Location Coordinates) | limited | Implemented | Implemented | Pending | Implemented | Pending |
| **`native.biometrics`** (Biometric Auth (Fingerprint / Face)) | limited | Implemented | Implemented | Pending | Implemented | Implemented |
| **`native.camera`** (Camera Capture) | limited | Implemented | Implemented | Pending | Implemented | Pending |
| **`native.videoRecorder`** (Video Capture Recorder) | limited | Implemented | Pending | Pending | Pending | Pending |
| **`native.microphone`** (Audio / Microphone Recording) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.audioPlayer`** (Audio Playback (`play`, `pause`, `stop`, `seek`, `setVolume`)) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.bluetooth`** (Classic Bluetooth / Radio) | limited | Implemented | Pending | Pending | Implemented | Implemented |
| **`native.bluetoothLE`** (Bluetooth Low Energy (`isEnabled`, `scan`)) | limited | Implemented | Implemented | Pending | Implemented | Implemented |
| **`native.contacts`** (OS Contacts Reader) | limited | Implemented | Implemented | Pending | Implemented | Pending |
| **`native.share`** (Native Share Sheet / Intent) | limited | Implemented | Implemented | Pending | Implemented | Implemented |
| **`native.backgroundTask`** (Background Task Lifecycle) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.permissions`** (OS Runtime Permission Queries) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.accelerometer`** (Accelerometer Hardware Sensor) | limited | Implemented | Pending | Pending | Pending | Pending |
| **`native.gyroscope`** (Gyroscope Hardware Sensor) | limited | Implemented | Pending | Pending | Pending | Pending |
| **`native.magnetometer`** (Magnetometer Hardware Sensor) | limited | Implemented | Pending | Pending | Pending | Pending |
| **`native.orientation`** (Device Orientation Sensor) | limited | Implemented | Pending | Pending | Pending | Pending |
