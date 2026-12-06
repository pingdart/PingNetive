use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/macos_host.m");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "macos" {
        return;
    }

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "aarch64".to_string());
    let clang_arch = match target_arch.as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        other => other,
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let obj_path = out_dir.join("macos_host.o");
    let lib_path = out_dir.join("libpingnative_macos_host.a");

    let compile_status = Command::new("xcrun")
        .args([
            "clang",
            "-c",
            "-fobjc-arc",
            "-O2",
            "-arch",
            clang_arch,
            "-mmacosx-version-min=13.0",
            "-Wall",
            "-Wextra",
            "-Werror",
            "src/macos_host.m",
            "-o",
        ])
        .arg(&obj_path)
        .status()
        .expect("failed to invoke xcrun clang for macos_host.m");
    assert!(
        compile_status.success(),
        "clang failed compiling src/macos_host.m"
    );

    if lib_path.exists() {
        let _ = std::fs::remove_file(&lib_path);
    }
    let ar_status = Command::new("xcrun")
        .args(["ar", "rcs"])
        .arg(&lib_path)
        .arg(&obj_path)
        .status()
        .expect("failed to invoke xcrun ar");
    assert!(ar_status.success(), "ar failed archiving macos_host.o");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=pingnative_macos_host");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=CoreGraphics");
    println!("cargo:rustc-link-lib=framework=CoreText");
    println!("cargo:rustc-link-lib=framework=Foundation");
}
