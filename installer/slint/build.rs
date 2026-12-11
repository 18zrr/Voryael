fn main() {
    std::env::set_var("SLINT_DEFAULT_FONT", "assets/fonts/LiberationSans-Regular.ttf");
    // Rasterize the second set of sizes used by the 4K (2x) platform.
    std::env::set_var("SLINT_FONT_SIZES", "22,24,26,28,30,32,36,40,44,48,72");
    let options = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer);
    slint_build::compile_with_config("ui/app.slint", options).unwrap();
}
