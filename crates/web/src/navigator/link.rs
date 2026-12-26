#[cfg(feature = "hydrate")]
use web_sys::{HtmlAnchorElement, Url};

/// The value of `data-navigation` that keeps a link, or every link inside the element that
/// carries it, out of the navigator's hands.
#[cfg(feature = "hydrate")]
const OPTED_OUT: &str = "[data-navigation=\"reload\"]";

/// What a navigator needs to know of a link to decide whether following it is its to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    /// The whole address the link leads to.
    pub(crate) href: String,
    /// The origin of that address.
    pub(crate) origin: String,
    /// Its path and query: what names a page.
    pub(crate) page: String,
    /// Its fragment, with the `#`, or empty.
    pub(crate) hash: String,
    /// The link's `target`.
    pub(crate) target: String,
    /// Whether the link downloads what it leads to.
    pub(crate) download: bool,
    /// The link's `rel`.
    pub(crate) rel: String,
    /// Whether the link, or an element around it, asks for a page load.
    pub(crate) opted_out: bool,
}

impl Link {
    /// Whether following this link is the navigator's to do, on a page of `origin` showing the
    /// path and query `shown`.
    ///
    /// It is not when the link leaves the origin, opens elsewhere than its own window,
    /// downloads, is marked `rel="external"`, asks for a page load, or only moves within the
    /// page on screen: the browser does each of those itself.
    pub(crate) fn is_ours(&self, origin: &str, shown: &str) -> bool {
        let own_window = self.target.is_empty() || self.target.eq_ignore_ascii_case("_self");
        let external = self
            .rel
            .split_ascii_whitespace()
            .any(|rel| rel.eq_ignore_ascii_case("external"));
        let within_the_page = self.page == shown && !self.hash.is_empty();
        self.origin == origin
            && own_window
            && !self.download
            && !external
            && !self.opted_out
            && !within_the_page
    }
}

#[cfg(feature = "hydrate")]
impl Link {
    /// What `anchor` leads to and asks for, or `None` when its address cannot be read.
    pub(crate) fn of(anchor: &HtmlAnchorElement) -> Option<Self> {
        let href = anchor.href();
        let url = Url::new(&href).ok()?;
        Some(Self {
            origin: url.origin(),
            page: format!("{}{}", url.pathname(), url.search()),
            hash: url.hash(),
            href,
            target: anchor.target(),
            download: anchor.has_attribute("download"),
            rel: anchor.rel(),
            opted_out: matches!(anchor.closest(OPTED_OUT), Ok(Some(_))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Link;

    const ORIGIN: &str = "https://example.com";

    fn link(page: &str) -> Link {
        Link {
            href: format!("{ORIGIN}{page}"),
            origin: ORIGIN.to_owned(),
            page: page.to_owned(),
            hash: String::new(),
            target: String::new(),
            download: false,
            rel: String::new(),
            opted_out: false,
        }
    }

    #[test]
    fn a_plain_link_to_another_page_of_the_origin_is_the_navigators() {
        assert!(link("/second").is_ours(ORIGIN, "/"));
        assert!(link("/list?page=2").is_ours(ORIGIN, "/list"));
    }

    #[test]
    fn a_link_to_the_page_on_screen_is_followed_again() {
        assert!(link("/").is_ours(ORIGIN, "/"));
    }

    #[test]
    fn a_link_to_another_origin_is_left_to_the_browser() {
        let mut elsewhere = link("/second");
        elsewhere.origin = "https://elsewhere.example".to_owned();
        assert!(!elsewhere.is_ours(ORIGIN, "/"));
    }

    #[test]
    fn a_link_that_opens_another_window_is_left_to_the_browser() {
        let mut blank = link("/second");
        blank.target = "_blank".to_owned();
        assert!(!blank.is_ours(ORIGIN, "/"));
        let mut own = link("/second");
        own.target = "_SELF".to_owned();
        assert!(own.is_ours(ORIGIN, "/"));
    }

    #[test]
    fn a_download_an_external_link_and_one_that_opts_out_are_left_to_the_browser() {
        let mut download = link("/report");
        download.download = true;
        assert!(!download.is_ours(ORIGIN, "/"));
        let mut external = link("/second");
        external.rel = "noopener External".to_owned();
        assert!(!external.is_ours(ORIGIN, "/"));
        let mut opted_out = link("/second");
        opted_out.opted_out = true;
        assert!(!opted_out.is_ours(ORIGIN, "/"));
    }

    #[test]
    fn a_link_to_a_place_in_the_page_on_screen_is_left_to_the_browser() {
        let mut place = link("/guide");
        place.hash = "#install".to_owned();
        assert!(!place.is_ours(ORIGIN, "/guide"));
        assert!(place.is_ours(ORIGIN, "/"), "a place in another page");
    }
}
