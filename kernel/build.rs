use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-env-changed=VORYAEL_APPS_ARCHIVE");
    let dest = std::path::PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("installed-apps.rs");
    let archive = env::var("VORYAEL_APPS_ARCHIVE").ok().map_or_else(
        || "&[]".into(),
        |path| {
            let path = fs::canonicalize(path).expect("missing installed apps archive");
            println!("cargo:rerun-if-changed={}", path.display());
            format!("include_bytes!({path:?})")
        },
    );
    fs::write(dest, archive).unwrap();
    println!("cargo:rerun-if-env-changed=VORYAEL_UPDATE_ROOT");
    let key = env::var("VORYAEL_UPDATE_ROOT").ok().map(|s| {
        assert!(
            s.len() == 64 && s.is_ascii(),
            "expected 32-byte public update root in hex"
        );
        let mut bytes = [0u8; 32];
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("invalid root hex");
        }
        bytes
    });
    let output = std::path::PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("update-root.rs");
    fs::write(output, format!("{key:?}")).unwrap();
    println!("cargo:rerun-if-env-changed=VORYAEL_PACKAGE_URL");
    let repository = env::var("VORYAEL_PACKAGE_URL").ok();
    if let Some(url) = repository.as_ref() {
        let (host, path) = url
            .strip_prefix("https://")
            .and_then(|s| s.split_once('/'))
            .expect("expected HTTPS package URL");
        assert!(
            key.is_some()
                && !host.is_empty()
                && url.len() <= 1024
                && host
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-:".contains(&c))
                && path
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"./-_".contains(&c))
                && path.rsplit('/').next() == Some("update.vup"),
            "expected pinned root and explicit HTTPS update.vup URL"
        );
    }
    // Only the validated URL above can become a repository. Do not read an
    // unvalidated second environment variable from the desktop or shell.
    let output = std::path::PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("package-url.rs");
    fs::write(output, format!("{repository:?}")).unwrap();
    println!("cargo:rerun-if-changed=../release-codenames.txt");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let series = version.split('.').take(2).collect::<Vec<_>>().join(".");
    let policy = fs::read_to_string("../release-codenames.txt").unwrap();
    let codename = policy
        .lines()
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| *key == series)
        .map(|(_, value)| value)
        .expect("Unassigned release series: request approval for a codename");
    println!("cargo:rustc-env=VORYAEL_CODENAME={codename}");
    println!("cargo:rustc-env=VORYAEL_RELEASE=Voryael v{version} — {codename}");
    // The framebuffer's bitmap fonts cover ASCII only.
    println!("cargo:rustc-env=VORYAEL_RELEASE_ASCII=Voryael v{version} - {codename}");
}
