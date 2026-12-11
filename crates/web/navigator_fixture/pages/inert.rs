//! The page at `/inert`: an inline script that would set `window.__ran`. The page's content
//! security policy refuses it on a page load, and the navigator never runs it.

use fundamental::web::prelude::*;

/// The page at `/inert`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"Inert"</h1>
        <script>"window.__ran = true;"</script>
    }
}
