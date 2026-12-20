//! Verify the offline firmware and notice before embedding them in any kernel.
use sha2::{Digest, Sha256};
fn main() {
    for (name, expected) in [
        (
            "iwlwifi-ty-a0-gf-a0-72.ucode",
            "aab2f7dfddb0db3ecd096910e552ba53f07200179382c2725e29b6b00409cd4f",
        ),
        (
            "iwlwifi-ty-a0-gf-a0-72.pnvm",
            "cc4c0de4593292490459f1aa8c1606ea370a0307f5be9089ef99a0aa8e36be7a",
        ),
        (
            "iwlwifi-so-a0-gf-a0-72.ucode",
            "69fd0b6f3165da435cb67bdd7fce504978780b69506a8c48a597d5c87bc99e73",
        ),
        (
            "iwlwifi-so-a0-gf-a0-72.pnvm",
            "776606c7b5d0f582b5ec78a591fb1e5e621a6efa670e8261f29114bbf1b0f8d1",
        ),
        (
            "iwlwifi-so-a0-hr-b0-72.ucode",
            "9cbe5de12153790e4c3ad2fc54ceaecec6821b229d75ebbca9f37ecf31d5a9db",
        ),
        (
            "LICENCE.iwlwifi_firmware",
            "16d5040c7cf851fc693b7542e20870935b99802533ea1bfd231c377a2305e5c5",
        ),
    ] {
        let path = format!("../../../boot/firmware/{name}");
        println!("cargo:rerun-if-changed={path}");
        let bytes = std::fs::read(&path).expect("missing Intel firmware or license");
        assert_eq!(
            format!("{:x}", Sha256::digest(bytes)),
            expected,
            "unexpected bytes: {name}"
        );
    }
}
