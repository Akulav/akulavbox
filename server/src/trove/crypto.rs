//! AES-256-CTR, the on-disk format of every stored file since 1.0: the key is MASTER_KEY and the IV
//! (files.iv_hex) is the whole 128-bit counter, incremented big-endian per block, as Node's
//! aes-256-ctr does. The keystream can start at any byte, so range requests decrypt from anywhere and
//! upload chunks are encrypted in place.

use aes::Aes256;
use ctr::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};

pub type Ctr = ctr::Ctr128BE<Aes256>;

/// A keystream for `iv` positioned at byte `offset`.
pub fn ctr_at(key: &[u8; 32], iv: &[u8; 16], offset: u64) -> Ctr {
    let mut c = Ctr::new(key.into(), iv.into());
    c.seek(offset);
    c
}

/// The IV of a files row ("hex of 16 bytes"); a malformed one reads as zeros (it never decrypted).
pub fn iv_from_hex(hex: &str) -> [u8; 16] {
    let mut iv = [0u8; 16];
    if let Ok(b) = hex::decode(hex) {
        let n = b.len().min(16);
        iv[16 - n..].copy_from_slice(&b[b.len() - n..]);
    }
    iv
}

/// Encrypt (or decrypt: it is the same) `data` in place at `offset`.
pub fn apply(key: &[u8; 32], iv: &[u8; 16], offset: u64, data: &mut [u8]) {
    ctr_at(key, iv, offset).apply_keystream(data);
}

/// `iv (16) | ciphertext`: thumbnails and saved download cookies.
pub fn seal_with_iv(key: &[u8; 32], plain: &[u8]) -> Vec<u8> {
    let iv: [u8; 16] = crate::util::random_bytes();
    let mut out = Vec::with_capacity(16 + plain.len());
    out.extend_from_slice(&iv);
    out.extend_from_slice(plain);
    apply(key, &iv, 0, &mut out[16..]);
    out
}

pub fn open_with_iv(key: &[u8; 32], sealed: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < 16 {
        return None;
    }
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&sealed[..16]);
    let mut out = sealed[16..].to_vec();
    apply(key, &iv, 0, &mut out);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8; 32] = b"0123456789abcdef0123456789abcdef";

    #[test]
    fn seeking_matches_a_whole_pass() {
        let iv = iv_from_hex("ffffffffffffffffffffffffffffffff"); // the counter wraps around
        let plain: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        let mut whole = plain.clone();
        apply(KEY, &iv, 0, &mut whole);
        for start in [0usize, 1, 15, 16, 17, 500, 999] {
            let mut part = plain[start..].to_vec();
            apply(KEY, &iv, start as u64, &mut part);
            assert_eq!(part, whole[start..]);
        }
    }

    #[test]
    fn matches_node_aes_256_ctr() {
        // crypto.createCipheriv('aes-256-ctr', KEY, Buffer.alloc(16, 0)).update('hello world')
        let expected = include_str!("../../tests/fixtures/node-ctr.txt").trim();
        let mut data = b"hello world".to_vec();
        apply(KEY, &[0u8; 16], 0, &mut data);
        assert_eq!(hex::encode(data), expected);
    }
}
