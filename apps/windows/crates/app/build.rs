use std::{env, path::PathBuf, process::Command};

fn main() {
    // Build scripts run on the host. Cross-checks on Linux have no Windows SDK.
    if !cfg!(windows)
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    const ICON: &str = "../../../../assets/brand/rcharness-icon-v2.png";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=icon.ps1");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let source = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join(ICON);
    let status = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("icon.ps1"),
        ])
        .env("RCH_ICON_SOURCE", source)
        .current_dir(&out)
        .status()
        .expect("Windows PowerShell is required to generate the RcHarness icon");
    assert!(
        status.success(),
        "Unable to build the Windows icon resource"
    );
    println!(
        "cargo:rustc-link-arg-bin=RcHarness={}",
        out.join("RcHarness.res").display()
    );
}
