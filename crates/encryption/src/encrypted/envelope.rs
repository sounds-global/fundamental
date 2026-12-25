use fundamental_core::model::ENVELOPE_PATTERN;
use serde::{Deserialize, Serialize};

use crate::{EncryptionAlgorithm, EncryptionMetadata};

/// The JSON form of an encrypted carrier; not public API.
#[doc(hidden)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedEnvelope {
    /// Base64-encoded ciphertext.
    pub ciphertext: String,

    /// The key identifier.
    pub key_id: String,

    /// The key version.
    pub key_version: u32,

    /// The encryption algorithm.
    pub algorithm: String,

    /// Base64-encoded initialization vector.
    pub iv: String,

    /// The envelope format; absent in an envelope written before row binding, which reads as `0`.
    #[serde(default)]
    pub format: u8,
}

impl EncryptedEnvelope {
    /// What every stored envelope starts with, as a regular expression: the pattern a store
    /// marks an encrypted field with, so it takes nothing else. It is
    /// [`ENVELOPE_PATTERN`], held to what this type serializes to.
    pub const PATTERN: &'static str = ENVELOPE_PATTERN;

    /// Creates a new encrypted envelope.
    pub fn new(ciphertext: &[u8], metadata: &EncryptionMetadata) -> Self {
        use base64::{Engine, engine::general_purpose::STANDARD};

        Self {
            ciphertext: STANDARD.encode(ciphertext),
            key_id: metadata.key_id.clone(),
            key_version: metadata.key_version,
            algorithm: match metadata.algorithm {
                EncryptionAlgorithm::Aes256Gcm => "aes-256-gcm".to_string(),
                EncryptionAlgorithm::ChaCha20Poly1305 => "chacha20-poly1305".to_string(),
            },
            iv: STANDARD.encode(&metadata.iv),
            format: metadata.format,
        }
    }

    /// The text every stored envelope sealed under `key_id` at `key_version` contains, and no
    /// other envelope does: its `key_id` and `key_version` members as they are written, in
    /// their order. A store that can search text finds the values under a key with it, without
    /// reading one.
    ///
    /// The member before it is base64 and holds no quote, and a quote inside a key id is
    /// written escaped, so the text cannot occur anywhere else in an envelope.
    #[must_use]
    pub fn marker(key_id: &str, key_version: u32) -> String {
        let key_id = serde_json::to_string(key_id).unwrap_or_default();
        format!("\"key_id\":{key_id},\"key_version\":{key_version},")
    }

    /// Decodes the ciphertext from base64.
    #[expect(clippy::missing_errors_doc, reason = "readability baseline")]
    pub fn decode_ciphertext(&self) -> Result<Vec<u8>, base64::DecodeError> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        STANDARD.decode(&self.ciphertext)
    }

    /// Decodes the IV from base64.
    #[expect(clippy::missing_errors_doc, reason = "readability baseline")]
    pub fn decode_iv(&self) -> Result<Vec<u8>, base64::DecodeError> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        STANDARD.decode(&self.iv)
    }

    /// Converts to encryption metadata.
    #[expect(clippy::missing_errors_doc, reason = "readability baseline")]
    pub fn to_metadata(&self) -> Result<EncryptionMetadata, &'static str> {
        let algorithm = match self.algorithm.as_str() {
            "aes-256-gcm" => EncryptionAlgorithm::Aes256Gcm,
            "chacha20-poly1305" => EncryptionAlgorithm::ChaCha20Poly1305,
            _ => return Err("unknown encryption algorithm"),
        };

        let iv = self.decode_iv().map_err(|_| "invalid iv encoding")?;

        Ok(EncryptionMetadata {
            key_id: self.key_id.clone(),
            key_version: self.key_version,
            algorithm,
            iv,
            format: self.format,
        })
    }
}

#[cfg(test)]
mod tests {
    use regex::Regex;

    use fundamental_core::model::is_envelope;

    use super::EncryptedEnvelope;
    use crate::{KeyManager, RowBinding, encode_envelope};

    #[test]
    fn every_envelope_a_key_manager_seals_starts_as_the_pattern_says() {
        let keys = KeyManager::builder()
            .with_local_key("pii", &[1; 32])
            .build()
            .expect("a key manager");
        let row = RowBinding::new("accounts", "token", &[]);
        let pattern = Regex::new(EncryptedEnvelope::PATTERN).expect("a pattern");
        let text = keys.encrypt_string("078-05-1120", "pii", &row);
        let empty = keys.encrypt_string("", "pii", &row);
        let bytes = keys.encrypt_bytes(&[0, 255, 7], "pii", &row);
        let json = keys.encrypt_json_to_string(&vec!["a", "b"], "pii", &row);
        for stored in [
            encode_envelope(&text.expect("sealed")),
            encode_envelope(&empty.expect("sealed")),
            encode_envelope(&bytes.expect("sealed")),
            encode_envelope(&json.expect("sealed")),
        ] {
            assert!(pattern.is_match(&stored), "{stored}");
            assert!(is_envelope(&stored), "{stored}");
        }
    }
}
