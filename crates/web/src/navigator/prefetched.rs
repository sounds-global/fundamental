/// How long a page fetched ahead of a click may be put on screen for, in milliseconds. Past
/// it the page is fetched again: what it shows may have changed.
const FRESH_FOR_MS: f64 = 30_000.0;

/// A page fetched ahead of the click that asks for it: which page, when, and the fetch.
#[derive(Debug, Clone)]
pub(crate) struct Prefetched<F> {
    /// The path and query of the page.
    page: String,
    /// When the fetch started, in milliseconds since the epoch.
    at: f64,
    /// The fetch under way, or its answer.
    fetching: F,
}

impl<F> Prefetched<F> {
    /// The fetch `fetching` of `page`, started at `at`.
    pub(crate) fn new(page: impl Into<String>, at: f64, fetching: F) -> Self {
        Self {
            page: page.into(),
            at,
            fetching,
        }
    }

    /// Whether this is a fetch of `page` still fresh enough at `now` to be put on screen.
    pub(crate) fn serves(&self, page: &str, now: f64) -> bool {
        self.page == page && (0.0..FRESH_FOR_MS).contains(&(now - self.at))
    }

    /// The fetch.
    pub(crate) fn into_fetching(self) -> F {
        self.fetching
    }
}

#[cfg(test)]
mod tests {
    use super::Prefetched;

    #[test]
    fn a_fetch_serves_its_own_page_while_it_is_fresh() {
        let held = Prefetched::new("/second", 1_000.0, ());

        assert!(held.serves("/second", 1_000.0));
        assert!(held.serves("/second", 30_999.0));
    }

    #[test]
    fn a_fetch_does_not_serve_another_page() {
        let held = Prefetched::new("/second", 1_000.0, ());

        assert!(!held.serves("/second?tab=2", 1_500.0));
        assert!(!held.serves("/", 1_500.0));
    }

    #[test]
    fn a_fetch_past_its_freshness_or_from_a_clock_set_back_serves_nothing() {
        let held = Prefetched::new("/second", 1_000.0, ());

        assert!(!held.serves("/second", 31_000.0));
        assert!(!held.serves("/second", 999.0));
    }

    #[test]
    fn the_fetch_is_handed_over_as_it_was_given() {
        assert_eq!(Prefetched::new("/second", 0.0, 7).into_fetching(), 7);
    }
}
