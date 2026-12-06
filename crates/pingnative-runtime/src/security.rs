//! Cryptographic hashing, domain-separated vault scoping, and secret redaction.

use std::path::Path;

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Computes FIPS 180-4 SHA-256 over `input` with zero external crates.
pub fn sha256(input: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((input.len() + 9 + 63) & !63);
    padded.extend_from_slice(input);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for block in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    let mut digest = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

pub fn sha256_hex(input: &[u8]) -> String {
    let digest = sha256(input);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Derives a collision-resistant, domain-separated secure-storage namespace
/// incorporating explicit bundle identity and storage directory using SHA-256.
pub fn derive_vault_service_id(bundle_or_pkg: Option<&str>, secure_dir: &Path) -> String {
    let raw_id = bundle_or_pkg
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            std::env::var("PINGNATIVE_BUNDLE_ID")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| {
            std::env::var("PINGNATIVE_PACKAGE_NAME")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| "dev.pingnative.app".to_string());

    let slug: String = raw_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();

    let canonical = std::fs::canonicalize(secure_dir).unwrap_or_else(|_| secure_dir.to_path_buf());
    let domain_input = format!(
        "pingnative.vault.v2\0{}\0{}",
        raw_id,
        canonical.to_string_lossy()
    );
    let hex = sha256_hex(domain_input.as_bytes());
    format!("dev.pingnative.vault.{slug}.{}", &hex[..32])
}

/// Redacts common bearer tokens, credentials, and JSON secret fields before logging or exposing error text.
pub fn redact_sensitive_for_log(input: &str) -> String {
    let mut out = input.to_string();

    for scheme in ["Bearer ", "bearer ", "Basic ", "basic ", "Token ", "token "] {
        let mut search_from = 0usize;
        while let Some(rel) = out[search_from..].find(scheme) {
            let start = search_from + rel + scheme.len();
            let end = out[start..]
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | ']' | '}')
                })
                .map(|r| start + r)
                .unwrap_or(out.len());
            out.replace_range(start..end, "<REDACTED>");
            search_from = start + "<REDACTED>".len();
        }
    }

    for key in [
        "authorization",
        "token",
        "access_token",
        "refresh_token",
        "secret",
        "password",
        "apiKey",
        "api_key",
    ] {
        out = redact_json_field_case_insensitive(&out, key);
    }

    let mut search_from = 0usize;
    while let Some(rel) = out[search_from..].find("pn_tok_") {
        let pos = search_from + rel;
        let end = out[pos..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ')' | ']' | '}'))
            .map(|r| pos + r)
            .unwrap_or(out.len());
        out.replace_range(pos..end, "<REDACTED>");
        search_from = pos + "<REDACTED>".len();
    }

    out
}

fn redact_json_field_case_insensitive(text: &str, field: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let needle = format!("\"{}\"", field.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;

    while let Some(rel) = lower[cursor..].find(&needle) {
        let idx = cursor + rel;
        let after_key = idx + needle.len();
        out.push_str(&text[cursor..after_key]);
        let rest = &text[after_key..];
        let ws_len = rest.len() - rest.trim_start().len();
        out.push_str(&rest[..ws_len]);
        let after_ws = &rest[ws_len..];
        if let Some(after_colon) = after_ws.strip_prefix(':') {
            out.push(':');
            let val_ws = after_colon.len() - after_colon.trim_start().len();
            out.push_str(&after_colon[..val_ws]);
            let val_start = &after_colon[val_ws..];
            if let Some(in_str) = val_start.strip_prefix('"') {
                let mut esc = false;
                let mut str_end = in_str.len();
                for (i, ch) in in_str.char_indices() {
                    if esc {
                        esc = false;
                    } else if ch == '\\' {
                        esc = true;
                    } else if ch == '"' {
                        str_end = i;
                        break;
                    }
                }
                out.push_str("\"[REDACTED]\"");
                cursor = after_key
                    + ws_len
                    + 1
                    + val_ws
                    + 1
                    + str_end
                    + usize::from(in_str.get(str_end..).is_some_and(|s| s.starts_with('"')));
                continue;
            }
            cursor = after_key + ws_len + 1 + val_ws;
            continue;
        }
        cursor = after_key + ws_len;
    }

    out.push_str(&text[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn sha256_matches_nist_test_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // NIST FIPS 180-4 2-block (448-bit) and 1000-byte CAVP test vectors
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        let one_k = vec![b'a'; 1000];
        assert_eq!(
            sha256_hex(&one_k),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
    }

    #[test]
    fn vault_service_id_isolates_bundle_and_directory() {
        let dir_a = PathBuf::from("/tmp/pingnative_vault_a");
        let dir_b = PathBuf::from("/tmp/pingnative_vault_b");
        let svc_1 = derive_vault_service_id(Some("com.example.one"), &dir_a);
        let svc_2 = derive_vault_service_id(Some("com.example.two"), &dir_a);
        let svc_3 = derive_vault_service_id(Some("com.example.one"), &dir_b);
        assert_ne!(svc_1, svc_2);
        assert_ne!(svc_1, svc_3);
        assert!(svc_1.starts_with("dev.pingnative.vault.com.example.one."));
    }

    #[test]
    fn redacts_tokens_and_json_credentials() {
        let raw = r#"HTTP 401: Authorization: Bearer eyJhbGci.sig {"token":"secret123","user":"ada"} auth=pn_tok_abc@dev"#;
        let clean = redact_sensitive_for_log(raw);
        assert!(!clean.contains("eyJhbGci.sig"));
        assert!(!clean.contains("secret123"));
        assert!(!clean.contains("pn_tok_abc@dev"));
        assert!(clean.contains("\"user\":\"ada\""));
    }
}
