fn main() {
    use std::{env, path::PathBuf, process::Command};
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=compile_oobe.py");
    println!("cargo:rerun-if-changed=chromium");
    assert!(Command::new("python3")
        .arg("compile_oobe.py")
        .arg(out.join("screens.rs"))
        .arg(out.join("adaptive.slint"))
        .status()
        .unwrap()
        .success());
    std::env::set_var(
        "SLINT_DEFAULT_FONT",
        "assets/fonts/LiberationSans-Regular.ttf",
    );
    // Rasterize the second set of sizes used by the 4K (2x) platform.
    std::env::set_var(
        "SLINT_FONT_SIZES",
        "14,15,16,18,20,21,22,23,24,26,27,28,30,32,33,34,36,40,44,46,48,51,66,69,72,88,92",
    );
    let options = slint_build::CompilerConfiguration::new()
        .with_include_paths(vec![out])
        .with_style("fluent".into())
        .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer);
    slint_build::compile_with_config("ui/app.slint", options).unwrap();
}
