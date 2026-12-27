use std::path::PathBuf;
use std::process::Command;

/// The Inter font binary is not committed to the repository; fetch the
/// pinned release at build time (or reuse a local copy if present).
fn main() {
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("Inter.ttf");
    let local = PathBuf::from("assets/fonts/Inter.ttf");
    println!("cargo:rerun-if-changed=assets/fonts/Inter.ttf");
    if local.exists() {
        std::fs::copy(&local, &out).expect("copy local Inter.ttf");
        return;
    }
    if out.exists() && std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0) > 100_000 {
        return;
    }
    let url = "https://rsms.me/inter/font-files/InterVariable.ttf?v=4.1";
    let status = Command::new("curl")
        .args(["-fsSL", "-o"])
        .arg(&out)
        .arg(url)
        .status()
        .expect("run curl to download Inter font");
    assert!(status.success(), "downloading Inter font failed");
}
