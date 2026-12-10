/// A request the page made, as the browser saw it leave, and how it was answered.
#[derive(Clone, Debug, PartialEq, Eq)]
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
