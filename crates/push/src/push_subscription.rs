use crate::{PushServiceHosts, SubscriptionError};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use std::fmt::{self, Debug, Formatter};
use tracing::field::Empty;
use tracing::{Span, instrument};
use url::{Host, Url};

/// Where one browser is reached, and the two values it gave to encrypt for it.
///
/// Its address is one the app may call: `https`, port 443, on a host of the [`PushServiceHosts`]
/// it was parsed with. `Debug` shows the host only, since whoever has the address can push to it.
#[derive(Clone, PartialEq, Eq)]
pub struct PushSubscription {
    address: Url,
    p256dh: [u8; 65],
    auth: [u8; 16],
}

impl PushSubscription {
    /// Parses the JSON a browser gives for its subscription (`JSON.stringify(subscription)`),
    /// refusing an address outside `hosts`.
    ///
    /// # Errors
    ///
    /// A [`SubscriptionError`] that names the value and what is wrong with it.
    #[instrument(name = "fundamental.push.parse_subscription", skip_all, fields(host = Empty))]
    pub fn from_json(json: &str, hosts: &PushServiceHosts) -> Result<Self, SubscriptionError> {
        let json: Value =
            serde_json::from_str(json).map_err(|cause| SubscriptionError::NotJson { cause })?;
        let address = Url::parse(text(json.get("endpoint"), "endpoint")?)
            .map_err(|cause| SubscriptionError::NotAnAddress { cause })?;
        Span::current().record("host", address.host_str());
        check_address(&address, hosts)?;
        Ok(Self {
            address,
            p256dh: bytes(json.pointer("/keys/p256dh"), "keys.p256dh")?,
            auth: bytes(json.pointer("/keys/auth"), "keys.auth")?,
        })
    }

    /// The push service's address for this browser. It is a secret: whoever has it can push.
    #[must_use]
    pub fn address(&self) -> &str {
        self.address.as_str()
    }

    pub(crate) fn url(&self) -> &Url {
        &self.address
    }

    /// The browser's public key, an uncompressed P-256 point. Whether it is on the curve is not
    /// checked here.
    #[must_use]
    pub fn p256dh(&self) -> &[u8; 65] {
        &self.p256dh
    }

    /// The secret the browser authenticates messages with.
    #[must_use]
    pub fn auth(&self) -> &[u8; 16] {
        &self.auth
    }
}

impl Debug for PushSubscription {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushSubscription")
            .field("host", &self.address.host_str())
            .finish_non_exhaustive()
    }
}

fn check_address(address: &Url, hosts: &PushServiceHosts) -> Result<(), SubscriptionError> {
    if address.scheme() != "https" {
        return Err(SubscriptionError::NotHttps);
    }
    if !address.username().is_empty() || address.password().is_some() {
        return Err(SubscriptionError::UserInfo);
    }
    // `port` is `None` for 443, the scheme's own.
    if let Some(port) = address.port() {
        return Err(SubscriptionError::Port { port });
    }
    match address.host() {
        Some(Host::Domain(host)) if hosts.contains(host) => Ok(()),
        Some(Host::Ipv4(_) | Host::Ipv6(_)) => Err(SubscriptionError::IpAddress),
        _ => Err(SubscriptionError::HostNotListed {
            host: address.host_str().unwrap_or_default().to_owned(),
        }),
    }
}

fn text<'a>(value: Option<&'a Value>, field: &'static str) -> Result<&'a str, SubscriptionError> {
    value
        .ok_or(SubscriptionError::Missing { field })?
        .as_str()
        .ok_or(SubscriptionError::NotText { field })
}

fn bytes<const N: usize>(
    value: Option<&Value>,
    field: &'static str,
) -> Result<[u8; N], SubscriptionError> {
    let decoded = URL_SAFE_NO_PAD
        .decode(text(value, field)?)
        .map_err(|cause| SubscriptionError::NotBase64 { field, cause })?;
    decoded
        .try_into()
        .map_err(|decoded: Vec<u8>| SubscriptionError::WrongSize {
            field,
            expected: N,
            actual: decoded.len(),
        })
}

#[cfg(test)]
mod tests {
    use super::PushSubscription;
    use crate::{PushServiceHosts, SubscriptionError};
    use fundamental_core::Error as _;
    use serde_json::{Value, json};

    const ADDRESS: &str = "https://fcm.googleapis.com/fcm/send/the-path";
    const P256DH: &str =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";

    fn browser_json() -> Value {
        json!({
            "endpoint": ADDRESS,
            "expirationTime": null,
            "keys": { "p256dh": P256DH, "auth": AUTH },
        })
    }

    fn parse(json: &Value) -> Result<PushSubscription, SubscriptionError> {
        PushSubscription::from_json(&json.to_string(), &PushServiceHosts::default())
    }

    fn refusal(json: &Value) -> SubscriptionError {
        let error = parse(json).expect_err("a refused subscription");
        assert_eq!(error.http_status_code(), 400);
        error
    }

    fn address_refusal(address: &str) -> SubscriptionError {
        let mut json = browser_json();
        json["endpoint"] = address.into();
        refusal(&json)
    }

    #[test]
    fn a_browsers_json_parses() {
        let subscription = parse(&browser_json()).expect("a browser's subscription");
        assert_eq!(subscription.address(), ADDRESS);
        assert_eq!(subscription.p256dh()[..4], [0x04, 0x25, 0x71, 0xb2]);
        assert_eq!(subscription.auth()[..4], [0x05, 0x30, 0x59, 0x32]);
    }

    #[test]
    fn text_that_is_not_json_is_refused() {
        let error = PushSubscription::from_json("{", &PushServiceHosts::default())
            .expect_err("not a subscription");
        assert!(matches!(error, SubscriptionError::NotJson { .. }));
        assert_eq!(error.error_code(), "PUSH_001");
    }

    #[test]
    fn a_missing_value_is_refused_by_name() {
        let without_endpoint = json!({ "keys": { "p256dh": P256DH, "auth": AUTH } });
        let without_keys = json!({ "endpoint": ADDRESS });
        let without_p256dh = json!({ "endpoint": ADDRESS, "keys": { "auth": AUTH } });
        let without_auth = json!({ "endpoint": ADDRESS, "keys": { "p256dh": P256DH } });
        for (json, missing) in [
            (without_endpoint, "endpoint"),
            (without_keys, "keys.p256dh"),
            (without_p256dh, "keys.p256dh"),
            (without_auth, "keys.auth"),
            (json!([]), "endpoint"),
        ] {
            let error = refusal(&json);
            assert!(
                matches!(error, SubscriptionError::Missing { field } if field == missing),
                "{error:?}"
            );
            assert_eq!(error.error_code(), "PUSH_002");
        }
    }

    #[test]
    fn a_value_that_is_not_a_string_is_refused_by_name() {
        for (pointer, named) in [
            ("/endpoint", "endpoint"),
            ("/keys/p256dh", "keys.p256dh"),
            ("/keys/auth", "keys.auth"),
        ] {
            let mut json = browser_json();
            *json.pointer_mut(pointer).expect("a value") = 7.into();
            let error = refusal(&json);
            assert!(
                matches!(error, SubscriptionError::NotText { field } if field == named),
                "{error:?}"
            );
            assert_eq!(error.error_code(), "PUSH_003");
        }
    }

    #[test]
    fn an_encryption_value_that_is_not_base64url_is_refused_by_name() {
        for (key, named) in [("p256dh", "keys.p256dh"), ("auth", "keys.auth")] {
            let mut json = browser_json();
            json["keys"][key] = "not base64url".into();
            let error = refusal(&json);
            assert!(
                matches!(error, SubscriptionError::NotBase64 { field, .. } if field == named),
                "{error:?}"
            );
            assert_eq!(error.error_code(), "PUSH_004");
        }
    }

    #[test]
    fn an_encryption_value_of_the_wrong_size_is_refused_by_name() {
        for (key, value, size) in [
            ("p256dh", "", (65, 0)),
            ("p256dh", AUTH, (65, 16)),
            ("auth", "", (16, 0)),
            ("auth", P256DH, (16, 65)),
        ] {
            let mut json = browser_json();
            json["keys"][key] = value.into();
            let error = refusal(&json);
            let SubscriptionError::WrongSize {
                field,
                expected,
                actual,
            } = error
            else {
                panic!("{error:?}");
            };
            assert_eq!(field, format!("keys.{key}"));
            assert_eq!((expected, actual), size);
            assert_eq!(error.error_code(), "PUSH_005");
        }
    }

    #[test]
    fn an_address_that_is_not_a_url_is_refused() {
        for address in ["", "/fcm/send/abc", "https://"] {
            let error = address_refusal(address);
            assert!(
                matches!(error, SubscriptionError::NotAnAddress { .. }),
                "{error:?}"
            );
            assert_eq!(error.error_code(), "PUSH_006");
        }
    }

    #[test]
    fn an_address_that_is_not_https_is_refused() {
        for address in [
            "http://fcm.googleapis.com/a",
            "http://fcm.googleapis.com:443/a",
            "file:///etc/passwd",
        ] {
            let error = address_refusal(address);
            assert!(matches!(error, SubscriptionError::NotHttps), "{error:?}");
            assert_eq!(error.error_code(), "PUSH_007");
        }
    }

    #[test]
    fn an_ip_address_is_refused_however_it_is_written() {
        for address in [
            "https://127.0.0.1/a",
            "https://2130706433/a",
            "https://0x7f.1/a",
            "https://[::1]/a",
            "https://[::ffff:169.254.169.254]/a",
        ] {
            let error = address_refusal(address);
            assert!(matches!(error, SubscriptionError::IpAddress), "{error:?}");
            assert_eq!(error.error_code(), "PUSH_008");
        }
    }

    #[test]
    fn a_port_other_than_443_is_refused() {
        for named in [80, 8443] {
            let error = address_refusal(&format!("https://fcm.googleapis.com:{named}/a"));
            assert!(
                matches!(error, SubscriptionError::Port { port } if port == named),
                "{error:?}"
            );
            assert_eq!(error.error_code(), "PUSH_009");
        }
        let mut json = browser_json();
        json["endpoint"] = "https://fcm.googleapis.com:443/a".into();
        assert!(parse(&json).is_ok());
    }

    #[test]
    fn user_info_in_the_address_is_refused() {
        for address in [
            "https://user@fcm.googleapis.com/a",
            "https://user:password@fcm.googleapis.com/a",
            "https://:password@fcm.googleapis.com/a",
        ] {
            let error = address_refusal(address);
            assert!(matches!(error, SubscriptionError::UserInfo), "{error:?}");
            assert_eq!(error.error_code(), "PUSH_010");
        }
    }

    #[test]
    fn a_host_outside_the_list_is_refused() {
        for named in [
            "localhost",
            "vault.internal",
            "evilfcm.googleapis.com",
            "fcm.googleapis.com.evil.example",
        ] {
            let error = address_refusal(&format!("https://{named}/a"));
            assert!(
                matches!(&error, SubscriptionError::HostNotListed { host } if host == named),
                "{error:?}"
            );
            assert_eq!(error.error_code(), "PUSH_011");
        }
    }

    #[test]
    fn a_host_the_app_added_is_accepted() {
        let hosts = PushServiceHosts::default()
            .allow("push.example.net")
            .expect("a host name");
        let mut json = browser_json();
        json["endpoint"] = "https://push.example.net/a".into();
        assert!(PushSubscription::from_json(&json.to_string(), &hosts).is_ok());
    }

    #[test]
    fn debug_shows_the_host_and_no_secret() {
        let subscription = parse(&browser_json()).expect("a browser's subscription");
        assert_eq!(
            format!("{subscription:?}"),
            r#"PushSubscription { host: Some("fcm.googleapis.com"), .. }"#
        );
    }
}
