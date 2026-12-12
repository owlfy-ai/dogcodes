fn main() {
    build_browser_host();
    println!(
        "cargo:rustc-env=DOGCODES_BUILD_TARGET={}",
        std::env::var("TARGET").expect("Cargo target")
    );
    // Tauri embeds cached icon bytes; track their sources so replacing an icon
    // also refreshes the macOS Dock icon on the next development build.
    println!("cargo:rerun-if-changed=icons");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Info.plist");
        let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("manifest directory");
        println!(
            "cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{manifest}/Info.plist"
        );
    }
    tauri_build::build();
}

// The CEF process has its own entry point and bundle identity. Build it in
// a separate target directory so it never contends for the desktop build lock.
// Only the small launcher is embedded. Chromium is provisioned at runtime.
fn build_browser_host() {
    use std::{env, path::PathBuf, process::Command};
    let target = env::var("TARGET").unwrap();
    let directory = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("cef-host");
    let manifest = "../../../crates/cef-view/Cargo.toml";
    println!("cargo:rerun-if-changed=../../../crates/cef-view");
    println!("cargo:rerun-if-changed=../../../Cargo.lock");
    let mut command = Command::new(env::var_os("CARGO").unwrap());
    command
        .args([
            "build",
            "--manifest-path",
            manifest,
            "--bin",
            "cef-view",
            "--target",
            &target,
            "--target-dir",
        ])
        .arg(&directory)
        .args(["--locked", "--offline"])
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env("CARGO_PROFILE_RELEASE_STRIP", "symbols");
    let release = env::var("PROFILE").unwrap() == "release";
    if release {
        command.arg("--release");
    }
    let status = command.status().expect("build CEF host");
    assert!(status.success(), "CEF host build failed");
    let binary = directory
        .join(&target)
        .join(if release { "release" } else { "debug" })
        .join(if target.contains("windows") {
            "cef-view.exe"
        } else {
            "cef-view"
        });
    println!("cargo:rustc-env=DOGCODES_CEF_HOST={}", binary.display());
}
