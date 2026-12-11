//! The fixture app's routes: the pages generated from `pages/`, and what their islands and
//! forms ask the server for.

use fundamental::AnyError;
use fundamental::api::Redirect;
use fundamental::web::{
    BUILD_META, HttpContext, Method, NAVIGATION_RENDER, NAVIGATION_RENDER_HEADER, Route, Router,
    ServerError, StaticAsset, StaticSource,
};
use fundamental_navigator_fixture_islands::RECORDS;
use serde_json::Value;

use crate::fixture::Served;
use crate::pages::register_pages;
use crate::{LET_GO, PROBE_PATH, PageState, SESSION_COOKIE};

/// What a probe island's query reads; only the request matters.
const PROBE_ANSWER: &[u8] = b"read";

/// Where the stylesheet both described pages link is served.
const HEADS_STYLESHEET_PATH: &str = "/heads.css";

/// The stylesheet both described pages link, so their heads share one.
const HEADS_STYLESHEET: &[u8] = b"main { display: block; }\n";

/// Where the stylesheet only `/styled` links is served.
const STYLED_STYLESHEET_PATH: &str = "/styled.css";

/// The stylesheet only `/styled` links.
const STYLED_STYLESHEET: &[u8] = b"h1 { display: block; }\n";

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

/// What [`named_answer`] writes: the build the answer names, its language, its heading and the
/// island inside it, when it has one.
#[derive(Clone, Copy)]
struct NamedAnswer<'a> {
    build: &'a str,
    lang: &'a str,
    heading: &'a str,
    island: Option<&'a str>,
}

/// A navigation render that names `build` and is written in `lang`, its heading `heading`, with
/// `island` inside when it is given: a document of the app's own, as `/plain` is, whose head
/// holds nothing the page on screen lacks.
fn named_answer(answer: &NamedAnswer<'_>) -> String {
    let NamedAnswer {
        build,
        lang,
        heading,
        island,
    } = *answer;
    let island = island
        .map(|component| format!("<leptos-island data-component=\"{component}\"></leptos-island>"))
        .unwrap_or_default();
    format!(
        "<!DOCTYPE html><html lang=\"{lang}\"><head><title>{heading}</title>\
<meta name=\"{BUILD_META}\" content=\"{build}\"></head>\
<body><!--slot:apart--><h1>{heading}</h1>{island}<!--/slot:apart--></body></html>"
    )
}

/// Where the files of `served/` are served: files of the app that are no page.
const FILES_PATH: &str = "/files";

/// The fixture's files that are no page, served at [`FILES_PATH`].
const SERVED_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/served");

/// The build `/redeployed` names: another than the one every page of the fixture names.
const NEXT_BUILD: &str = "the-next-release";

/// Where `/moved` sends a reader: a page of the app.
const MOVED_TO: &str = "/second?from=moved";

/// Where the controls' "Save" writes; `/written` shows what was written.
const WRITTEN_PATH: &str = "/written";

/// Where `/post/redirect` sends a reader once the form is saved: a page of the app.
const POSTED_TO: &str = "/second?from=post";

/// `router` with every route of the fixture app: its generated pages and, beside them, each
/// route a page's island or form asks the server for, what a probe island reads, the stylesheets
/// the described pages and the scrolling pages link, the files of `served/`, the answers a
/// navigation is tested against: `/plain` (no navigation render), `/apart` (a slot of its own),
/// `/not-html` (a navigation render that is not HTML), `/moved` (a redirect within the app) and
/// `/away` (a redirect to another origin), and [`LET_GO`], which lets the held answers of `/slow`
/// go through the hold in the state it is served over.
///
/// Served in development ([`Served::InDevelopment`]), `served/` is read from disk and the
/// development live reload is mounted, as an app in development serves its files: every page then
/// knows it is in development.
///
/// A form's route is added here, as one more `.route(…)` on the router, and nowhere else.
///
/// # Errors
/// When a generated page cannot be registered, and when `served/` cannot be read.
pub(crate) fn routes(
    router: Router<PageState>,
    served: Served,
) -> Result<Router<PageState>, AnyError> {
    let development = served.in_development();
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
            STYLED_STYLESHEET_PATH,
            StaticAsset::typed(STYLED_STYLESHEET.to_vec(), "text/css; charset=utf-8"),
        )
        .static_asset(
            SCROLL_STYLESHEET_PATH,
            StaticAsset::typed(SCROLL_STYLESHEET.to_vec(), "text/css; charset=utf-8"),
        )
        .static_dir_from(
            FILES_PATH,
            SERVED_DIR,
            StaticSource::for_development(development),
        )?
        .live_reload_when(development)?;
    router = navigation_answers(router)?;
    router = form_actions(router)?;
    // What a test asks for to let the held answers of `/slow` go.
    router = router.route(Route::get(
        LET_GO,
        |ctx: HttpContext<PageState>, (): ()| async move {
            ctx.state().let_go();
            Ok::<_, AnyError>("let go".to_owned())
        },
    ))?;
    // What the controls' "Save" writes: one more write, which `/written` shows.
    router = router.route(Route::post(
        WRITTEN_PATH,
        |ctx: HttpContext<PageState>, (): ()| async move {
            ctx.state().write();
            Ok::<_, AnyError>("written".to_owned())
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

/// `router` with the answers a navigation is tested against: `/plain` (no navigation render),
/// `/apart` (a slot of its own), `/not-html` (a navigation render that is not HTML), `/moved` (a
/// redirect within the app) and `/away` (a redirect to another origin).
///
/// # Errors
/// When one of them cannot be routed.
fn navigation_answers(router: Router<PageState>) -> Result<Router<PageState>, AnyError> {
    Ok(router
        .route(Route::html("/plain", |_: HttpContext<PageState>| async {
            Ok::<_, AnyError>(PLAIN.to_owned())
        }))?
        .route(Route::html(
            "/apart",
            |ctx: HttpContext<PageState>| async move {
                ctx.set_response_header(NAVIGATION_RENDER_HEADER, NAVIGATION_RENDER);
                Ok::<_, AnyError>(APART.to_owned())
            },
        ))?
        .route(Route::html(
            "/dutch",
            |ctx: HttpContext<PageState>| async move {
                ctx.set_response_header(NAVIGATION_RENDER_HEADER, NAVIGATION_RENDER);
                Ok::<_, AnyError>(named_answer(&NamedAnswer {
                    build: ctx.build_name().as_str(),
                    lang: "nl",
                    heading: "Nederlands",
                    island: None,
                }))
            },
        ))?
        .route(Route::html(
            "/redeployed",
            |ctx: HttpContext<PageState>| async move {
                ctx.set_response_header(NAVIGATION_RENDER_HEADER, NAVIGATION_RENDER);
                Ok::<_, AnyError>(named_answer(&NamedAnswer {
                    build: NEXT_BUILD,
                    lang: "en",
                    heading: "Redeployed",
                    island: Some("PageCounter"),
                }))
            },
        ))?
        .route(Route::get(
            "/not-html",
            |ctx: HttpContext<PageState>, (): ()| async move {
                ctx.set_response_header(NAVIGATION_RENDER_HEADER, NAVIGATION_RENDER);
                Ok::<_, AnyError>("a navigation render that is not HTML".to_owned())
            },
        ))?
        .route(Route::html(
            "/moved",
            |ctx: HttpContext<PageState>| async move {
                ctx.redirect(Redirect::temporary(MOVED_TO)?);
                Ok::<_, AnyError>(String::new())
            },
        ))?
        .route(Route::html(
            "/away",
            |ctx: HttpContext<PageState>| async move {
                ctx.redirect(Redirect::temporary(another_origin(&ctx)?)?);
                Ok::<_, AnyError>(String::new())
            },
        ))?)
}

/// `router` with the actions the forms of `/post` send to, each a `POST` of an urlencoded form:
/// `/post/redirect` saves and sends the reader on to `/second?from=post`; `/post/errors` refuses
/// the form, which the error page shows again with its error; `/post/fails` fails (a `500`, the
/// error page); `/post/plain` answers with JSON, which is no navigation render; and
/// `/post/to-plain` redirects to `/plain`, a page that is none either; and `/sign-out` ends the
/// session (its cookie is removed) and sends the reader back to `/post`.
///
/// # Errors
/// When one of them cannot be routed.
fn form_actions(router: Router<PageState>) -> Result<Router<PageState>, AnyError> {
    Ok(
        router
            .route(Route::action_form(
                Method::Post,
                "/post/redirect",
                |ctx: HttpContext<PageState>, _: Value| async move {
                    ctx.redirect(Redirect::see_other(POSTED_TO)?);
                    Ok::<_, AnyError>(String::new())
                },
            ))?
            .route(Route::action_form(
                Method::Post,
                "/post/errors",
                |_: HttpContext<PageState>, _: Value| async move {
                    Err::<String, _>(AnyError::new(ServerError::deserialize(
                        "the text is refused",
                    )))
                },
            ))?
            .route(Route::action_form(
                Method::Post,
                "/post/fails",
                |_: HttpContext<PageState>, _: Value| async move {
                    Err::<String, _>(AnyError::new(ServerError::internal("the action failed")))
                },
            ))?
            .route(Route::action_form(
                Method::Post,
                "/sign-out",
                |ctx: HttpContext<PageState>, _: Value| async move {
                    ctx.set_response_header(
                        "Set-Cookie",
                        format!("{SESSION_COOKIE}=; Path=/; Max-Age=0"),
                    );
                    ctx.redirect(Redirect::see_other("/post")?);
                    Ok::<_, AnyError>(String::new())
                },
            ))?
            .route(Route::action_form(
                Method::Post,
                "/post/plain",
                |_: HttpContext<PageState>, _: Value| async move {
                    Ok::<_, AnyError>("saved".to_owned())
                },
            ))?
            .route(Route::action_form(
                Method::Post,
                "/post/to-plain",
                |ctx: HttpContext<PageState>, _: Value| async move {
                    ctx.redirect(Redirect::see_other("/plain")?);
                    Ok::<_, AnyError>(String::new())
                },
            ))?,
    )
}

/// `/second` of this server on another origin: `localhost` at the port the request reached,
/// which the browser holds apart from the `127.0.0.1` the fixture is opened at.
///
/// # Errors
/// When the request names no host with a port.
fn another_origin(ctx: &HttpContext<PageState>) -> Result<String, ServerError> {
    let port = ctx
        .header("host")
        .and_then(|host| host.rsplit_once(':'))
        .map(|(_, port)| port)
        .ok_or_else(|| ServerError::internal("the request names no host with a port"))?;
    Ok(format!("http://localhost:{port}/second"))
}
