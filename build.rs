//! Gives deckhand.exe its icon (ui/deckhand.ico) on Windows GNU toolchains.
//! If no resource compiler is found the build still works, just without it.

use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=ui/deckhand.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu")
    {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc = out.join("deckhand.rc");
    let ico = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("ui").join("deckhand.ico");
    let ico = ico.to_string_lossy().replace('\\', "/");
    std::fs::write(&rc, format!("1 ICON \"{ico}\"\n")).unwrap();
    let obj = out.join("deckhand-icon.o");
    for tool in ["x86_64-w64-mingw32-windres", "windres", "llvm-windres"] {
        let ok = Command::new(tool)
            .arg(&rc)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&obj)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            println!("cargo:rustc-link-arg-bins={}", obj.display());
            return;
        }
    }
    println!("cargo:warning=no windres found: deckhand.exe will have no icon");
}
