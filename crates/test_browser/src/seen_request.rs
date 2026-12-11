use crate::ResourceType;

/// A request the page made, as the browser saw it leave, and how it was answered.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SeenRequest {
    /// The method.
    pub method: String,
    /// The whole URL, query included — a fragment never leaves a browser.
    pub url: String,
    /// What the browser sent it for: [`ResourceType::Document`] for a page load,
    /// [`ResourceType::Fetch`] for a script's `fetch`, and so on.
    pub resource: ResourceType,
    /// The headers the request left with, by name as sent.
    pub headers: Vec<(String, String)>,
    /// The body, when it had one the browser would show.
    pub body: Option<String>,
    /// The answer's status, once one arrived; a redirect's is the redirect's own.
    pub status: Option<u16>,
    /// Why no answer arrived, as the browser words it: a refused connection, a blocked request.
    pub failure: Option<String>,
}

impl SeenRequest {
    /// The value of the request header `name`, which matches whatever its case, when it was sent.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(sent, _)| sent.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Whether the request failed: it was answered with a client or server error, or not at all.
    ///
    /// A request still waiting for its answer has not failed.
    #[must_use]
    pub fn failed(&self) -> bool {
        self.failure.is_some() || self.status.is_some_and(|status| status >= 400)
    }
}

#[cfg(test)]
mod tests {
    use super::SeenRequest;
    use crate::ResourceType;

    fn answered(status: Option<u16>, failure: Option<&str>) -> SeenRequest {
        SeenRequest {
            method: "GET".to_owned(),
            url: "http://127.0.0.1/".to_owned(),
            resource: ResourceType::Document,
            headers: vec![("Fundamental-Navigate".to_owned(), "1".to_owned())],
            body: None,
            status,
            failure: failure.map(str::to_owned),
        }
    }

    #[test]
    fn a_header_is_found_whatever_its_case_and_an_absent_one_is_none() {
        let request = answered(None, None);
        assert_eq!(request.header("fundamental-navigate"), Some("1"));
        assert_eq!(request.header("Fundamental-Navigate"), Some("1"));
        assert_eq!(request.header("Accept"), None);
    }

    #[test]
    fn a_request_still_waiting_has_not_failed() {
        assert!(!answered(None, None).failed());
    }

    #[test]
    fn a_request_answered_with_success_or_a_redirect_has_not_failed() {
        assert!(!answered(Some(200), None).failed());
        assert!(!answered(Some(302), None).failed());
        assert!(!answered(Some(399), None).failed());
    }

    #[test]
    fn a_request_answered_with_a_client_or_server_error_has_failed() {
        assert!(answered(Some(400), None).failed());
        assert!(answered(Some(404), None).failed());
        assert!(answered(Some(503), None).failed());
    }

    #[test]
    fn a_request_never_answered_has_failed() {
        assert!(answered(None, Some("net::ERR_CONNECTION_REFUSED")).failed());
    }
}
