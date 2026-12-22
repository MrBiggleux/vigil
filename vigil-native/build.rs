fn main() {
    // Compiles the .slint UI into native Rust code (no runtime parsing) and
    // bundles the French translation (lang/fr/LC_MESSAGES/vigil-native.po)
    // into the binary: the language switches at runtime without any file.
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        // The Bestiaire UI kit (vendor/bestiaire): `import { Card } from "@bestiaire/kit.slint";`.
        .with_library_paths(bestiaire_slint::library_paths());
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint UI failed to compile");
    windows_resources();
}

/// On Windows, what Explorer and Task Manager show of the executable: its
/// icon, its name and version (Task Manager lists processes by their
/// description: "Vigil"), and the manifest (user rights, sharp on every
/// screen, long paths). The target is checked, not the host: this works when
/// building for Windows from another system too (with mingw's windres).
fn windows_resources() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=vigil.exe.manifest");
    println!("cargo:rerun-if-changed=../src-tauri/icons/icon.ico");
    let version = env!("CARGO_PKG_VERSION");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../src-tauri/icons/icon.ico")
        .set_manifest_file("vigil.exe.manifest")
        .set("ProductName", "Vigil")
        .set("FileDescription", "Vigil")
        .set("CompanyName", "MrBiggleux")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 MrBiggleux. GNU GPL v3 or later.",
        )
        .set("OriginalFilename", "vigil-native.exe")
        .set("InternalName", "vigil-native")
        .set("ProductVersion", version)
        .set("FileVersion", version);
    if let Err(e) = res.compile() {
        // No resource compiler (rc.exe from the Windows SDK, or windres):
        // the program still works, without its icon in Explorer.
        println!("cargo:warning=Windows resources not embedded (icon, version, manifest): {e}");
    }
}
