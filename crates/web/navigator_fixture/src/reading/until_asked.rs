//! [`until_asked`], waiting for the navigation requests a page makes for an address.

use fundamental_test_browser::Page;

use super::asked::asked;
use crate::pause::pause;

/// Waits until `count` navigation requests were made for an address that ends in `ending`, and
/// every one of them was answered.
///
/// # Panics
/// When that does not happen within five seconds, with the requests made.
pub async fn until_asked(page: &Page, ending: &str, count: usize) {
    for _ in 0..100 {
        let seen = asked(page, ending);
        if seen.len() >= count && seen.iter().all(|request| request.status.is_some()) {
            return;
        }
        pause(page, 50).await;
    }
    panic!("{count} requests for {ending}: {:?}", asked(page, ending));
}
