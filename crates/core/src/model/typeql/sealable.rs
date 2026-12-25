//! [`Sealable`]: a secret a TypeDB model can hold in an encrypted field.

use alloc::string::String;
use alloc::vec::Vec;

use super::ValueRefusal;
use crate::secrets::Secret;

/// A secret an encrypted field of a TypeDB model holds: what is encrypted is its bytes.
///
/// Implemented for [`SecretString`](crate::secrets::SecretString) and
/// [`SecretBytes`](crate::secrets::SecretBytes). The plaintext never becomes a
/// [`Value`](super::Value), so it is never bound to a query or written into one.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be an encrypted field of a TypeDB model",
    label = "not a secret TypeDB can store",
    note = "An encrypted field holds a `SecretString` or a `SecretBytes`, bare or in an \
            `Option`. Serialise anything else into one of them."
)]
pub trait Sealable: Sized {
    /// The bytes to encrypt.
    fn to_plaintext(&self) -> Vec<u8>;

    /// The secret of the bytes a ciphertext opened to.
    ///
    /// # Errors
    /// [`ValueRefusal`] when the bytes are not what the secret holds.
    fn from_plaintext(plaintext: Vec<u8>) -> Result<Self, ValueRefusal>;
}

impl Sealable for Secret<String> {
    fn to_plaintext(&self) -> Vec<u8> {
        self.expose().as_bytes().to_vec()
    }

    fn from_plaintext(plaintext: Vec<u8>) -> Result<Self, ValueRefusal> {
        String::from_utf8(plaintext)
            .map(Self::new)
            .map_err(|_| ValueRefusal::Malformed {
                expected: "UTF-8 text, once decrypted",
            })
    }
}

impl Sealable for Secret<Vec<u8>> {
    fn to_plaintext(&self) -> Vec<u8> {
        self.expose().clone()
    }

    fn from_plaintext(plaintext: Vec<u8>) -> Result<Self, ValueRefusal> {
        Ok(Self::new(plaintext))
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;
    use alloc::vec;

    use super::*;

    #[test]
    fn a_secret_string_is_sealed_as_its_utf8_bytes_and_read_back() {
        let secret = Secret::new("s3cret".to_owned());
        let plaintext = secret.to_plaintext();
        assert_eq!(plaintext, b"s3cret");
        let back = Secret::<String>::from_plaintext(plaintext).expect("text");
        assert_eq!(back.expose(), "s3cret");
    }

    #[test]
    fn bytes_that_are_not_text_are_no_secret_string() {
        let refused = Secret::<String>::from_plaintext(vec![0xff, 0xfe]);
        assert!(matches!(refused, Err(ValueRefusal::Malformed { .. })));
    }

    #[test]
    fn secret_bytes_are_sealed_as_they_are() {
        let secret = Secret::new(vec![0, 255, 7]);
        let back = Secret::<Vec<u8>>::from_plaintext(secret.to_plaintext()).expect("bytes");
        assert_eq!(back.expose(), &[0, 255, 7]);
    }
}
