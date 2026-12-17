fn main() {
    // Release builds always run as administrator: Windows shows the UAC prompt
    // at launch (`app.manifest`). Debug builds keep Tauri's default manifest
    // (no elevation), because an exe that requires elevation cannot be started
    // by `cargo run` / `tauri dev` from a normal terminal (error 740); use
    // "Restart as administrator" in the app there. The manifest is linked into
    // the `vinco` binary only, never into tests or examples.
    println!("cargo:rerun-if-changed=app.manifest");
    let mut windows = tauri_build::WindowsAttributes::new();
    if std::env::var("PROFILE").as_deref() == Ok("release") {
        windows = windows.app_manifest(include_str!("app.manifest"));
    }
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows)).expect("failed to run tauri-build");
}
