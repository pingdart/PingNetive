use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/macos_services.m");
    println!("cargo:rerun-if-changed=src/linux_services.c");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "macos" {
        let target_arch =
            env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "aarch64".to_string());
        let clang_arch = match target_arch.as_str() {
            "aarch64" => "arm64",
            "x86_64" => "x86_64",
            other => other,
        };

        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
        let obj_path = out_dir.join("macos_services.o");
        let lib_path = out_dir.join("libpingnative_macos_runtime.a");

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
                "src/macos_services.m",
                "-o",
            ])
            .arg(&obj_path)
            .status()
            .expect("failed to invoke xcrun clang for macos_services.m");
        assert!(
            compile_status.success(),
            "clang failed compiling src/macos_services.m"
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
        assert!(ar_status.success(), "ar failed archiving macos_services.o");

        println!("cargo:rustc-link-search=native={}", out_dir.display());
        println!("cargo:rustc-link-lib=static=pingnative_macos_runtime");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rustc-link-lib=framework=IOKit");
        println!("cargo:rustc-link-lib=framework=Network");
        println!("cargo:rustc-link-lib=framework=UserNotifications");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=CoreLocation");
        println!("cargo:rustc-link-lib=framework=LocalAuthentication");
        println!("cargo:rustc-link-lib=framework=CoreBluetooth");
        println!("cargo:rustc-link-lib=framework=Contacts");
        println!("cargo:rustc-link-lib=framework=WebKit");
    } else if target_os == "linux" {
        let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
        let ar = env::var("AR").unwrap_or_else(|_| "ar".to_string());
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
        let obj_path = out_dir.join("linux_services.o");
        let lib_path = out_dir.join("libpingnative_linux_runtime.a");

        let compile_status = Command::new(&cc)
            .args([
                "-c",
                "-O2",
                "-fPIC",
                "-Wall",
                "-Wextra",
                "-Werror",
                "src/linux_services.c",
                "-o",
            ])
            .arg(&obj_path)
            .status()
            .expect("failed to invoke C compiler for linux_services.c");
        assert!(
            compile_status.success(),
            "C compiler failed compiling src/linux_services.c"
        );

        if lib_path.exists() {
            let _ = std::fs::remove_file(&lib_path);
        }
        let ar_status = Command::new(&ar)
            .args(["rcs"])
            .arg(&lib_path)
            .arg(&obj_path)
            .status()
            .expect("failed to invoke ar for linux_services.o");
        assert!(ar_status.success(), "ar failed archiving linux_services.o");

        println!("cargo:rustc-link-search=native={}", out_dir.display());
        println!("cargo:rustc-link-lib=static=pingnative_linux_runtime");
        println!("cargo:rustc-link-lib=dl");
    }
}
