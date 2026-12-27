//! A single address space owns this key. Off-disk records bind every
//! ciphertext page to its generation, virtual page and physical file slot.
use chacha20poly1305::{aead::AeadInPlace, ChaCha20Poly1305, KeyInit, Nonce, Tag};
use zeroize::Zeroize;

#[derive(Clone, Copy, Default)]
pub(super) struct Record {
    pub(super) serial: u64, // zero denotes an unoccupied slot
    pub(super) page: usize,
    tag: Tag,
}

pub(super) struct Key {
    cipher: ChaCha20Poly1305,
    sequence: u64,
}

fn nonce(serial: u64) -> Nonce {
    let mut bytes = Nonce::default();
    bytes[4..].copy_from_slice(&serial.to_le_bytes());
    bytes
}

fn associated(page: usize, slot: usize) -> [u8; 16] {
    let mut bytes = [0; 16];
    bytes[..8].copy_from_slice(&(page as u64).to_le_bytes());
    bytes[8..].copy_from_slice(&(slot as u64).to_le_bytes());
    bytes
}

impl Key {
    pub(super) fn new(bytes: &[u8; 32]) -> Self {
        Self { cipher: ChaCha20Poly1305::new(bytes.into()), sequence: 0 }
    }

    pub(super) fn seal(&mut self, page: usize, slot: usize, bytes: &mut [u8]) -> Result<Record, i64> {
        // Consume a nonce even when the subsequent disk write fails.
        let Some(serial) = self.sequence.checked_add(1) else {
            bytes.zeroize();
            return Err(-75);
        };
        self.sequence = serial;
        let tag = self.cipher.encrypt_in_place_detached(&nonce(serial), &associated(page, slot), bytes)
            .map_err(|_| { bytes.zeroize(); -5i64 })?;
        Ok(Record { serial, page, tag })
    }

    pub(super) fn open(&self, record: &Record, page: usize, slot: usize, bytes: &mut [u8]) -> bool {
        if record.serial == 0 || record.page != page ||
            self.cipher.decrypt_in_place_detached(&nonce(record.serial), &associated(page, slot),
                bytes, &record.tag).is_err() {
            bytes.zeroize();
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authenticated_page_in_rejects_bad_data_and_stale_slots() {
        let mut key = Key::new(&[1; 32]);
        let other = Key::new(&[2; 32]);
        let mut original = [0x57; 4096];
        let a = key.seal(7, 9, &mut original).unwrap();
        let mut next = [0x57; 4096];
        let b = key.seal(7, 9, &mut next).unwrap();
        assert_ne!(original, next);
        let mut damaged = next;
        damaged[4095] ^= 1;
        for (k, r, page, slot, mut buf) in [
            (&key, b, 7, 9, damaged), (&key, a, 7, 9, next), (&key, b, 7, 9, original),
            (&key, b, 7, 10, next), (&key, b, 6, 9, next), (&other, b, 7, 9, next),
            (&key, Record::default(), 0, 0, next),
        ] {
            assert!(!k.open(&r, page, slot, &mut buf));
            assert_eq!(buf, [0; 4096]);
        }
        assert!(key.open(&b, 7, 9, &mut next));
        assert_eq!(next, [0x57; 4096]);
        key.sequence = u64::MAX;
        assert!(matches!(key.seal(8, 9, &mut next), Err(-75)));
        assert_eq!(next, [0; 4096]);
        assert!(key.open(&a, 7, 9, &mut original));
    }
}
