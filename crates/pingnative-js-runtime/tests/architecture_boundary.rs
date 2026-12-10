//! Architecture boundary for the JavaScript semantic runtime.
//!
//! The crate provides semantics, not evaluation, so its production dependency list must stay
//! empty. In particular it must never depend on the compiler (and so can never pull a source
//! evaluator into a generated application) or on an embedded JavaScript engine. Dev-dependencies
//! are allowed because they are not part of the shipped library.

use std::fs;
use std::path::Path;

#[test]
fn library_has_no_production_dependencies() {
    let manifest = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
        .expect("read Cargo.toml");

    let mut in_dependencies = false;
    let mut entries = Vec::new();
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_dependencies = trimmed == "[dependencies]";
            continue;
        }
        if in_dependencies && !trimmed.is_empty() && !trimmed.starts_with('#') {
            entries.push(trimmed.to_string());
        }
    }
    assert!(
        entries.is_empty(),
        "pingnative-js-runtime must have no production dependencies, found: {entries:?}"
    );
    assert!(
        !manifest.contains("pingnative-compiler"),
        "pingnative-js-runtime must never depend on pingnative-compiler"
    );
}

#[test]
fn library_sources_forbid_unsafe_code() {
    let lib = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"))
        .expect("read lib.rs");
    assert!(lib.contains("#![forbid(unsafe_code)]"));
}
