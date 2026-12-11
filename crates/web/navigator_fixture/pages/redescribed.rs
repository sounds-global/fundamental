//! The page at `/redescribed`, titled "Redescribed": the head values of `/described`, each
//! changed, one of each list gone and one new, and markup in its description and its
//! structured data that must stay text; the same stylesheet and one of its own, which the
//! head never takes from a navigation, and a link back.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;
use serde_json::json;

use crate::MARKUP;

/// The page at `/redescribed`.
pub fn page() -> impl IntoView {
    let ctx = expect_context::<PageContext>();
    ctx.set_title("Redescribed");
    ctx.set_description(MARKUP);
    ctx.set_canonical("https://example.test/redescribed");
    ctx.add_link("stylesheet", "/heads.css");
    ctx.add_link("stylesheet", "/redescribed.css");
    ctx.add_alternate("nl", "https://example.test/nl/redescribed");
    ctx.add_alternate("de", "https://example.test/de/redescribed");
    ctx.add_meta_property("og:title", "Redescribed");
    ctx.add_meta_property("og:image", "https://example.test/redescribed.png");
    ctx.add_structured_data(&json!({ "@type": "WebPage", "name": MARKUP }));
    view! {
        <h1>"Redescribed"</h1>
        <a id="described" href="/described">"The page described first"</a>
    }
}
