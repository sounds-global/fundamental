//! The fixture app's routes: the pages generated from `pages/`, and what their islands and
//! forms ask the server for.

use fundamental::AnyError;
use fundamental::web::{HttpContext, Route, Router};
use fundamental_navigator_fixture_islands::RECORDS;

use crate::pages::register_pages;

/// `router` with every route of the fixture app: its generated pages and, beside them, each
/// route a page's island or form asks the server for.
///
/// A form's route is added here, as one more `.route(…)` on the router, and nowhere else.
///
/// # Errors
/// When a generated page cannot be registered.
pub(crate) fn routes(router: Router<()>) -> Result<Router<()>, AnyError> {
    let mut router = register_pages(router)?;
    // The name of each record, which the `RecordName` island asks for at `/names/<record>`.
    for (record, name) in RECORDS {
        router = router.route(Route::get(
            format!("/names/{record}"),
            move |_: HttpContext<()>, (): ()| async move { Ok::<_, AnyError>(name.to_owned()) },
        ))?;
    }
    Ok(router)
}
