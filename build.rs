//! Embeds the pre-compiled Win32 resource (application icons + version info) into the exe.
//! `assets/app.res` is produced from `assets/app.rc` with the Windows SDK resource compiler:
//!   rc.exe /nologo /fo app.res app.rc      (run inside assets/)

use std::path::Path;

fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set");
    let assets = Path::new(&manifest_dir).join("assets");
    let res = assets.join("app.res");
    let rc = assets.join("app.rc");
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION not set");

    // Guard against bumping Cargo.toml while forgetting to rebuild app.rc/app.res.
    let rc_text = std::fs::read_to_string(&rc).expect("read assets/app.rc");
    let expected_string_version = format!("VALUE \"FileVersion\", \"{version}.0\"");
    let nums: Vec<u64> = version
        .split('.')
        .filter_map(|p| p.parse::<u64>().ok())
        .collect();
    if nums.len() != 3 {
        panic!("Cargo version {version} must be simple MAJOR.MINOR.PATCH for the resource script");
    }
    let expected_fixed = format!("FILEVERSION {},{},{},0", nums[0], nums[1], nums[2]);
    if !rc_text.contains(&expected_string_version) || !rc_text.contains(&expected_fixed) {
        panic!("assets/app.rc version does not match Cargo.toml {version}; update app.rc, then re-run rc.exe to regenerate assets/app.res");
    }
    if !res.exists() {
        panic!("assets/app.res is missing; compile assets/app.rc with Windows SDK rc.exe");
    }

    println!("cargo:rerun-if-changed={}", res.display());
    println!("cargo:rerun-if-changed={}", rc.display());
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon_paused.ico");
    println!("cargo:rustc-link-arg={}", res.display());
}
