fn main() {
    for (name, fallback) in [
        ("GRIMORIA_STUDIO_VERSION", "0.1.0-dev"),
        ("GRIMORIA_STUDIO_REVISION", "locale"),
    ] {
        println!("cargo:rerun-if-env-changed={name}");
        let value = std::env::var(name).unwrap_or_else(|_| fallback.into());
        println!("cargo:rustc-env={name}={value}");
    }

    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&["studio_info", "connect", "finish_smoke"]),
    ))
    .expect("failed to build Studio resources");
}
