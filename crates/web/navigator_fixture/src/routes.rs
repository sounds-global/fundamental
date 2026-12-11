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

/// Where the stylesheet both described pages link is served.
const HEADS_STYLESHEET_PATH: &str = "/heads.css";

/// The stylesheet both described pages link, so their heads share one.
const HEADS_STYLESHEET: &[u8] = b"main { display: block; }\n";

/// Where the stylesheet only `/redescribed` links is served.
const REDESCRIBED_STYLESHEET_PATH: &str = "/redescribed.css";

/// The stylesheet only `/redescribed` links, which a navigation to it never adds to the head.
const REDESCRIBED_STYLESHEET: &[u8] = b"h1 { display: block; }\n";

/// Where the stylesheet of the long pages and of the pane's pages is served, which they link.
pub(crate) const SCROLL_STYLESHEET_PATH: &str = "/scroll.css";

/// The stylesheet of the long pages and of the pane's pages: the pane's shell is fixed, its
/// sidebar and its content pane each scroll and the window does not, every scroll the page
/// asks for is smooth, as a page's CSS sets it for its links, unless the person asked for
/// reduced motion, and the window and the pane keep 48 pixels (`3rem`) free at their top when
/// they scroll to a section, as under a sticky header.
const SCROLL_STYLESHEET: &[u8] = b"html, .pane-sidebar, .pane { scroll-behavior: smooth; }\n\
@media (prefers-reduced-motion: reduce) { html, .pane-sidebar, .pane { scroll-behavior: auto; } }\n\
html, .pane { scroll-padding-top: 3rem; }\n\
.pane-sidebar { display: block; height: 8rem; overflow-y: auto; }\n\
.pane-sidebar a { display: block; }\n\
.pane { display: block; height: 12rem; overflow-y: auto; }\n";

/// A whole page at `/plain` that is never a navigation render, whoever asks.
const PLAIN: &str = "<!DOCTYPE html><html lang=\"en\"><head><title>Plain</title></head>\
<body><h1>Plain</h1></body></html>";

/// A page at `/apart` that names itself a navigation render but sits in a slot of its own, as a
/// page under another root layout does: it shares no slot with the fixture's pages.
const APART: &str = "<!DOCTYPE html><html lang=\"en\"><head><title>Apart</title></head>\
<body><!--slot:apart--><h1>Apart</h1><!--/slot:apart--></body></html>";

/// `router` with every route of the fixture app: its generated pages and, beside them, each
/// route a page's island or form asks the server for, what a probe island reads, the stylesheets
/// the described pages and the scrolling pages link, the two answers a navigation ends in a full
/// page load for, `/plain` and `/apart`, and [`LET_GO`], which lets the held answers of `/slow`
/// go through the hold in the state it is served over.
///
/// A form's route is added here, as one more `.route(…)` on the router, and nowhere else.
///
/// # Errors
/// When a generated page cannot be registered.
pub(crate) fn routes(router: Router<PageState>) -> Result<Router<PageState>, AnyError> {
    let mut router = register_pages(router)?
        .static_asset(
            PROBE_PATH,
            StaticAsset::typed(PROBE_ANSWER.to_vec(), "text/plain; charset=utf-8"),
        )
        .static_asset(
            HEADS_STYLESHEET_PATH,
            StaticAsset::typed(HEADS_STYLESHEET.to_vec(), "text/css; charset=utf-8"),
        )
        .static_asset(
            REDESCRIBED_STYLESHEET_PATH,
            StaticAsset::typed(REDESCRIBED_STYLESHEET.to_vec(), "text/css; charset=utf-8"),
        )
        .static_asset(
            SCROLL_STYLESHEET_PATH,
            StaticAsset::typed(SCROLL_STYLESHEET.to_vec(), "text/css; charset=utf-8"),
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
