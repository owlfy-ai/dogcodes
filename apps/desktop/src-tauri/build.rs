fn main() {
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
