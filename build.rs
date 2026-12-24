// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    compile_icon();
}

#[cfg(windows)]
fn compile_icon() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/icon.ico");
            res.compile()
                .expect("failed to compile Windows icon resource");
        }
        Ok("gnu") => compile_windres(),
        _ => {}
    }
}

#[cfg(windows)]
fn compile_windres() {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let icon = std::fs::canonicalize("assets/icon.ico").expect("icon.ico");
    let icon_path = icon.to_string_lossy().replace('\\', "/");
    let rc_path = out_dir.join("albero-icon.rc");
    std::fs::write(&rc_path, format!("1 ICON \"{icon_path}\"\n")).expect("write icon resource");

    let target = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "pe-i386",
        _ => "pe-x86-64",
    };
    let object = out_dir.join("albero-icon.o");
    let mut windres = Command::new("windres");
    let has_gcc = Command::new("gcc")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok();
    if !has_gcc {
        let preprocessor = out_dir.join("albero-preprocess.cmd");
        std::fs::write(
            &preprocessor,
            format!("@echo off\r\ntype \"{}\"\r\n", rc_path.display()),
        )
        .expect("write pass-through preprocessor");
        windres.arg(format!("--preprocessor={}", preprocessor.display()));
    }
    let status = windres
        .arg("-I")
        .arg(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .arg("-F")
        .arg(target)
        .arg("-O")
        .arg("coff")
        .arg(&rc_path)
        .arg(&object)
        .status()
        .expect("run windres");
    assert!(status.success(), "failed to compile Windows icon resource");
    println!("cargo:rustc-link-arg={}", object.display());
}
