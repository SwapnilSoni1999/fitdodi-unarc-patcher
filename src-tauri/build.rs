fn main() {
    // The Windows resource compiler reads apostrophes escaped by tauri-winres
    // literally. Use an isolated staging folder just for the icon at build time.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=../ui");
    let staging = tempfile::tempdir().expect("temporary icon directory");
    let icon = staging.path().join("app.ico");
    std::fs::copy("icons/icon.ico", &icon).expect("stage app icon");
    let windows = tauri_build::WindowsAttributes::new().window_icon_path(icon);
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("Tauri build failed");
}
