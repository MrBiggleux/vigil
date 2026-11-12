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
}
