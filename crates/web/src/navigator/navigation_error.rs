use fundamental_macros::Error;

/// Why a navigation was not made in place, and went on as a page load instead.
#[derive(Debug, Error)]
#[non_exhaustive]
pub(crate) enum NavigationError {
    /// The page could not be fetched, or its answer could not be read.
    #[error(
        code = "NAV_001",
        message = "The page could not be fetched.",
        developer_message = "the page could not be fetched: {0}",
        status = 502,
        retryable
    )]
    Fetch(String),

    /// The page answered a status no page is put on screen from.
    #[error(code = "NAV_002", message = "the page answered {status}", status = 502)]
    Answer {
        /// The status the page answered.
        status: u16,
    },

    /// The answer is not an HTML document.
    #[error(
        code = "NAV_003",
        message = "the page answered {content_type}, not an HTML document",
        status = 502
    )]
    NotHtml {
        /// The answer's content type.
        content_type: String,
    },

    /// The answer came from another origin, after a redirect.
    #[error(
        code = "NAV_004",
        message = "the page was answered from {url}, on another origin",
        status = 502
    )]
    OtherOrigin {
        /// The address that answered.
        url: String,
    },

    /// The answer came from another build of the app, or from no build of it.
    #[error(
        code = "NAV_005",
        message = "the page on screen is of the build {on_screen} and the answer of {incoming}",
        status = 409
    )]
    OtherBuild {
        /// The build of the page on screen.
        on_screen: String,
        /// The build the answer names, or `none`.
        incoming: String,
    },

    /// The browser refused a step of putting the page on screen.
    #[error(
        code = "NAV_006",
        message = "The page could not be put on screen.",
        developer_message = "the page could not be put on screen: {0}",
        status = 500
    )]
    Dom(String),

    /// The islands of the part put on screen were not brought to life.
    #[error(
        code = "NAV_007",
        message = "The page's islands could not be brought to life.",
        developer_message = "the islands of the new part were not brought to life: {0}",
        status = 500
    )]
    Hydration(String),
}

/// What a browser value says of itself, for an error or a log line.
#[cfg(feature = "hydrate")]
pub(crate) fn told(value: &wasm_bindgen::JsValue) -> String {
    use wasm_bindgen::JsCast;

    value.dyn_ref::<js_sys::Error>().map_or_else(
        || format!("{value:?}"),
        |error| String::from(error.message()),
    )
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;

    use super::NavigationError;

    #[test]
    fn each_reason_has_its_own_code() {
        let reasons = [
            (NavigationError::Fetch("offline".to_owned()), "NAV_001"),
            (NavigationError::Answer { status: 500 }, "NAV_002"),
            (
                NavigationError::NotHtml {
                    content_type: "application/pdf".to_owned(),
                },
                "NAV_003",
            ),
            (
                NavigationError::OtherOrigin {
                    url: "https://elsewhere.example/".to_owned(),
                },
                "NAV_004",
            ),
            (
                NavigationError::OtherBuild {
                    on_screen: "a".to_owned(),
                    incoming: "b".to_owned(),
                },
                "NAV_005",
            ),
            (NavigationError::Dom("no body".to_owned()), "NAV_006"),
            (NavigationError::Hydration("refused".to_owned()), "NAV_007"),
        ];
        for (reason, code) in reasons {
            assert_eq!(reason.error_code(), code);
        }
    }

    #[test]
    fn a_reason_says_what_it_met() {
        let other_build = NavigationError::OtherBuild {
            on_screen: "a1".to_owned(),
            incoming: "b2".to_owned(),
        };
        assert!(other_build.to_string().contains("a1"), "{other_build}");
        assert!(other_build.to_string().contains("b2"), "{other_build}");
    }
}
