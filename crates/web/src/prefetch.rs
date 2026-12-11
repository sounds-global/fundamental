/// Does nothing: the navigator fetches a link's page ahead by itself.
///
/// This used to put a `<link rel="prefetch">` into the page when the pointer rested on a same-origin
/// link. The navigator now fetches ahead on its own, with no call from the app, and it also serves
/// signed-in pages, which the old `<link>` could not. Remove the call from the app's start-up code.
/// It adds no listener and no element.
#[deprecated(
    since = "0.1.0",
    note = "the navigator fetches ahead by itself; this call does nothing and can be removed"
)]
pub fn prefetch_links() {}
