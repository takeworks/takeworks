//! Links the small library of the Mac compiler that ONNX Runtime needs to ask for the version of macOS.

use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let folder = Command::new("clang").arg("--print-runtime-dir").output().ok().filter(|done| done.status.success());
    if let Some(folder) = folder {
        println!("cargo::rustc-link-search=native={}", String::from_utf8_lossy(&folder.stdout).trim());
        println!("cargo::rustc-link-lib=static=clang_rt.osx");
    }
}
