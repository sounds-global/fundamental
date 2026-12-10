//! The fixture app's routes: the pages generated from `pages/`, and what their forms post to.

use fundamental::AnyError;
use fundamental::web::Router;

use crate::pages::register_pages;

/// `router` with every route of the fixture app: its generated pages and, beside them, each
/// route a page's form posts to.
///
/// A form's route is added here, as one more `.route(…)` on the router, and nowhere else.
///
/// # Errors
/// When a generated page cannot be registered.
pub(crate) fn routes(router: Router<()>) -> Result<Router<()>, AnyError> {
    let router = register_pages(router)?;
    Ok(router)
}
