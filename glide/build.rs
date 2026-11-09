fn main() {
    // Compiles the .slint UI into native Rust code: no runtime parsing,
    // which is part of why Glide starts instantly.
    slint_build::compile("ui/app.slint").expect("Slint UI failed to compile");
}
