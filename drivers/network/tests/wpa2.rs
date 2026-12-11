//! Independent vector: hashlib.pbkdf2_hmac("sha1", b"password", b"IEEE",
//! 4096, 32); Python hmac.digest over the ordered addresses/nonces and
//! cryptography.hazmat.primitives.keywrap.aes_key_wrap for M3. No radio I/O.
use network_driver::wpa2::{Error, Pending, RSNE};

const AP: [u8; 6] = [2, 0, 0, 0, 0, 1];
const STA: [u8; 6] = [2, 0, 0, 0, 0, 2];

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn m1() -> Vec<u8> {
    let mut p = vec![0; 99];
    p[..9].copy_from_slice(&[2, 3, 0, 95, 2, 0, 0x8a, 0, 16]);
    p[16] = 6;
    for (i, b) in p[17..49].iter_mut().enumerate() {
        *b = i as u8 + 1;
    }
    p
}

fn m3() -> Vec<u8> {
    hex(concat!(
        "020300970213ca001000000000000000070102030405060708090a0b0c0d0e0f10",
        "1112131415161718191a1b1c1d1e1f2000000000000000000000000000000000",
        "04000000000000000000000000000000a6b4732c7410bdc5d497d7f5cfce3920",
        "00386d98daed59014f2c4d68cc5738886813dcaa341563967143de2d90aabe3d1",
        "db827c6c27ebab95197fbb41e4226665ca2517af630d59012bd"
    ))
}

fn exchange(password: &[u8]) -> (Pending, Vec<u8>) {
    Pending::begin(AP, STA, b"IEEE", password, RSNE, &m1(), |nonce| {
        *nonce = core::array::from_fn(|i| i as u8 + 33);
        Ok(())
    })
    .unwrap()
}

#[test]
fn four_way_vector() {
    let (pending, m2) = exchange(b"password");
    assert_eq!(&m2[81..97], hex("243503f3a2365453e73cafbce929ff35"));
    let (keys, m4) = pending.finish(AP, &m3()).unwrap();
    assert_eq!(&keys.pairwise[..], hex("8afc21315ecacc25a38f2cde8af379fc"));
    assert_eq!(*keys.group, core::array::from_fn(|i| i as u8));
    assert_eq!((keys.group_id, keys.group_rsc), (1, [4, 0, 0, 0, 0, 0]));
    assert_eq!(&m4[81..97], hex("026eab5a3aece4b8b5d1e95f177db06a"));
}

#[test]
fn refuse_mic_keywrap_peer_replay_and_nonce_failures() {
    for (offset, value, expected) in [
        (16, 6, Error::Replay),
        (16, 5, Error::Replay),
        (17, 2, Error::Frame),
        (81, 0, Error::Mic),
        (6, 0x8a, Error::Frame),
        (2, 2, Error::Frame),
    ] {
        let mut p = m3();
        p[offset] = value;
        assert_eq!(exchange(b"password").0.finish(AP, &p).err(), Some(expected));
    }
    assert_eq!(
        exchange(b"wrong password").0.finish(AP, &m3()).err(),
        Some(Error::Mic)
    );
    assert_eq!(
        exchange(b"password").0.finish(STA, &m3()).err(),
        Some(Error::Peer)
    );
    let mut p = m3();
    p[99..].fill(0);
    p[81..97].copy_from_slice(&hex("e11f336843dd4d758473297aa27e99f7"));
    assert_eq!(
        exchange(b"password").0.finish(AP, &p).err(),
        Some(Error::KeyData)
    );
}

#[test]
fn refuse_incompatible_policy_and_missing_entropy() {
    for (offset, value) in [(19, 8), (20, 0xc0), (13, 2)] {
        let mut ie = RSNE.to_vec();
        ie[offset] = value;
        assert_eq!(
            Pending::begin(AP, STA, b"IEEE", b"password", &ie, &m1(), |_| panic!()).err(),
            Some(Error::Policy)
        );
    }
    assert_eq!(
        Pending::begin(AP, STA, b"IEEE", b"password", RSNE, &m1(), |_| Err(
            Error::Entropy
        ))
        .err(),
        Some(Error::Entropy)
    );
}
