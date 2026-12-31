//! On Windows, put the app icon into alcyo.exe, so Explorer, the taskbar and the window title bar
//! show it. Resource 1 is also the icon GPUI loads for its windows. The version resource gives the
//! name Task Manager and the file's properties show, which otherwise fall back to "alcyo.exe".
//!
//! On the iPad, link the AlcyoLive Swift library: the Live Activity and the intents of its buttons and of the
//! Control Center control (apple/live_activity.swift, apple/listening.swift), ActivityKit being Swift only, and the
//! continued processing task that lets the local model draw in the background (apple/background_draw.swift), the
//! stand-in field that brings the keyboard back once the person put it away (apple/keyboard_standby.swift), and the
//! passive Apple Pencil force observer (apple/pencil_force.swift).

use std::process::Command;
use std::{env, fs, path::PathBuf};

const NAME: &str = "Alcyo";

fn main() {
    let icon = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../packaging/icons/icon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios") {
        live_library();
        return;
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        storekit_library_macos();
        return;
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = icon.canonicalize().expect("packaging/icons/icon.ico is missing; run packaging/icons/make.sh");
    // Written here rather than kept beside the crate, so the icon's path is absolute and the resource
    // compiler finds it whatever directory it runs in. A canonical Windows path starts with \\?\,
    // which rc.exe does not take.
    let path = icon.display().to_string();
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path).replace('\\', "\\\\");
    let rc = PathBuf::from(env::var("OUT_DIR").unwrap()).join("alcyo.rc");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    // FILEVERSION takes four numbers: 0.33.0 -> 0,33,0,0; anything after a '-' is dropped.
    let mut numbers: Vec<String> = version.split('-').next().unwrap().split('.').map(str::to_string).collect();
    numbers.resize(4, "0".into());
    let numbers = numbers.join(",");
    fs::write(
        &rc,
        format!(
            r#"1 ICON "{path}"

1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "{NAME}"
      VALUE "ProductName", "{NAME}"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "alcyo.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
        ),
    )
    .unwrap();
    embed_resource::compile(&rc, embed_resource::NONE).manifest_optional().unwrap();
}

/// apple/*.swift as libalcyo_live.a, one object (whole-module), so the intents the system looks for by name come
/// with the functions the program calls. Its module is AlcyoLive, as is the host app's in packaging/ios/widgets,
/// whose App Intents metadata is copied into the app: the metadata names the types by module.
fn live_library() {
    const SOURCES: [&str; 6] = ["apple/listening.swift", "apple/live_activity.swift", "apple/background_draw.swift", "apple/keyboard_standby.swift", "apple/pencil_force.swift", "apple/storekit.swift"];
    for source in SOURCES {
        println!("cargo:rerun-if-changed={source}");
    }
    let simulator = env::var("TARGET").is_ok_and(|t| t.ends_with("-sim"));
    let sdk = if simulator { "iphonesimulator" } else { "iphoneos" };
    let min_os = env::var("IPHONEOS_DEPLOYMENT_TARGET").unwrap_or_else(|_| "17.0".into());
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok(other) => panic!("no iOS Live Activity library for {other}"),
        Err(_) => panic!("no target architecture"),
    };
    let target = if simulator { format!("{arch}-apple-ios{min_os}-simulator") } else { format!("{arch}-apple-ios{min_os}") };
    let sdk_path = output(Command::new("xcrun").args(["--sdk", sdk, "--show-sdk-path"]));
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let library = out.join("libalcyo_live.a");
    let status = Command::new("xcrun")
        .args(["swiftc", "-O", "-wmo", "-parse-as-library", "-swift-version", "5", "-D", "ALCYO_APP", "-emit-library", "-static", "-module-name", "AlcyoLive"])
        .args(["-target", &target, "-sdk", &sdk_path])
        .args(SOURCES)
        .arg("-o")
        .arg(&library)
        .status()
        .expect("running swiftc");
    assert!(status.success(), "swiftc could not build the Live Activity library");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=alcyo_live");
    // The Swift libraries the objects ask for by name, and clang's runtime for `#available`, as alcyo-audio's
    // speech library needs them too (crates/audio/build.rs).
    println!("cargo:rustc-link-search=native={sdk_path}/usr/lib/swift");
    let swiftc = output(Command::new("xcrun").args(["--sdk", sdk, "-f", "swiftc"]));
    if let Some(toolchain) = PathBuf::from(swiftc).parent().and_then(|bin| bin.parent()) {
        println!("cargo:rustc-link-search=native={}", toolchain.join("lib/swift").join(sdk).display());
    }
    let resources = output(Command::new("xcrun").args(["--sdk", sdk, "clang", "-print-resource-dir"]));
    println!("cargo:rustc-link-search=native={resources}/lib/darwin");
    println!("cargo:rustc-link-lib=static:-bundle={}", if simulator { "clang_rt.iossim" } else { "clang_rt.ios" });
    for framework in ["ActivityKit", "AppIntents", "BackgroundTasks", "WidgetKit", "SwiftUI", "UIKit", "StoreKit", "Foundation"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

/// apple/storekit.swift as libalcyo_storekit.a on macOS (arm64 / x86_64), matching crates/audio/build.rs.
fn storekit_library_macos() {
    const SOURCE: &str = "apple/storekit.swift";
    println!("cargo:rerun-if-changed={SOURCE}");
    let sdk = "macosx";
    let min_os = env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "13.0".into());
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        Ok(other) => panic!("no macOS StoreKit library for {other}"),
        Err(_) => panic!("no target architecture"),
    };
    let target = format!("{arch}-apple-macosx{min_os}");
    let sdk_path = output(Command::new("xcrun").args(["--sdk", sdk, "--show-sdk-path"]));
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let library = out.join("libalcyo_storekit.a");
    let status = Command::new("xcrun")
        .args(["swiftc", "-O", "-parse-as-library", "-swift-version", "5", "-emit-library", "-static", "-module-name", "AlcyoStoreKit"])
        .args(["-target", &target, "-sdk", &sdk_path])
        .arg(SOURCE)
        .arg("-o")
        .arg(&library)
        .status()
        .expect("running swiftc");
    assert!(status.success(), "swiftc could not build the macOS StoreKit library");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=alcyo_storekit");
    println!("cargo:rustc-link-search=native={sdk_path}/usr/lib/swift");
    let swiftc = output(Command::new("xcrun").args(["--sdk", sdk, "-f", "swiftc"]));
    if let Some(toolchain) = PathBuf::from(swiftc).parent().and_then(|bin| bin.parent()) {
        println!("cargo:rustc-link-search=native={}", toolchain.join("lib/swift").join(sdk).display());
    }
    let resources = output(Command::new("xcrun").args(["--sdk", sdk, "clang", "-print-resource-dir"]));
    println!("cargo:rustc-link-search=native={resources}/lib/darwin");
    println!("cargo:rustc-link-lib=static:-bundle=clang_rt.osx");
    // Swift runtime dylibs (`libswiftCore.dylib`, `libswift_Concurrency.dylib`) live in `/usr/lib/swift`
    // in macOS's dyld shared cache; `rustc` does not emit that `LC_RPATH` automatically when linking a Swift `.a`.
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    for framework in ["StoreKit", "Foundation"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

fn output(command: &mut Command) -> String {
    let out = command.output().expect("running xcrun");
    assert!(out.status.success(), "xcrun failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}
