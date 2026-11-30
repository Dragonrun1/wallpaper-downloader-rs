use po_bundle::build;

fn main() {
    build::compile("lang");
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("lang");
    slint_build::compile_with_config(".", config).expect("Slint build failed");
}
