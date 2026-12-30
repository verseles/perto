use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=src/macos/observer.m");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => panic!("Unsupported macOS architecture"),
    };
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = dir.join("observer.o");
    let archive = dir.join("libperto_observer.a");
    let status = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-arch",
            arch,
            "-mmacosx-version-min=11.0",
            "-fobjc-arc",
            "-fblocks",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-c",
            "src/macos/observer.m",
            "-o",
        ])
        .arg(&object)
        .status()
        .expect("Install Xcode Command Line Tools");
    assert!(status.success(), "CoreBluetooth bridge compilation failed");
    let status = Command::new("xcrun")
        .args(["ar", "-rcs"])
        .arg(archive)
        .arg(object)
        .status()
        .expect("Install Xcode Command Line Tools");
    assert!(status.success(), "CoreBluetooth bridge archive failed");
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=perto_observer");
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=framework=CoreBluetooth");
}
