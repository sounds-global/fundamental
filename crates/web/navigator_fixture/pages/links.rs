//! The page at `/links`: a link for each kind of click the navigator leaves to the browser, and
//! links to answers that end in a full page load.

use fundamental::web::prelude::*;

/// The page at `/links`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"Links"</h1>
        <ul>
            <li><a id="same-app" href="/second?from=links">"A plain link"</a></li>
            <li><a id="foreign" href="http://foreign.invalid/">"Another origin"</a></li>
            <li><a id="mail" href="mailto:someone@example.com">"Another scheme"</a></li>
            <li><a id="blank" href="/second?left=blank" target="_blank">"Another target"</a></li>
            <li><a id="download" href="/second?left=download" download="second">"A download"</a></li>
            <li><a id="external" href="/second?left=external" rel="external">"An external link"</a></li>
            <li><a id="plain" href="/plain">"An answer that is no navigation render"</a></li>
            <li><a id="apart" href="/apart">"A page that shares no slot"</a></li>
            <li><a id="inert" href="/inert">"A page with an inline script"</a></li>
            <li><a id="ready" href="/ready">"A page with a field that asks for focus"</a></li>
            <li><a id="untitled" href="/untitled">"A page without a heading"</a></li>
            <li><a id="closed" href="/closed">"A page whose field asks for focus but is disabled"</a></li>
            <li><a id="lowered" href="/lowered">"A page whose heading is below the window"</a></li>
        </ul>
    }
}
