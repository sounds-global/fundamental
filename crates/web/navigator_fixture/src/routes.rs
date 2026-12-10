//! The fixture app's routes: the pages generated from `pages/`, and what their islands and
//! forms ask the server for.

use fundamental::AnyError;
use fundamental::web::{HttpContext, Route, Router};
use fundamental_navigator_fixture_islands::record_name;

use crate::pages::register_pages;

/// The records whose name the `RecordName` island asks for at `/names/<record>`.
const RECORDS: [&str; 2] = ["ada", "grace"];

/// `router` with every route of the fixture app: its generated pages and, beside them, each
/// route a page's island or form asks the server for.
///
/// A form's route is added here, as one more `.route(…)` on the router, and nowhere else.
///
/// # Errors
/// When a generated page cannot be registered.
pub(crate) fn routes(router: Router<()>) -> Result<Router<()>, AnyError> {
    let mut router = register_pages(router)?;
    for record in RECORDS {
        router = router.route(Route::get(
            format!("/names/{record}"),
            move |_: HttpContext<()>, (): ()| async move {
                Ok::<_, AnyError>(record_name(record).unwrap_or_default().to_owned())
            },
        ))?;
    }
    Ok(router)
}
