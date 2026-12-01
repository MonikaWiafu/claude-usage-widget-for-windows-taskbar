fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").map(|v| v == "msvc").unwrap_or(false);
    if msvc {
        // App icon (shown in Explorer and Task Manager).
        embed_resource::compile("app.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
        // DPI awareness, common controls v6, Windows 10+ compatibility.
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("app.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    } else {
        // MinGW (e.g. cross-compiling from WSL): icon and manifest both go in
        // as resources, since the GNU linker has no /MANIFEST switch.
        println!("cargo:rerun-if-changed=app-gnu.rc");
        embed_resource::compile("app-gnu.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
