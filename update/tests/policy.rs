use ed25519_dalek::{Signer, SigningKey};
use voryael_update::{hash, verify, PACKAGES, SYSTEM};

// Keys exist only in the host test binary; neither is a boot trust anchor.
fn signed(payload: &[u8], abi: u8) -> (Vec<u8>, [u8; 32]) {
    let root = SigningKey::from_bytes(&[33; 32]);
    let delegate = SigningKey::from_bytes(&[97; 32]);
    let mut b = b"VORYKEY1\x02".to_vec();
    b.extend(2u64.to_le_bytes());
    b.extend(90u64.to_le_bytes());
    b.extend(delegate.verifying_key().as_bytes());
    b.extend(root.sign(&b).to_bytes());
    b.extend(b"VORYX641");
    b.push(abi);
    b.extend(7u64.to_le_bytes());
    b.extend(80u64.to_le_bytes());
    b.extend((payload.len() as u32).to_le_bytes());
    b.extend(hash(payload));
    b.extend(b"\x04test");
    b.extend(delegate.sign(&b).to_bytes());
    b.extend(payload);
    (b, root.verifying_key().to_bytes())
}

#[test]
fn signatures_scope_freshness_and_integrity() {
    let (b, key) = signed(&[0], 1);
    let set = verify(&b, &key, PACKAGES, Some(79)).unwrap();
    assert!(set.newer(6, 1).is_ok());
    assert!(set.newer(7, 1).is_err());
    assert!(set.newer(6, 3).is_err());
    assert!(verify(&b, &key, PACKAGES, Some(80)).is_err());
    assert!(verify(&b, &key, SYSTEM, Some(1)).is_err());
    assert!(verify(&b, &[0; 32], PACKAGES, Some(1)).is_err());
    for i in [9, 56, 60, 130, b.len() - 2, b.len() - 1] {
        let mut bad = b.clone();
        bad[i] ^= 1;
        assert!(verify(&bad, &key, PACKAGES, Some(1)).is_err());
    }
    for len in 0..b.len() {
        assert!(verify(&b[..len], &key, PACKAGES, Some(1)).is_err());
    }
    assert!(verify(&signed(&[0], 2).0, &key, PACKAGES, Some(1)).is_err());
}

#[test]
fn package_members_are_regular_owned_leaves_only() {
    let mut p = b"\x01\x01a\x01\0\0\0\0\0\x01".to_vec();
    for path in ["../x", "/a", "a/b", "a\\b", "..", ".", "a\0b", "C:", ""] {
        let mut bad = p.clone();
        bad.push(path.len() as u8);
        bad.extend(path.bytes());
        bad.extend([0; 4]);
        let (b, k) = signed(&bad, 1);
        assert!(verify(&b, &k, PACKAGES, Some(1)).is_err());
    }
    p.extend(b"\x01f\x03\0\0\0abc");
    let (b, k) = signed(&p, 1);
    assert_eq!(
        verify(&b, &k, PACKAGES, Some(1)).unwrap().packages[0].files[0],
        ("f", &b"abc"[..])
    );
}

#[test]
fn dependency_and_conflict_graph_checked_before_staging() {
    let mut p = b"\x02\x01a\x01\0\0\0\x01\x01b\x02\0\0\0\0\0\x01b\x02\0\0\0\0\0\0".to_vec();
    let check = |p: &[u8]| {
        let (b, k) = signed(p, 1);
        verify(&b, &k, PACKAGES, Some(1)).is_ok()
    };
    assert!(check(&p));
    p[18] = 1;
    assert!(!check(&p));
    assert!(!check(
        b"\x02\x01a\x01\0\0\0\0\x01\x01b\0\x01b\x01\0\0\0\0\0\0"
    ));
}
