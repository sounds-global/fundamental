//! [`asked`], the navigation requests a page made for an address.

use fundamental::web::NAVIGATE_HEADER;
use fundamental_test_browser::{Page, ResourceType, SeenRequest};

/// The navigation requests made for an address that ends in `ending`, in the order sent.
#[must_use]
pub fn asked(page: &Page, ending: &str) -> Vec<SeenRequest> {
    page.requests()
        .into_iter()
        .filter(|request| {
            request.url.ends_with(ending)
                && request.resource == ResourceType::Fetch
                && request.header(NAVIGATE_HEADER).is_some()
        })
        .collect()
}
