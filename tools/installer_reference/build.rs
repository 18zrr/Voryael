use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-env-changed=ARCHINSTALL_ZFS_SOURCE");
    println!("cargo:rerun-if-env-changed=VORYAEL_REFERENCE_FONT");
    // Match the guest's embedded face and pre-rasterized 2x sizes so the
    // comparison isolates layout and branding rather than host font setup.
    let font = env::var_os("VORYAEL_REFERENCE_FONT").expect("Liberation Sans path");
    env::set_var("SLINT_DEFAULT_FONT", font);
    env::set_var("SLINT_FONT_SIZES", "22,24,26,28,30,32,36,40,44,48,72");
    let source = PathBuf::from(env::var_os("ARCHINSTALL_ZFS_SOURCE").expect("upstream checkout"));
    let head = Command::new("git")
        .current_dir(&source)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(head.stdout).unwrap().trim(),
        "28b294fa0f60a18c36f073afc5ad06e6065efdfc"
    );
    let options = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer);
    slint_build::compile_with_config(source.join("slint-ui/ui/app.slint"), options).unwrap();
}
