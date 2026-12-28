use crate::PushError;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fundamental_core::secrets::SecretString;
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::Generate as _;
use p256::elliptic_curve::common::getrandom::SysRng;
use std::io;
use tracing::instrument;
use zeroize::Zeroizing;

/// A new VAPID private key, in the form
/// [`WebPushSettings::private_key`](crate::WebPushSettings::private_key) takes.
///
/// An app makes one and keeps it: a browser's subscription takes messages from that key only.
///
/// # Errors
///
/// [`PushError::RandomSource`] when the system's random source fails.
#[instrument(name = "fundamental.push.generate_vapid_key")]
pub fn generate_vapid_key() -> Result<SecretString, PushError> {
    let key = SigningKey::try_generate_from_rng(&mut SysRng).map_err(|cause| {
        PushError::RandomSource {
            cause: io::Error::other(cause),
        }
    })?;
    let bytes = Zeroizing::new(key.to_bytes());
    Ok(SecretString::new(URL_SAFE_NO_PAD.encode(bytes.as_slice())))
}
