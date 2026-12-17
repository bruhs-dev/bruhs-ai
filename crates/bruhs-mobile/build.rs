use std::{env, path::PathBuf};

fn main() {
    // CoreSimulator's Security.framework reads simulated entitlements from
    // the executable. Signing the macOS-hosted process with iOS entitlements
    // instead can prevent the simulator from launching it.
    println!("cargo:rerun-if-changed=ios/Simulator.entitlements");
    let target = env::var("TARGET").expect("Cargo target");
    if target.ends_with("apple-ios-sim") || target == "x86_64-apple-ios" {
        let entitlement = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"))
            .join("Simulator.entitlements");
        std::fs::copy("ios/Simulator.entitlements", &entitlement)
            .expect("stage simulated Keychain entitlements for linking");
        for arg in [
            "-Xlinker",
            "-sectcreate",
            "-Xlinker",
            "__TEXT",
            "-Xlinker",
            "__entitlements",
            "-Xlinker",
        ] {
            println!("cargo:rustc-link-arg-bins={arg}");
        }
        println!("cargo:rustc-link-arg-bins={}", entitlement.display());
    }
}
