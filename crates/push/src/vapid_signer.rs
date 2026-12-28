use crate::{PushError, WebPushSettings};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use reqwest::header::HeaderValue;
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing::debug;
use url::Url;
use zeroize::Zeroizing;

/// How long a signature is valid; RFC 8292 allows a day.
const VALID_FOR: Duration = Duration::from_secs(12 * 60 * 60);
/// A signature with no more than this left is replaced, so none ends on its way.
const RENEW_BEFORE: Duration = Duration::from_secs(5 * 60);
/// The most signatures kept: a listed host allows every host under it, so a browser picks the name.
const MAX_KEPT: usize = 256;

/// Signs an app's requests with its VAPID key (RFC 8292), one signature per push service.
#[derive(Debug)]
pub(crate) struct VapidSigner {
    key: SigningKey,
    public_key: String,
    contact: String,
    /// The header of each origin, and when its signature ends.
    kept: Mutex<HashMap<String, (HeaderValue, SystemTime)>>,
}

impl VapidSigner {
    pub(crate) fn new(settings: &WebPushSettings) -> Result<Self, PushError> {
        // Neither cause is kept: a decoding error names a character of the key.
        let key = URL_SAFE_NO_PAD
            .decode(settings.private_key.expose())
            .map(Zeroizing::new)
            .map_err(|_| PushError::InvalidPrivateKey)?;
        let key = SigningKey::from_slice(&key).map_err(|_| PushError::InvalidPrivateKey)?;
        if !Url::parse(&settings.contact)
            .is_ok_and(|contact| matches!(contact.scheme(), "mailto" | "https"))
        {
            return Err(PushError::InvalidContact);
        }
        let public_key = URL_SAFE_NO_PAD.encode(key.verifying_key().to_sec1_point(false));
        Ok(Self {
            key,
            public_key,
            contact: settings.contact.clone(),
            kept: Mutex::default(),
        })
    }

    pub(crate) fn public_key(&self) -> &str {
        &self.public_key
    }

    /// The `Authorization` header for a request to `origin` at `now`.
    pub(crate) fn authorization(&self, origin: &str, now: SystemTime) -> HeaderValue {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((header, ends)) = kept.get(origin)
            && ends
                .duration_since(now)
                .is_ok_and(|left| left > RENEW_BEFORE)
        {
            return header.clone();
        }
        let ends = now + VALID_FOR;
        let header = self.sign(origin, ends);
        if kept.len() >= MAX_KEPT {
            kept.clear();
        }
        kept.insert(origin.to_owned(), (header.clone(), ends));
        debug!(origin, kept = kept.len(), "signed for a push service");
        header
    }

    fn sign(&self, origin: &str, ends: SystemTime) -> HeaderValue {
        // A clock set before 1970 gives a signature that has ended, which the push service refuses.
        let ends = ends
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let claims = json!({ "aud": origin, "exp": ends, "sub": self.contact });
        let signed = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(r#"{"typ":"JWT","alg":"ES256"}"#),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let signature: Signature = self.key.sign(signed.as_bytes());
        let signature = URL_SAFE_NO_PAD.encode(signature.to_bytes());
        let mut header = HeaderValue::try_from(format!(
            "vapid t={signed}.{signature}, k={}",
            self.public_key
        ))
        .expect("base64url is allowed in a header");
        header.set_sensitive(true);
        header
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_KEPT, RENEW_BEFORE, VALID_FOR, VapidSigner};
    use crate::{PushError, WebPushSettings, generate_vapid_key};
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use fundamental_core::Error as _;
    use fundamental_core::secrets::SecretString;
    use p256::ecdsa::signature::Verifier as _;
    use p256::ecdsa::{Signature, VerifyingKey};
    use serde_json::{Value, json};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    const ORIGIN: &str = "https://fcm.googleapis.com";
    const CONTACT: &str = "mailto:push@example.com";

    fn signer() -> VapidSigner {
        let key = generate_vapid_key().expect("a key");
        VapidSigner::new(&WebPushSettings::new(key, CONTACT)).expect("a signer")
    }

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    fn decoded(text: &str) -> Vec<u8> {
        URL_SAFE_NO_PAD.decode(text).expect("base64url")
    }

    #[test]
    fn the_signature_verifies_and_names_the_audience_the_expiry_and_the_contact() {
        let signer = signer();
        let header = signer.authorization(ORIGIN, now());
        assert!(header.is_sensitive());

        let (token, key) = header
            .to_str()
            .expect("text")
            .strip_prefix("vapid t=")
            .and_then(|rest| rest.split_once(", k="))
            .expect("the vapid scheme with t and k");
        assert_eq!(key, signer.public_key());
        let (signed, signature) = token.rsplit_once('.').expect("a signed token");
        VerifyingKey::from_sec1_bytes(&decoded(key))
            .expect("a public key")
            .verify(
                signed.as_bytes(),
                &Signature::from_slice(&decoded(signature)).expect("a signature"),
            )
            .expect("signed with the private half");

        let (head, claims) = signed.split_once('.').expect("a header and claims");
        let read = |part| serde_json::from_slice::<Value>(&decoded(part)).expect("JSON");
        assert_eq!(read(head), json!({ "typ": "JWT", "alg": "ES256" }));
        assert_eq!(
            read(claims),
            json!({ "aud": ORIGIN, "exp": 1_800_000_000 + 12 * 60 * 60, "sub": CONTACT })
        );
    }

    #[test]
    fn a_signature_is_reused_for_its_origin_until_it_is_nearly_over() {
        let signer = signer();
        let first = signer.authorization(ORIGIN, now());
        assert_ne!(
            signer.authorization("https://web.push.apple.com", now()),
            first
        );

        let nearly_over = now() + VALID_FOR - RENEW_BEFORE;
        let before = nearly_over - Duration::from_secs(1);
        assert_eq!(signer.authorization(ORIGIN, before), first);
        assert_ne!(signer.authorization(ORIGIN, nearly_over), first);
    }

    #[test]
    fn the_signatures_kept_are_bounded() {
        let signer = signer();
        for host in 0..=MAX_KEPT {
            signer.authorization(&format!("https://{host}.notify.windows.com"), now());
        }
        assert!(signer.kept.lock().expect("the kept").len() <= MAX_KEPT);
    }

    #[test]
    fn a_private_key_that_is_none_is_refused_and_not_shown() {
        let zero = "A".repeat(43);
        for key in ["", "not base64url!", "c2hvcnQ", zero.as_str()] {
            let settings = WebPushSettings::new(SecretString::new(key.to_owned()), CONTACT);
            let error = VapidSigner::new(&settings).expect_err("not a private key");
            assert!(matches!(error, PushError::InvalidPrivateKey), "{error:?}");
            assert_eq!(error.error_code(), "PUSH_017");
            assert_eq!(error.http_status_code(), 500);
        }
    }

    #[test]
    fn a_contact_that_is_not_a_mail_or_https_address_is_refused() {
        for contact in ["", "push@example.com", "http://example.com", "tel:112"] {
            let key = generate_vapid_key().expect("a key");
            let error =
                VapidSigner::new(&WebPushSettings::new(key, contact)).expect_err("not a contact");
            assert!(matches!(error, PushError::InvalidContact), "{error:?}");
            assert_eq!(error.error_code(), "PUSH_018");
            assert_eq!(error.http_status_code(), 500);
        }
    }
}
