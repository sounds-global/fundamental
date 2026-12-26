//! The fixture app's routes: the pages generated from `pages/`, and what their islands and
//! forms ask the server for.

use fundamental::AnyError;
use fundamental::web::{HttpContext, Route, Router, StaticAsset};
use fundamental_navigator_fixture_islands::RECORDS;

use crate::PROBE_PATH;
use crate::pages::register_pages;

/// What a probe island's query reads; only the request matters.
const PROBE_ANSWER: &[u8] = b"read";

/// Where a document of another build of the app is answered.
const OTHER_BUILD_PATH: &str = "/other-build";

/// A document that names another build than the fixture's pages do, as an app deployed again
/// answers a page that was loaded before.
const OTHER_BUILD: &[u8] = b"<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<title>Another build</title><meta name=\"fundamental-build\" content=\"another-build\"></head>\
<body><h1>Another build</h1></body></html>";

/// `router` with every route of the fixture app: its generated pages and, beside them, each
/// route a page's island or form asks the server for, and what a probe island reads.
///
/// A form's route is added here, as one more `.route(…)` on the router, and nowhere else.
///
/// # Errors
/// When a generated page cannot be registered.
pub(crate) fn routes(router: Router<()>) -> Result<Router<()>, AnyError> {
    let mut router = register_pages(router)?
        .static_asset(
            PROBE_PATH,
            StaticAsset::typed(PROBE_ANSWER.to_vec(), "text/plain; charset=utf-8"),
        )
        .static_asset(
            OTHER_BUILD_PATH,
            StaticAsset::typed(OTHER_BUILD.to_vec(), "text/html; charset=utf-8"),
        );
    // The name of each record, which the `RecordName` island asks for at `/names/<record>`.
    for (record, name) in RECORDS {
        router = router.route(Route::get(
            format!("/names/{record}"),
            move |_: HttpContext<()>, (): ()| async move { Ok::<_, AnyError>(name.to_owned()) },
        ))?;
    }
    Ok(router)
}
