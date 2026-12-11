use tracing::debug;

use crate::http_handler::is_form;
use crate::{FetchSite, HttpContext, Method, NAVIGATE_HEADER, RequestHeaders};

/// What kind of caller a request is: a person navigating or a program reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    /// A top-level browser navigation. Wants a redirect.
    Navigation,
    /// Something reading a response programmatically. Wants a status.
    Programmatic,
}

impl Audience {
    /// Classify a request.
    ///
    /// `Sec-Fetch-Mode` decides where present, since script cannot forge it; otherwise only an
    /// `Accept` naming HTML makes a person, failing closed. The navigator's form post is a
    /// person's too: a same-origin `fetch` of an urlencoded form `POST` that carries
    /// [`NAVIGATE_HEADER`], answered as the browser's own form post would be.
    #[must_use]
    pub fn of<S>(context: &HttpContext<S>) -> Self {
        Self::classify(context.method(), context.headers())
    }

    /// Classify a request from its method and headers alone, as [`of`](Self::of) does.
    #[must_use]
    pub fn classify(method: Option<Method>, headers: &RequestHeaders) -> Self {
        let navigable = matches!(method, Some(Method::Get));
        match headers.get("sec-fetch-mode") {
            Some("navigate") => Self::Navigation,
            Some(mode) if is_navigator_form_post(method, mode, headers) => Self::Navigation,
            Some(mode) => {
                if headers.contains(NAVIGATE_HEADER) {
                    debug!(
                        method = ?method,
                        mode,
                        sec_fetch_site = ?headers.get("sec-fetch-site"),
                        content_type = ?headers.get("content-type"),
                        "navigation request header not honoured; answering as a program"
                    );
                }
                Self::Programmatic
            }
            None if navigable && accepts_html(headers) => Self::Navigation,
            None => Self::Programmatic,
        }
    }
}

/// Whether the caller asked for HTML by name; `*/*` does not count.
fn accepts_html(headers: &RequestHeaders) -> bool {
    headers
        .get("accept")
        .is_some_and(|accept| accept.contains("text/html"))
}

/// Whether a request in fetch `mode` is a form the navigator sent in place of the browser.
///
/// Only a same-origin `fetch` counts, as the browser says it, so the header is worth nothing
/// from another site.
fn is_navigator_form_post(method: Option<Method>, mode: &str, headers: &RequestHeaders) -> bool {
    matches!(method, Some(Method::Post))
        && matches!(mode, "cors" | "same-origin")
        && FetchSite::parse(headers.get("sec-fetch-site")) == FetchSite::SameOrigin
        && headers.contains(NAVIGATE_HEADER)
        && is_form(headers.get("content-type"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The headers of the navigator's form post, with `change` applied to them.
    fn navigator_post(change: &[(&str, Option<&str>)]) -> RequestHeaders {
        let mut pairs = vec![
            ("sec-fetch-mode", Some("cors")),
            ("sec-fetch-site", Some("same-origin")),
            ("content-type", Some("application/x-www-form-urlencoded")),
            (NAVIGATE_HEADER, Some("1")),
        ];
        for (name, value) in change {
            pairs.retain(|(kept, _)| kept != name);
            pairs.push((name, *value));
        }
        pairs
            .into_iter()
            .filter_map(|(name, value)| value.map(|value| (name.to_owned(), value.to_owned())))
            .collect()
    }

    fn post(headers: &RequestHeaders) -> Audience {
        Audience::classify(Some(Method::Post), headers)
    }

    #[test]
    fn the_navigators_form_post_is_a_navigation() {
        assert_eq!(post(&navigator_post(&[])), Audience::Navigation);
        assert_eq!(
            post(&navigator_post(&[("sec-fetch-mode", Some("same-origin"))])),
            Audience::Navigation
        );
        assert_eq!(
            post(&navigator_post(&[(
                "content-type",
                Some("application/x-www-form-urlencoded; charset=UTF-8")
            )])),
            Audience::Navigation
        );
    }

    #[test]
    fn the_header_counts_by_its_presence() {
        let headers = navigator_post(&[(NAVIGATE_HEADER, None)]).with_unreadable(NAVIGATE_HEADER);
        assert_eq!(post(&headers), Audience::Navigation);
    }

    #[test]
    fn without_the_header_a_fetch_is_a_program() {
        assert_eq!(
            post(&navigator_post(&[(NAVIGATE_HEADER, None)])),
            Audience::Programmatic
        );
    }

    #[test]
    fn the_header_from_another_site_is_not_honoured() {
        for site in [Some("same-site"), Some("cross-site"), Some("none"), None] {
            assert_eq!(
                post(&navigator_post(&[("sec-fetch-site", site)])),
                Audience::Programmatic,
                "{site:?}"
            );
        }
    }

    #[test]
    fn the_header_needs_a_fetch_mode_the_navigator_sends() {
        for mode in ["no-cors", "websocket", "nested-navigate"] {
            assert_eq!(
                post(&navigator_post(&[("sec-fetch-mode", Some(mode))])),
                Audience::Programmatic,
                "{mode}"
            );
        }
    }

    #[test]
    fn only_a_urlencoded_form_post_is_honoured() {
        for content_type in [
            Some("application/json"),
            Some("multipart/form-data; boundary=x"),
            None,
        ] {
            assert_eq!(
                post(&navigator_post(&[("content-type", content_type)])),
                Audience::Programmatic,
                "{content_type:?}"
            );
        }
    }

    #[test]
    fn only_a_post_is_honoured() {
        for method in [Method::Get, Method::Put, Method::Patch, Method::Delete] {
            assert_eq!(
                Audience::classify(Some(method), &navigator_post(&[])),
                Audience::Programmatic,
                "{method}"
            );
        }
    }
}
