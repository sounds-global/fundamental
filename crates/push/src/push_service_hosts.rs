use crate::PushError;
use tracing::instrument;
use url::Host;

/// The push services of Chrome, Firefox, Edge and Safari, and of the browsers built on them.
const BROWSER_HOSTS: [&str; 4] = [
    "fcm.googleapis.com",
    "push.services.mozilla.com",
    "notify.windows.com",
    "push.apple.com",
];

/// The hosts a subscription's address may name, each with the hosts under it.
///
/// The default list has the push services of the major browsers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushServiceHosts(Vec<String>);

impl Default for PushServiceHosts {
    fn default() -> Self {
        Self(BROWSER_HOSTS.map(str::to_owned).to_vec())
    }
}

impl PushServiceHosts {
    /// Adds `host`, and every host under it, to the list.
    ///
    /// # Errors
    ///
    /// [`PushError::InvalidHost`] when `host` is not a host name: an IP address, a name with an
    /// empty label such as `.example.com`, or one with a scheme, a port or a path.
    #[instrument(name = "fundamental.push.allow_host", skip(self))]
    pub fn allow(mut self, host: &str) -> Result<Self, PushError> {
        match Host::parse(host) {
            Ok(Host::Domain(name)) if name.split('.').all(|label| !label.is_empty()) => {
                self.0.push(name);
                Ok(self)
            }
            _ => Err(PushError::InvalidHost {
                host: host.to_owned(),
            }),
        }
    }

    /// Whether `host`, as a parsed URL gives it, is on the list or under a host that is.
    pub(crate) fn contains(&self, host: &str) -> bool {
        self.0.iter().any(|listed| {
            host.strip_suffix(listed.as_str())
                .is_some_and(|under| under.is_empty() || under.ends_with('.'))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::PushServiceHosts;
    use crate::PushError;
    use fundamental_core::Error as _;

    #[test]
    fn the_major_browsers_push_services_are_built_in() {
        let hosts = PushServiceHosts::default();
        for host in [
            "fcm.googleapis.com",
            "updates.push.services.mozilla.com",
            "wns2-par02p.notify.windows.com",
            "web.push.apple.com",
        ] {
            assert!(hosts.contains(host), "{host}");
        }
    }

    #[test]
    fn a_host_that_ends_in_a_listed_name_without_the_dot_is_not_listed() {
        let hosts = PushServiceHosts::default();
        for host in [
            "evilfcm.googleapis.com",
            "evilpush.apple.com",
            "fcm.googleapis.com.evil.example",
            "googleapis.com",
        ] {
            assert!(!hosts.contains(host), "{host}");
        }
    }

    #[test]
    fn an_app_adds_a_host_of_its_own_and_keeps_the_built_in_ones() {
        let hosts = PushServiceHosts::default()
            .allow("Push.Example.NET")
            .expect("a host name");
        assert!(hosts.contains("push.example.net"));
        assert!(hosts.contains("eu.push.example.net"));
        assert!(hosts.contains("fcm.googleapis.com"));
    }

    #[test]
    fn a_name_that_is_not_a_host_is_not_added() {
        for host in [
            "",
            ".",
            ".example.net",
            "example.net.",
            "127.0.0.1",
            "[::1]",
            "https://example.net",
            "example.net:443",
        ] {
            let error = PushServiceHosts::default()
                .allow(host)
                .expect_err("not a host name");
            assert!(
                matches!(&error, PushError::InvalidHost { host: named } if named == host),
                "{error:?}"
            );
            assert_eq!(error.error_code(), "PUSH_014");
            assert_eq!(error.http_status_code(), 500);
        }
    }
}
