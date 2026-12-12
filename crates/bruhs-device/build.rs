use std::{env, path::Path, str};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("ios") {
        return;
    }
    println!("cargo:rerun-if-changed=src/scanner.m");
    let mut build = cc::Build::new();
    build.file("src/scanner.m").flag("-fobjc-arc");
    build.compile("bruhs_scanner");
    println!("cargo:rustc-link-lib=framework=AVFoundation");
    println!("cargo:rustc-link-lib=framework=QuartzCore");

    // Objective-C @available checks use compiler-rt. Rust skips Clang's default
    // libraries, so ask the same compiler for the selected device/simulator runtime.
    let runtime = build
        .get_compiler()
        .to_command()
        .arg("-print-libgcc-file-name")
        .output()
        .expect("locate the iOS Clang runtime");
    assert!(
        runtime.status.success(),
        "Clang could not locate its runtime"
    );
    let path = Path::new(
        str::from_utf8(&runtime.stdout)
            .expect("Clang runtime path")
            .trim(),
    );
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("lib"))
        .filter(|name| name.starts_with("clang_rt.") && path.is_file())
        .expect("expected a Clang runtime archive in Xcode");
    println!(
        "cargo:rustc-link-search=native={}",
        path.parent().expect("Clang runtime directory").display()
    );
    println!("cargo:rustc-link-lib=static:-bundle={name}");
}
