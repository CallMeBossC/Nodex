fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "macos" {
        println!("cargo:rerun-if-changed=src/macos/bridge.h");
        println!("cargo:rerun-if-changed=src/macos/bridge.m");

        cc::Build::new()
            .file("src/macos/bridge.m")
            .include("src/macos")
            .flag("-fobjc-arc")
            .flag("-mmacosx-version-min=13.0")
            .flag("-Wno-deprecated-declarations")
            .compile("nodex_macos_bridge");

        for fw in [
            "CoreFoundation",
            "CoreGraphics",
            "CoreMedia",
            "CoreVideo",
            "VideoToolbox",
            "ScreenCaptureKit",
            "ApplicationServices",
            "AppKit",
            "Foundation",
            "IOSurface",
            "IOKit",
        ] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    }
}
