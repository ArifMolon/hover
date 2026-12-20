fn main() {
    // The pack's product name, set by scripts/build-macos-app.sh.
    println!("cargo:rerun-if-env-changed=HOVER_BRAND");
    let brand = std::env::var("HOVER_BRAND")
        .ok()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Hover".into());
    println!("cargo:rustc-env=BRAND={brand}");
    // A tenant pack's id and admin address; empty for a plain pack.
    for key in ["HOVER_TENANT", "HOVER_ADMIN"] {
        println!("cargo:rerun-if-env-changed={key}");
        let value = std::env::var(key).unwrap_or_default();
        println!("cargo:rustc-env={}={value}", &key[6..]);
    }
    #[cfg(feature = "desktop")]
    tauri_build::build();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=native/desktop.m");
        println!("cargo:rerun-if-changed=native/studio-input.m");
        println!("cargo:rerun-if-changed=native/system-plane.h");
        cc::Build::new()
            // A C string literal, so desktop.m can write @BRAND.
            .define("BRAND", format!("{brand:?}").as_str())
            .file("native/desktop.m")
            .file("native/studio-input.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .flag("-mmacosx-version-min=14.0")
            .compile("desktop");
        // Objective-C availability checks use the Apple compiler runtime on older deployment targets.
        let clang = std::process::Command::new("xcrun")
            .args(["clang", "-print-resource-dir"])
            .output()
            .expect("Apple command line tools required");
        assert!(
            clang.status.success(),
            "xcrun clang -print-resource-dir failed: {}",
            String::from_utf8_lossy(&clang.stderr)
        );
        let root = String::from_utf8(clang.stdout).expect("Toolchain location");
        let root = root.trim();
        assert!(!root.is_empty(), "Empty clang resource directory");
        println!("cargo:rustc-link-search=native={root}/lib/darwin");
        println!("cargo:rustc-link-lib=static=clang_rt.osx");
        for library in [
            "AppKit",
            "CoreGraphics",
            "QuartzCore",
            "Foundation",
            "ApplicationServices",
            "Vision",
            "ImageIO",
            "ScreenCaptureKit",
            "CoreMedia",
            "CoreVideo",
            "VideoToolbox",
            "AVFoundation",
            "CoreAudio",
            "AudioToolbox",
        ] {
            println!("cargo:rustc-link-lib=framework={library}");
        }
    }
}
