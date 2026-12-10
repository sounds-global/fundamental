/// A request the page made, as the browser saw it leave, and how it was answered.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SeenRequest {
    /// The method.
    pub method: String,
    /// The whole URL, query included — a fragment never leaves a browser.
    pub url: String,
    /// The body, when it had one the browser would show.
    pub body: Option<String>,
    /// The answer's status, once one arrived; a redirect's is the redirect's own.
    pub status: Option<u16>,
    /// Why no answer arrived, as the browser words it: a refused connection, a blocked request.
    pub failure: Option<String>,
}

impl SeenRequest {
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

    fn answered(status: Option<u16>, failure: Option<&str>) -> SeenRequest {
        SeenRequest {
            method: "GET".to_owned(),
            url: "http://127.0.0.1/".to_owned(),
            body: None,
            status,
            failure: failure.map(str::to_owned),
        }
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
