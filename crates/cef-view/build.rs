fn main() {
    println!("cargo:rerun-if-changed=src/mac.m");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "macos" {
        cc::Build::new()
            .file("src/mac.m")
            .flag("-fobjc-arc")
            .flag("-Wno-unused-parameter")
            .compile("cef_cocoa");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
}
