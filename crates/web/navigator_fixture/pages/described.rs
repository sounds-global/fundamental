//! The page at `/described`, titled "Described": a value of every kind the head follows (a
//! description, a canonical link, alternate links, social tags and structured data), beside a
//! stylesheet it shares with `/redescribed`, and a link there.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;
use serde_json::json;

/// The page at `/described`.
pub fn page() -> impl IntoView {
    let ctx = expect_context::<PageContext>();
    ctx.set_title("Described");
    ctx.set_description("Every value of the head.");
    ctx.set_canonical("https://example.test/described");
    ctx.add_link("stylesheet", "/heads.css");
    ctx.add_alternate("nl", "https://example.test/nl/described");
    ctx.add_alternate("x-default", "https://example.test/described");
    ctx.add_meta_property("og:title", "Described");
    ctx.add_meta_property("og:locale:alternate", "nl_NL");
    ctx.add_meta("twitter:card", "summary");
    ctx.add_structured_data(&json!({ "@type": "WebPage", "name": "Described" }));
    view! {
        <h1>"Described"</h1>
        <a id="redescribed" href="/redescribed">"The page described otherwise"</a>
    }
}
