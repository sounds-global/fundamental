use crate::{PushError, PushMessage, PushSubscription};
use aes_gcm::{AeadInPlace as _, Aes128Gcm, KeyInit as _};
use hkdf::Hkdf;
use p256::PublicKey;
use p256::ecdh::EphemeralSecret;
use p256::elliptic_curve::Generate as _;
use p256::elliptic_curve::rand_core::TryCryptoRng;
use p256::elliptic_curve::sec1::ToSec1Point as _;
use sha2::Sha256;
use std::error::Error as StdError;
use std::io;
use tracing::instrument;
use zeroize::Zeroizing;

/// The record size the header names: a body is one record, no longer than a push service takes.
const RECORD_SIZE: u32 = 4096;
/// The salt (16), the record size (4), the key's length (1) and the key (65).
const HEADER_LEN: usize = 86;
const TAG_LEN: usize = 16;
/// Ends the content of the last record (RFC 8188, section 2).
const LAST_RECORD: u8 = 2;

/// The body to post for `message`, which only the browser of `subscription` can read: the
/// `aes128gcm` coding of RFC 8188 with the keys of RFC 8291.
///
/// Each call draws a new key pair and then a new salt from `random`. The private key and every key
/// derived from it are wiped before it returns.
///
/// # Errors
///
/// [`PushError::InvalidKey`] when the subscription's public key is not on the curve, and
/// [`PushError::RandomSource`] when `random` fails.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the adapter that posts the body is not written yet"
    )
)]
#[instrument(name = "fundamental.push.encrypt", skip_all, fields(payload_len = message.payload().len()))]
pub(crate) fn encrypt<R>(
    subscription: &PushSubscription,
    message: &PushMessage,
    random: &mut R,
) -> Result<Vec<u8>, PushError>
where
    R: TryCryptoRng<Error: StdError + Send + Sync + 'static>,
{
    let browser_key = PublicKey::from_sec1_bytes(subscription.p256dh())
        .map_err(|cause| PushError::InvalidKey { cause })?;
    let private_key = EphemeralSecret::try_generate_from_rng(random).map_err(random_source)?;
    let mut salt = [0; 16];
    random.try_fill_bytes(&mut salt).map_err(random_source)?;

    let public_key = private_key.public_key().to_sec1_point(false);
    let public_key = public_key.as_bytes();
    let shared = private_key.diffie_hellman(&browser_key);

    let info = [b"WebPush: info\0", &subscription.p256dh()[..], public_key].concat();
    let input = derive::<32>(subscription.auth(), shared.raw_secret_bytes(), &info);
    let key = derive::<16>(&salt, &*input, b"Content-Encoding: aes128gcm\0");
    let nonce = derive::<12>(&salt, &*input, b"Content-Encoding: nonce\0");

    let payload = message.payload();
    let mut body = Vec::with_capacity(HEADER_LEN + payload.len() + 1 + TAG_LEN);
    body.extend_from_slice(&salt);
    body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    body.push(65);
    body.extend_from_slice(public_key);
    body.extend_from_slice(payload);
    body.push(LAST_RECORD);
    let tag = Aes128Gcm::new((&*key).into())
        .encrypt_in_place_detached((&*nonce).into(), b"", &mut body[HEADER_LEN..])
        .expect("a push message is far under the 64 GiB that AES-GCM encrypts");
    body.extend_from_slice(&tag);
    Ok(body)
}

fn random_source(cause: impl StdError + Send + Sync + 'static) -> PushError {
    PushError::RandomSource {
        cause: io::Error::other(cause),
    }
}

/// HKDF with SHA-256 (RFC 5869), for the at most 32 bytes a message's keys have.
fn derive<const N: usize>(salt: &[u8], input: &[u8], info: &[u8]) -> Zeroizing<[u8; N]> {
    let (extracted, hkdf) = Hkdf::<Sha256>::extract(Some(salt), input);
    let _wiped = Zeroizing::new(extracted);
    let mut derived = Zeroizing::new([0; N]);
    hkdf.expand(info, &mut *derived)
        .expect("HKDF with SHA-256 gives up to 8160 bytes");
    derived
}

#[cfg(test)]
mod tests {
    use super::{HEADER_LEN, LAST_RECORD, derive, encrypt};
    use crate::{PushError, PushMessage, PushServiceHosts, PushSubscription};
    use aes_gcm::aead::Aead as _;
    use aes_gcm::aes::Aes128;
    use aes_gcm::{Aes128Gcm, KeyInit as _};
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use fundamental_core::Error as _;
    use p256::ecdh::{EphemeralSecret, SharedSecret, diffie_hellman};
    use p256::elliptic_curve::common::getrandom::SysRng;
    use p256::elliptic_curve::rand_core::{TryCryptoRng, TryRng};
    use p256::{PublicKey, SecretKey};
    use serde_json::json;
    use sha2::Sha256;
    use std::error::Error as _;
    use std::io;
    use std::time::Duration;
    use zeroize::ZeroizeOnDrop;

    // The worked example of RFC 8291, section 5 and appendix A.
    const PLAINTEXT: &[u8] = b"When I grow up, I want to be a watermelon";
    const SERVER_PRIVATE: &str = "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw";
    const BROWSER_PRIVATE: &str = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94";
    const BROWSER_PUBLIC: &str =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
    const SALT: &str = "DGv6ra1nlYgDCS1FRnbzlw";
    const BODY: &str = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";

    fn decoded(text: &str) -> Vec<u8> {
        URL_SAFE_NO_PAD.decode(text).expect("base64url")
    }

    fn subscription(p256dh: &str) -> PushSubscription {
        let json = json!({
            "endpoint": "https://fcm.googleapis.com/fcm/send/the-path",
            "keys": { "p256dh": p256dh, "auth": AUTH },
        });
        PushSubscription::from_json(&json.to_string(), &PushServiceHosts::default())
            .expect("a subscription")
    }

    fn encrypted(payload: &[u8]) -> Vec<u8> {
        let message = PushMessage::new(payload.to_vec(), Duration::ZERO).expect("a message");
        encrypt(&subscription(BROWSER_PUBLIC), &message, &mut SysRng).expect("a body")
    }

    /// What the browser does with a body; `None` when it does not decrypt.
    fn decrypted(body: &[u8]) -> Option<Vec<u8>> {
        let (header, ciphertext) = body.split_at_checked(HEADER_LEN)?;
        let (salt, rest) = header.split_at(16);
        let (sizes, server_public) = rest.split_at(5);
        if sizes != [0, 0, 16, 0, 65] {
            return None;
        }
        let private = SecretKey::from_slice(&decoded(BROWSER_PRIVATE)).expect("a private key");
        let public = PublicKey::from_sec1_bytes(server_public).ok()?;
        let shared = diffie_hellman(private.to_nonzero_scalar(), public.as_affine());
        let info = [
            b"WebPush: info\0",
            &decoded(BROWSER_PUBLIC)[..],
            server_public,
        ]
        .concat();
        let input = derive::<32>(&decoded(AUTH), shared.raw_secret_bytes(), &info);
        let key = derive::<16>(salt, &*input, b"Content-Encoding: aes128gcm\0");
        let nonce = derive::<12>(salt, &*input, b"Content-Encoding: nonce\0");
        let mut content = Aes128Gcm::new((&*key).into())
            .decrypt((&*nonce).into(), ciphertext)
            .ok()?;
        (content.pop() == Some(LAST_RECORD)).then_some(content)
    }

    /// Gives these bytes in order, then fails.
    struct FixedBytes(Vec<u8>);

    impl TryRng for FixedBytes {
        type Error = io::Error;

        fn try_next_u32(&mut self) -> Result<u32, io::Error> {
            let mut bytes = [0; 4];
            self.try_fill_bytes(&mut bytes)?;
            Ok(u32::from_le_bytes(bytes))
        }

        fn try_next_u64(&mut self) -> Result<u64, io::Error> {
            let mut bytes = [0; 8];
            self.try_fill_bytes(&mut bytes)?;
            Ok(u64::from_le_bytes(bytes))
        }

        fn try_fill_bytes(&mut self, target: &mut [u8]) -> Result<(), io::Error> {
            if self.0.len() < target.len() {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let rest = self.0.split_off(target.len());
            target.copy_from_slice(&self.0);
            self.0 = rest;
            Ok(())
        }
    }

    impl TryCryptoRng for FixedBytes {}

    #[test]
    fn the_worked_example_of_rfc_8291_comes_out_byte_for_byte() {
        let message = PushMessage::new(PLAINTEXT.to_vec(), Duration::ZERO).expect("a message");
        let mut random = FixedBytes([decoded(SERVER_PRIVATE), decoded(SALT)].concat());
        let body = encrypt(&subscription(BROWSER_PUBLIC), &message, &mut random).expect("the body");
        assert_eq!(URL_SAFE_NO_PAD.encode(&body), BODY);
    }

    #[test]
    fn two_messages_with_the_same_content_give_different_bodies() {
        let (first, second) = (encrypted(PLAINTEXT), encrypted(PLAINTEXT));
        assert_ne!(first[..16], second[..16], "the salt");
        assert_ne!(first[21..HEADER_LEN], second[21..HEADER_LEN], "the key");
        assert_ne!(first[HEADER_LEN..], second[HEADER_LEN..], "the content");
    }

    #[test]
    fn an_empty_and_the_largest_payload_decrypt_back_to_themselves() {
        for (len, body_len) in [(0, 103), (PushMessage::MAX_PAYLOAD_LEN, 4096)] {
            let payload = vec![7; len];
            let body = encrypted(&payload);
            assert_eq!(body.len(), body_len);
            assert_eq!(decrypted(&body), Some(payload));
        }
    }

    #[test]
    fn a_body_changed_in_one_byte_does_not_decrypt() {
        let body = encrypted(PLAINTEXT);
        assert_eq!(decrypted(&body).as_deref(), Some(PLAINTEXT));
        for index in 0..body.len() {
            let mut changed = body.clone();
            changed[index] ^= 1;
            assert_eq!(decrypted(&changed), None, "byte {index}");
        }
    }

    #[test]
    fn a_key_that_is_not_a_point_on_the_curve_is_refused() {
        let mut off_the_curve = decoded(BROWSER_PUBLIC);
        off_the_curve[64] ^= 1;
        let mut wrong_form = decoded(BROWSER_PUBLIC);
        wrong_form[0] = 5;
        let message = PushMessage::new(PLAINTEXT.to_vec(), Duration::ZERO).expect("a message");
        for key in [off_the_curve, wrong_form, vec![0; 65], vec![0xff; 65]] {
            let subscription = subscription(&URL_SAFE_NO_PAD.encode(key));
            let error = encrypt(&subscription, &message, &mut SysRng).expect_err("not a point");
            assert!(matches!(error, PushError::InvalidKey { .. }), "{error:?}");
            assert_eq!(error.error_code(), "PUSH_015");
            assert_eq!(error.http_status_code(), 400);
        }
    }

    #[test]
    fn a_random_source_that_fails_is_an_error_with_its_cause() {
        let message = PushMessage::new(PLAINTEXT.to_vec(), Duration::ZERO).expect("a message");
        for given in [vec![], decoded(SERVER_PRIVATE)] {
            let error = encrypt(
                &subscription(BROWSER_PUBLIC),
                &message,
                &mut FixedBytes(given),
            )
            .expect_err("no random bytes");
            assert!(matches!(error, PushError::RandomSource { .. }), "{error:?}");
            assert_eq!(error.error_code(), "PUSH_016");
            assert_eq!(error.http_status_code(), 500);
            let cause = error.source().expect("the source's own error");
            assert_eq!(cause.to_string(), "unexpected end of file");
        }
    }

    #[test]
    fn what_holds_a_key_wipes_it_when_dropped() {
        // Fails to compile when a crate's `zeroize` feature is off.
        fn wiped<T: ZeroizeOnDrop>() {}
        wiped::<EphemeralSecret>();
        wiped::<SharedSecret>();
        wiped::<Sha256>();
        wiped::<Aes128>();
    }
}
