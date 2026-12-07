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
> Synced against `pingnative_runtime::{get_module_capabilities, is_method_implemented}` in `crates/pingnative-runtime/src/native.rs`.

| Module (`native.<mod>`) | Web (`support`) | Android (`impl`) | iOS (`impl`) | Windows (`impl`) | macOS (`impl`) | Linux (`impl`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`native.device`** (`getInfo`) | limited | Implemented | Implemented | Implemented | Implemented (`NSProcessInfo`/`sysctl`) | Implemented (`/etc/os-release` + DMI) |
| **`native.battery`** (`getInfo`) | limited | Implemented | Implemented | Implemented (`GetSystemPowerStatus`) | Implemented (`IOKit`) | Implemented (`/sys/class/power_supply`) |
| **`native.network`** (`getStatus`) | limited | Implemented | Implemented | Pending | Implemented (`NWPathMonitor`) | Implemented (`/sys/class/net`) |
| **`native.fetch`** (`request`, `get`, `post`, `json`, `text`) | limited | Implemented (`HttpURLConnection`) | Implemented (`URLSession`) | Implemented (`WinHTTP` TLS) | Implemented (`NSURLSession` TLS) | Implemented (`libssl.so` strict CA/SAN TLS) |
| **`native.filesystem`** (`readFile`, `writeFile`, `deleteFile`, `exists`, `listDir`) | limited | Implemented | Implemented | Implemented | Implemented | Implemented |
| **`native.secureStorage`** (`get`, `set`, `has`, `remove`, `clear`) | unavailable | Implemented (Keystore AES-GCM) | Implemented (Keychain) | Implemented (DPAPI) | Implemented (Keychain SHA-256 scope) | Implemented (Secret Service `libsecret-1`) |
| **`native.clipboard`** (`read`, `write`) | limited | Implemented | Implemented | Implemented (`CF_UNICODETEXT`) | Implemented (`NSPasteboard`) | Implemented (`wl-copy`/`wl-paste`/`xclip`/`xsel`) |
| **`native.dialog`** (`alert`) | limited | Implemented | Implemented | Implemented (`MessageBoxW`) | Implemented (`NSAlert`) | Implemented (`zenity`/`kdialog`) |
| **`native.notifications`** (`schedule`, `register`, `cancel`) | limited | Pending | Implemented (`UNUserNotificationCenter`) | Pending | Implemented (`UNUserNotificationCenter`) | Implemented (`org.freedesktop.Notifications` D-Bus) |
| **`native.filePicker`** (`pickFile`, `pickSaveFile`, `pickMultiple`, `pickDirectory`, `pick`) | limited | Pending | Implemented (`UIDocumentPickerViewController`) | Pending | Implemented (`NSOpenPanel`/`NSSavePanel`) | Implemented (`zenity`/`kdialog` single/save) |
| **`native.haptics`** (`impact`, `notification`, `selectionChanged`) | limited | Implemented | Implemented | Unavailable | Unavailable | Unavailable |
| **`native.geolocation`** (`getCurrentPosition`) | limited | Pending (`maps` `geo:` intent & perms only) | Implemented (`CLLocationManager`) | Pending | Implemented (`CLLocationManager`) | Pending |
| **`native.biometrics`** (`authenticate`, `getBiometryType`) | limited | Pending | Implemented (`LAContext` Face ID / Touch ID) | Pending | Implemented (`LAContext` Touch ID) | Pending |
| **`native.camera`** (`capture`, `hasFlash`) | limited | Pending (launch intent only) | Implemented (`AVCaptureDevice`/`UIImagePickerController`) | Pending | Implemented (`AVCaptureSession` + `AVCapturePhotoOutput`) | Pending |
| **`native.microphone`** (`record`, `stop`) | limited | Pending | Implemented (`AVAudioRecorder` + `AVAudioSession`) | Pending | Implemented (`AVAudioRecorder` AAC) | Pending |
| **`native.audioPlayer`** (`play`, `pause`, `stop`, `seek`, `setVolume`) | limited | Pending | Implemented (`AVAudioPlayer`) | Pending | Implemented (`AVAudioPlayer`) | Pending |
| **`native.bluetoothLE`** (`isEnabled`, `scan`) | limited | Pending | Implemented (`CBCentralManager`) | Pending | Implemented (`CBCentralManager`) | Pending |
| **`native.bluetooth`** (`isEnabled`, `scan`) | limited | Pending | Pending (`connect`/RFCOMM unsupported) | Pending | Implemented (BLE `scan`; RFCOMM `connect` unsupported) | Pending |
| **`native.contacts`** (`getAll`) | limited | Pending | Implemented (`CNContactStore`) | Pending | Implemented (`CNContactStore`) | Pending |
| **`native.share`** (`share`, `canShare`) | limited | Implemented | Implemented (`UIActivityViewController`) | Pending | Implemented (`NSSharingServicePicker`) | Pending |
| **`native.backgroundTask`** (`register`, `finish`) | unavailable | Pending | Implemented (`beginBackgroundTask`) | Pending | Implemented (`NSProcessInfo` activity) | Pending |
| **`native.permissions`** (`check`, `request`) | limited | Implemented | Implemented (live Apple TCC status) | Implemented | Implemented (live Apple TCC status) | Implemented |
