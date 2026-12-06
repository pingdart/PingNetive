# Security Policy (`SECURITY.md`)

## Supported Versions (`v0.1.0-alpha.1` Developer Preview)

PingNative `v0.1.0-alpha.1` is an **early Developer Preview** release. Production deployments handling regulated financial, healthcare, or high-sensitivity credentials should perform an independent security audit before shipping.

## Security Architecture & Verified Controls

1. **Zero Embedded JavaScript Runtime or WebView in Native Binaries**
   - Native desktop and mobile executables AOT-compile the supported TypeScript/React subset via `pingnative-compiler` into native machine code. No Node.js, V8, Hermes, JavaScriptCore, Electron, or WebView bridge is embedded in standalone native targets.

2. **Hardware/OS-Backed Secure Storage (`native.secureStorage`)**
   - **Android**: `AndroidKeyStore` AES-256-GCM sealing `EncryptedSharedPreferences`.
   - **iOS**: Apple Keychain (`kSecClassGenericPassword`, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, `CFBundleIdentifier` scoping, optional `kSecAttrAccessGroup` via `PINGNATIVE_KEYCHAIN_ACCESS_GROUP`).
   - **macOS**: Apple Keychain (`Security.framework`, domain-separated SHA-256 of bundle ID + vault path, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, optional `kSecAttrAccessGroup`).
   - **Windows**: Win32 DPAPI (`CryptProtectData` / `CryptUnprotectData`).
   - **Linux**: Freedesktop Secret Service (`libsecret-1.so.0` with SHA-256 vault scoping). Fails closed (`UNAVAILABLE`) if no keyring daemon is active — **never falls back to plaintext files**.
   - **Web**: `native.secureStorage` intentionally fails closed (`UNAVAILABLE`) in browser contexts.

3. **Cryptographic Integrity & Log Redaction (`crates/pingnative-runtime/src/security.rs`)**
   - SHA-256 implementation (`security::sha256_bytes`) is verified against NIST FIPS 180-4 single-block, multi-block, and 1000-byte CAVP test vectors (`sha256_matches_nist_test_vectors`). Note: cryptographic primitives in `v0.1.0-alpha.1` should be swapped/audited alongside a standard crate (`sha2` + OS crypto) prior to GA security certification.
   - `redact_sensitive_for_log` scrubs `Authorization: Bearer ...`, `pn_tok_*` tokens, and JSON `token`/`secret`/`password`/`apiKey` fields before logging or surfacing error messages.
   - Example app (`examples/my-app/app/login/page.tsx`) gates demo `pn_tok_*` session token sealing strictly behind `os.isDebug` so release builds do not embed demo session issuance.

4. **Sandboxed Filesystem (`native.filesystem`)**
   - Canonicalizes base application storage directories and target paths, rejecting `..` path traversal, absolute escapes, and symlink escapes outside the app sandbox.

5. **TLS & Network Security (`native.fetch`)**
   - Uses OS-verified TLS stacks (`HttpURLConnection` / `NSURLSession` / `WinHTTP` / OpenSSL `libssl.so` strict CA & hostname verification), rejecting expired, self-signed, or mismatched certificates and malformed HTTP/chunked payloads (`http_parser_rejects_malformed_decodes_chunked_and_redacts_secrets`).

## Known Limitations in `v0.1.0-alpha.1`

- Signed/notarized desktop installers (`--sign`, `--notarize`), Android Play release keystores (`PINGNATIVE_ANDROID_KEYSTORE*`), and signed iOS `.ipa` archives require user/organization certificates.
- Linux ELF security tests (`linux_tls_and_secret_service_fail_closed_under_invalid_conditions`) require Linux + `libssl.so` + `libsecret-1` and run on Linux runners rather than macOS hosts.

## Reporting a Vulnerability

Please open a private security advisory on GitHub or contact the repository maintainers before public disclosure so fixes and advisories can be coordinated.
