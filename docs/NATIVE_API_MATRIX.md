# PingNative Native API Matrix

## Capability & Naming Model
- **Public TypeScript API (`@pingnative/core`)**: Exported as lowercase **`native`** (`import { native } from "@pingnative/core"`).
- **Capability Separation (`crates/pingnative-runtime/src/native.rs`)**:
  - `supported` (`get_module_capabilities`): Static OS platform applicability (`Supported` / `Limited` / `Unavailable`).
  - `implemented` (`is_module_implemented` / `is_method_implemented`): Whether a real native adapter is wired for the target platform.
  - `hardware_available`: Runtime hardware state (e.g. battery presence, overrideable for headless tests).
  - `available` (`isAvailable()`): True **only** when `supported && implemented && hardware_available`. Unimplemented modules fail with `UNSUPPORTED` / `UNAVAILABLE` and never silently fall back to plaintext storage or fabricated sensor readings.
- **Standardized Filesystem API**: `native.filesystem.readFile(path)`, `writeFile(path, data)`, `deleteFile(path)`, `exists(path)`, `listDir(path)` — strictly sandboxed via `canonicalize` + symlink-escape & `..` traversal rejection.
- **Cryptographic Vault Isolation & Redaction (`security.rs`)**:
  - **Android**: `AndroidKeyStore` AES-256-GCM sealing `EncryptedSharedPreferences`.
  - **iOS**: Apple Keychain (`kSecClassGenericPassword`, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, `CFBundleIdentifier` + optional `PINGNATIVE_KEYCHAIN_ACCESS_GROUP` -> `kSecAttrAccessGroup`).
  - **macOS**: Apple Keychain (`Security.framework`, domain-separated **SHA-256** of bundle ID + vault path, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, optional `kSecAttrAccessGroup`).
  - **Windows**: Win32 DPAPI (`CryptProtectData` / `CryptUnprotectData`).
  - **Linux**: Freedesktop Secret Service (`libsecret-1.so.0`, SHA-256 vault scoping, fails closed without keyring daemon — zero plaintext fallback).
  - **Log Redaction**: `redact_sensitive_for_log` scrubs Bearer tokens, `Authorization`, JSON `token`/`secret`/`password`/`apiKey` fields, and session prefixes (`pn_tok_*`) from error strings.

## Generated Capability Matrix (`cargo run -p pingnative-cli -- docs-matrix`)
> Generated directly from `pingnative_runtime::{get_module_capabilities, is_method_implemented}` in `crates/pingnative-runtime/src/native.rs`.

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
| **`native.notifications`** (`schedule`, `register`) | limited | Pending | Implemented (`UNUserNotificationCenter`) | Pending | Implemented (`UNUserNotificationCenter`) | Implemented (`org.freedesktop.Notifications` D-Bus) |
| **`native.filePicker`** (`pickFile`, `pickSaveFile`) | limited | Pending | Pending | Pending | Implemented (`NSOpenPanel`/`NSSavePanel`) | Implemented (`zenity`/`kdialog`) |
| **`native.haptics`** (`impact`, `notification`, `selectionChanged`) | limited | Implemented | Implemented | Unavailable | Unavailable | Unavailable |
| **`native.geolocation`** (`getCurrentPosition`) | limited | Pending (`maps` `geo:` intent & perms only) | Pending | Pending | Pending | Pending |
| **`native.biometrics`** (`authenticate`) | limited | Pending | Pending | Pending | Pending | Pending |
| **`native.camera`** (`capture`) | limited | Pending (camera launch intent only) | Pending | Pending | Pending | Pending |
| **`native.microphone`** (`record`) | limited | Pending | Pending | Pending | Pending | Pending |
| **`native.bluetooth`** (`scan`) | limited | Pending | Pending | Pending | Pending | Pending |
