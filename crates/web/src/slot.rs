use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use leptos::prelude::*;
use leptos::tachys::{
    html::attribute::any_attribute::AnyAttribute,
    hydration::Cursor,
    no_attrs,
    view::{Position, PositionState, Render, RenderHtml},
};
use tracing::{instrument, warn};

use crate::page_context::PageContext;

/// What a slot's opening comment holds before its key: `<!--slot:KEY-->`. The navigator reads
/// the same text.
pub(crate) const SLOT_OPENING: &str = "slot:";

/// What a slot's closing comment holds before its key: `<!--/slot:KEY-->`. The navigator reads
/// the same text.
pub(crate) const SLOT_CLOSING: &str = "/slot:";

/// Wraps `children` in a slot: an opening and a closing HTML comment that carry a key.
///
/// No element is added, so the element tree and every selector see what they saw before.
/// The key is made from `identity`, which names the layout or route, and `prefix`, the route
/// template's prefix the slot applies at (`/teams/[team]`), with each captured segment filled
/// in from the current request. The same layout under `/teams/acme` and `/teams/zen` therefore
/// gets two keys; the query string never changes one.
///
/// A capture in `prefix` is written either as a page file does (`[team]`, `[...rest]`) or as a
/// route template does (`{team}`, `{*rest}`). A capture the request holds no value for, or a
/// render with no [`PageContext`], leaves the segment as written in the key and logs a warning,
/// so such a key no longer tells one URL from another.
///
/// The key is opaque: a hash that holds neither a source path nor a path segment in the clear,
/// and the same within one build. The comments carry nothing else, so a captured value cannot
/// break out of them.
///
/// Slots are only written on the server. A page is not hydrated, only its islands are.
///
/// ```
/// # extern crate fundamental_web;
/// use fundamental_web::prelude::*;
/// use fundamental_web::slot;
///
/// # fn layout() -> impl IntoView {
/// slot("app::teams::layout", "/teams/[team]", view! { <main>"content"</main> })
/// # }
/// ```
#[must_use]
#[instrument(level = "debug", skip(children))]
pub fn slot<V>(identity: &str, prefix: &str, children: V) -> impl RenderHtml + use<V>
where
    V: RenderHtml,
{
    let key = slot_key(identity, prefix);
    (
        Comment(format!("{SLOT_OPENING}{key}")),
        children,
        Comment(format!("{SLOT_CLOSING}{key}")),
    )
}

/// The opaque key of the slot `identity` at `prefix`, with each capture replaced by the value
/// this request captured for it.
fn slot_key(identity: &str, prefix: &str) -> String {
    let page = use_context::<PageContext>();
    let concrete: Vec<&str> = prefix
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            let name = segment
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
                .map(|name| name.trim_start_matches("..."))
                .or_else(|| {
                    let name = segment.strip_prefix('{')?.strip_suffix('}')?;
                    Some(name.trim_start_matches('*'))
                });
            let Some(name) = name else {
                return segment;
            };
            page.as_ref()
                .and_then(|page| page.param(name))
                .unwrap_or_else(|| {
                    warn!(
                        identity,
                        prefix,
                        capture = name,
                        "no value was captured for a slot's prefix; its key keeps the segment as written"
                    );
                    segment
                })
        })
        .collect();
    let mut hasher = DefaultHasher::new();
    (identity, concrete).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// An HTML comment, written verbatim as `<!--text-->`; `text` must hold no `--`.
struct Comment(String);

impl Render for Comment {
    type State = ();

    fn build(self) -> Self::State {}

    fn rebuild(self, _state: &mut Self::State) {}
}

no_attrs!(Comment);

impl RenderHtml for Comment {
    type AsyncOutput = Self;
    type Owned = Self;

    const MIN_LENGTH: usize = "<!---->".len();

    fn dry_resolve(&mut self) {}

    async fn resolve(self) -> Self::AsyncOutput {
        self
    }

    fn to_html_with_buf(
        self,
        buf: &mut String,
        _position: &mut Position,
        _escape: bool,
        _mark_branches: bool,
        _extra_attrs: Vec<AnyAttribute>,
    ) {
        buf.push_str("<!--");
        buf.push_str(&self.0);
        buf.push_str("-->");
    }

    fn hydrate<const FROM_SERVER: bool>(
        self,
        _cursor: &Cursor,
        _position: &PositionState,
    ) -> Self::State {
    }

    fn into_owned(self) -> Self::Owned {
        self
    }
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;
    use crate::{render_page, render_page_stream};
    use fundamental_server::HttpContext;
    use futures::StreamExt;
    use tokio::task::yield_now;
    use tracing_test::traced_test;

    const NO_VALUE: &str = "no value was captured for a slot's prefix";

    fn at(team: &str) -> HttpContext<()> {
        let params = [("team".to_owned(), team.to_owned())].into_iter().collect();
        HttpContext::new((), "req-1")
            .with_params(params)
            .with_query("tab=1")
    }

    fn comments(html: &str) -> Vec<&str> {
        html.split("<!--")
            .skip(1)
            .filter_map(|rest| rest.split_once("-->").map(|(inner, _)| inner))
            .filter(|inner| inner.contains(SLOT_OPENING))
            .collect()
    }

    fn rendered(ctx: &HttpContext<()>, identity: &'static str, prefix: &'static str) -> String {
        render_page(ctx, || {
            slot(identity, prefix, view! { <main><p>"content"</p></main> })
        })
        .body()
        .to_owned()
    }

    #[test]
    fn content_is_wrapped_in_two_comments_and_no_element() {
        let html = rendered(&at("acme"), "layout", "/teams/[team]");
        let marks = comments(&html);
        assert_eq!(marks.len(), 2, "{html}");
        let key = marks[0]
            .strip_prefix(SLOT_OPENING)
            .expect("opening comment");
        assert_eq!(marks[1], format!("{SLOT_CLOSING}{key}"));
        assert_eq!(
            html,
            format!(
                "<!--{SLOT_OPENING}{key}--><main><p>content</p></main><!--{SLOT_CLOSING}{key}-->"
            )
        );
    }

    #[test]
    fn a_key_follows_identity_and_the_captured_segment_only() {
        let acme = rendered(&at("acme"), "layout", "/teams/[team]");
        assert_eq!(acme, rendered(&at("acme"), "layout", "/teams/[team]"));
        assert_ne!(acme, rendered(&at("zen"), "layout", "/teams/[team]"));
        assert_ne!(acme, rendered(&at("acme"), "other", "/teams/[team]"));
        assert_ne!(acme, rendered(&at("acme"), "layout", "/teams"));
    }

    fn catching(rest: &str) -> HttpContext<()> {
        let params = [("rest".to_owned(), rest.to_owned())].into_iter().collect();
        HttpContext::new((), "req-1").with_params(params)
    }

    #[test]
    fn a_page_files_catch_all_follows_what_it_captured() {
        let setup = rendered(&catching("guide/setup"), "layout", "/docs/[...rest]");
        assert_ne!(
            setup,
            rendered(&catching("guide/deploy"), "layout", "/docs/[...rest]")
        );
        assert_eq!(
            setup,
            rendered(&catching("guide/setup"), "layout", "/docs/{*rest}")
        );
    }

    #[traced_test]
    #[test]
    fn a_capture_the_request_lacks_is_kept_as_written_and_logged() {
        let acme = rendered(&at("acme"), "layout", "/teams/[team]/[section]");
        assert!(logs_contain(NO_VALUE));
        assert!(logs_contain("capture=\"section\""));
        assert!(!logs_contain("acme"), "a captured value was logged");
        assert_ne!(
            acme,
            rendered(&at("zen"), "layout", "/teams/[team]/[section]"),
            "the captures it does hold still count"
        );
    }

    #[traced_test]
    #[test]
    fn without_a_page_context_a_capture_is_kept_as_written_and_logged() {
        let html = |prefix| slot("layout", prefix, view! { <p>"content"</p> }).to_html();
        let unfilled = html("/teams/[team]");
        assert!(logs_contain(NO_VALUE));
        assert!(logs_contain("capture=\"team\""));
        assert_eq!(unfilled, html("/teams/[team]"));
        assert_ne!(unfilled, html("/teams"));
    }

    #[test]
    fn the_query_string_never_changes_a_key() {
        let plain = rendered(&at("acme"), "layout", "/teams/[team]");
        let queried = rendered(
            &at("acme").with_query("page=2&sort=name"),
            "layout",
            "/teams/[team]",
        );
        assert_eq!(plain, queried);
    }

    #[test]
    fn a_key_holds_no_path_or_segment_in_the_clear() {
        let html = rendered(&at("acme"), "src/pages/teams/layout.rs", "/teams/[team]");
        for clear in ["acme", "teams", "src/", "layout.rs"] {
            assert!(!html.contains(clear), "{clear} leaked: {html}");
        }
    }

    #[test]
    fn a_captured_segment_cannot_break_out_of_the_comment() {
        for hostile in ["-->", "<script>alert(1)</script>", "é世界"] {
            let html = rendered(&at(hostile), "layout", "/teams/[team]");
            assert_eq!(comments(&html).len(), 2, "{hostile}: {html}");
            assert_eq!(html.matches("<!--").count(), 2, "{hostile}: {html}");
            assert_eq!(html.matches("-->").count(), 2, "{hostile}: {html}");
            assert!(!html.contains("<script"), "{hostile}: {html}");
        }
    }

    #[test]
    fn slots_nest() {
        let html = render_page(&at("acme"), || {
            slot(
                "outer",
                "/",
                slot("inner", "/teams/[team]", view! { <p>"page"</p> }),
            )
        })
        .body()
        .to_owned();
        let marks = comments(&html);
        assert_eq!(marks.len(), 4, "{html}");
        assert!(marks[0].starts_with(SLOT_OPENING) && marks[1].starts_with(SLOT_OPENING));
        assert!(marks[2].starts_with(SLOT_CLOSING) && marks[3].starts_with(SLOT_CLOSING));
        let (open, close) = (SLOT_OPENING.len(), SLOT_CLOSING.len());
        assert_eq!(&marks[0][open..], &marks[3][close..]);
        assert_eq!(&marks[1][open..], &marks[2][close..]);
        assert!(html.contains("<p>page</p>"), "{html}");
    }

    #[island]
    fn Counter(start: i32) -> impl IntoView {
        view! { <button>{start}</button> }
    }

    #[test]
    fn an_island_inside_a_slot_renders_as_before() {
        let bare = render_page(&at("acme"), || view! { <Counter start=5 /> })
            .body()
            .to_owned();
        let wrapped = render_page(&at("acme"), || {
            slot("layout", "/", view! { <Counter start=5 /> })
        })
        .body()
        .to_owned();
        let inner = wrapped
            .strip_prefix("<!--")
            .and_then(|rest| rest.strip_prefix(SLOT_OPENING))
            .and_then(|rest| rest.split_once("-->"))
            .and_then(|(_, rest)| rest.rsplit_once(&format!("<!--{SLOT_CLOSING}")))
            .map(|(inner, _)| inner);
        assert_eq!(inner, Some(bare.as_str()));
    }

    fn island_and_resource() -> impl IntoView {
        view! {
            <Counter start=5 />
            <Suspense fallback=|| view! { <p>"Pending"</p> }>
                {move || Suspend::new(async move {
                    yield_now().await;
                    view! { <p>"Resolved"</p> }
                })}
            </Suspense>
        }
    }

    /// `html` with the script nonce, which is drawn afresh for every render, blanked.
    fn without_nonce(html: &str) -> String {
        let nonce = html
            .split_once("nonce=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(nonce, _)| nonce)
            .expect("a streamed script carries a nonce");
        html.replace(nonce, "")
    }

    async fn streamed<V>(view: fn() -> V) -> String
    where
        V: IntoView + 'static,
    {
        render_page_stream(&at("acme"), view, |_, body| body.to_owned())
            .await
            .expect("the page renders")
            .into_stream()
            .map(|chunk| String::from_utf8(chunk.expect("chunk").to_vec()).expect("UTF-8"))
            .collect::<String>()
            .await
    }

    #[tokio::test]
    async fn an_island_and_a_suspended_resource_in_a_slot_stream_as_before() {
        let bare = streamed(island_and_resource).await;
        let wrapped = streamed(|| slot("layout", "/", island_and_resource()).into_any()).await;

        let marks = comments(&wrapped);
        assert_eq!(marks.len(), 2, "{wrapped}");
        let unmarked = marks.iter().fold(wrapped.clone(), |html, mark| {
            html.replacen(&format!("<!--{mark}-->"), "", 1)
        });
        assert_eq!(without_nonce(&unmarked), without_nonce(&bare));
        let fallback = bare.find("Pending").expect("the fallback is sent");
        let resolved = bare.find("Resolved").expect("the resource arrives");
        assert!(fallback < resolved, "{bare}");
    }
}
