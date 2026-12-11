//! The fixture app's routes: the pages generated from `pages/`, and what their islands and
//! forms ask the server for.

use fundamental::AnyError;
use fundamental::web::{
    HttpContext, NAVIGATION_RENDER, NAVIGATION_RENDER_HEADER, Route, Router, StaticAsset,
};
use fundamental_navigator_fixture_islands::RECORDS;

use crate::pages::register_pages;
use crate::{LET_GO, PROBE_PATH, PageState};

/// What a probe island's query reads; only the request matters.
const PROBE_ANSWER: &[u8] = b"read";

/// A whole page at `/plain` that is never a navigation render, whoever asks.
const PLAIN: &str = "<!DOCTYPE html><html lang=\"en\"><head><title>Plain</title></head>\
<body><h1>Plain</h1></body></html>";

/// A page at `/apart` that names itself a navigation render but sits in a slot of its own, as a
/// page under another root layout does: it shares no slot with the fixture's pages.
const APART: &str = "<!DOCTYPE html><html lang=\"en\"><head><title>Apart</title></head>\
<body><!--slot:apart--><h1>Apart</h1><!--/slot:apart--></body></html>";

/// `router` with every route of the fixture app: its generated pages and, beside them, each
/// route a page's island or form asks the server for, what a probe island reads, the two
/// answers a navigation ends in a full page load for, `/plain` and `/apart`, and [`LET_GO`],
/// which lets the held answers of `/slow` go through the hold in the state it is served over.
///
/// A form's route is added here, as one more `.route(…)` on the router, and nowhere else.
///
/// # Errors
/// When a generated page cannot be registered.
pub(crate) fn routes(router: Router<PageState>) -> Result<Router<PageState>, AnyError> {
    let mut router = register_pages(router)?.static_asset(
        PROBE_PATH,
        StaticAsset::typed(PROBE_ANSWER.to_vec(), "text/plain; charset=utf-8"),
    );
    router = router
        .route(Route::html("/plain", |_: HttpContext<PageState>| async {
            Ok::<_, AnyError>(PLAIN.to_owned())
        }))?
        .route(Route::html(
            "/apart",
            |ctx: HttpContext<PageState>| async move {
                ctx.set_response_header(NAVIGATION_RENDER_HEADER, NAVIGATION_RENDER);
                Ok::<_, AnyError>(APART.to_owned())
            },
        ))?;
    // What a test asks for to let the held answers of `/slow` go.
    router = router.route(Route::get(
        LET_GO,
        |ctx: HttpContext<PageState>, (): ()| async move {
            ctx.state().let_go();
            Ok::<_, AnyError>("let go".to_owned())
        },
    ))?;
    // The name of each record, which the `RecordName` island asks for at `/names/<record>`.
    for (record, name) in RECORDS {
        router =
            router.route(Route::get(
                format!("/names/{record}"),
                move |_: HttpContext<PageState>, (): ()| async move {
                    Ok::<_, AnyError>(name.to_owned())
                },
            ))?;
    }
    Ok(router)
}
