//! With the `steam` feature the exe links steam_api64.dll, which Windows looks for next to the exe.
//! Copy the redistributable (from Valve's Steamworks SDK, shipped with the game) into the output folder.

fn main() {
    println!("cargo:rerun-if-changed=redist/steam_api64.dll");
    if std::env::var("CARGO_FEATURE_STEAM").is_err() {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // OUT_DIR = <target>/<profile>/build/.../out (depth varies by cargo version): the profile dir is build's parent.
    let Some(build_dir) = out.ancestors().find(|p| p.file_name().is_some_and(|n| n == "build")) else { return };
    let Some(profile_dir) = build_dir.parent() else { return };
    let src = std::path::Path::new("redist/steam_api64.dll");
    if src.exists() {
        let _ = std::fs::copy(src, profile_dir.join("steam_api64.dll"));
    }
}
