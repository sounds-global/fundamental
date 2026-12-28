use fundamental_core::secrets::SecretString;
use serde::Deserialize;
use std::num::NonZeroU64;

/// What [`WebPushSender`](crate::WebPushSender) needs from an app's configuration.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct WebPushSettings {
    /// The app's VAPID private key: the 32 bytes of a P-256 key in base64url, as
    /// [`generate_vapid_key`](crate::generate_vapid_key) makes it.
    pub private_key: SecretString,
    /// Where a push service reaches the people behind the app: a `mailto:` or `https:` address.
    pub contact: String,
    /// The most seconds one send may take, from finding the host to the end of the answer. The
    /// default is 10.
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: NonZeroU64,
}

impl WebPushSettings {
    /// Settings with this key and contact, and the default time limit.
    #[must_use]
    pub fn new(private_key: SecretString, contact: impl Into<String>) -> Self {
        Self {
            private_key,
            contact: contact.into(),
            timeout_secs: default_timeout_secs(),
        }
    }
}

fn default_timeout_secs() -> NonZeroU64 {
    const { NonZeroU64::new(10).expect("ten is not zero") }
}

#[cfg(test)]
mod tests {
    use super::WebPushSettings;
    use serde_json::{from_value, json};

    #[test]
    fn a_section_with_a_key_and_a_contact_gets_ten_seconds_and_hides_its_key() {
        let section = json!({ "private_key": "the-key", "contact": "mailto:push@example.com" });
        let settings: WebPushSettings = from_value(section).expect("settings");
        assert_eq!(settings.private_key.expose(), "the-key");
        assert_eq!(settings.timeout_secs.get(), 10);
        assert!(!format!("{settings:?}").contains("the-key"));
    }

    #[test]
    fn a_misspelt_name_and_a_time_limit_of_zero_are_refused() {
        for (name, value) in [("timeout", 5), ("timeout_secs", 0)] {
            let section =
                json!({ "private_key": "k", "contact": "mailto:a@b.example", name: value });
            assert!(from_value::<WebPushSettings>(section).is_err(), "{name}");
        }
    }
}
