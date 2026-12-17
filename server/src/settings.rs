//! Server-wide settings, stored as JSON in the `settings` table (so they travel with full backups).
//! Secrets inside them are sealed with a key derived from MASTER_KEY (AES-256-GCM): a database copy
//! alone doesn't reveal them, and after a restore onto a server with another key they read as missing.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub fn get(c: &Connection, key: &str) -> Option<Value> {
    let text: Option<String> = c
        .prepare_cached("SELECT value FROM settings WHERE key = ?")
        .and_then(|mut s| s.query_row([key], |r| r.get(0)).optional())
        .ok()
        .flatten();
    text.and_then(|t| serde_json::from_str(&t).ok())
}

pub fn set(c: &Connection, key: &str, value: &Value) -> rusqlite::Result<()> {
    c.prepare_cached(
        "INSERT INTO settings (key, value, updated_at) VALUES (?, ?, datetime('now'))
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )?
    .execute([key, &value.to_string()])?;
    Ok(())
}

fn seal_key(master: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"akulavbox-settings:");
    h.update(master);
    h.finalize().into()
}

/// `v1:` + base64(iv(12) | tag(16) | ciphertext), the layout Node's crypto wrote.
pub fn seal(master: &[u8], text: &str) -> String {
    let key = seal_key(master);
    let cipher = Aes256Gcm::new(&key.into());
    let iv: [u8; 12] = crate::util::random_bytes();
    let Ok(out) = cipher.encrypt(Nonce::from_slice(&iv), Payload { msg: text.as_bytes(), aad: &[] }) else {
        return String::new();
    };
    // aes-gcm appends the tag; Node kept it in front of the ciphertext
    let (body, tag) = out.split_at(out.len() - 16);
    let mut packed = Vec::with_capacity(12 + 16 + body.len());
    packed.extend_from_slice(&iv);
    packed.extend_from_slice(tag);
    packed.extend_from_slice(body);
    format!("v1:{}", STANDARD.encode(packed))
}

/// The sealed text, or None when it is missing or was sealed with another MASTER_KEY.
pub fn open(master: &[u8], sealed: Option<&str>) -> Option<String> {
    let b = STANDARD.decode(sealed?.strip_prefix("v1:")?).ok()?;
    if b.len() < 28 {
        return None;
    }
    let (iv, rest) = b.split_at(12);
    let (tag, body) = rest.split_at(16);
    let mut joined = body.to_vec();
    joined.extend_from_slice(tag);
    let cipher = Aes256Gcm::new(&seal_key(master).into());
    let plain = cipher.decrypt(Nonce::from_slice(iv), Payload { msg: &joined, aad: &[] }).ok()?;
    String::from_utf8(plain).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_opens_only_with_the_same_key() {
        let s = seal(b"0123456789abcdef0123456789abcdef", "secret words");
        assert_eq!(open(b"0123456789abcdef0123456789abcdef", Some(&s)).as_deref(), Some("secret words"));
        assert_eq!(open(b"another-key-another-key-another!", Some(&s)), None);
    }

    #[test]
    fn opens_what_node_sealed() {
        // sealed by the Node server's settings.seal with MASTER_KEY "0123456789abcdef0123456789abcdef"
        let s = include_str!("../tests/fixtures/node-sealed.txt").trim();
        assert_eq!(open(b"0123456789abcdef0123456789abcdef", Some(s)).as_deref(), Some("backup passphrase"));
    }
}
