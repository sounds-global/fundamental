//! The error page: what a request the server failed is shown, under the root layout.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The error page: headed "Something went wrong", except for a refused form (a `400`), which it
/// shows again, as a page that re-renders its form with the error does: the error's code in
/// `.problem`, and the form `#retry` whose field `#retry-text` the server filled in.
pub fn page() -> impl IntoView {
    let refused = expect_context::<PageContext>()
        .shown_error()
        .filter(|shown| shown.status() == 400);
    match refused {
        Some(shown) => view! {
            <h1>"Fix the form"</h1>
            <p class="problem">{shown.code().to_string()}</p>
            <form id="retry" method="post" action="/post/errors">
                <input id="retry-text" type="text" name="text" value="what the server rendered" />
                <button id="retry-go" type="submit">"Send again"</button>
            </form>
        }
        .into_any(),
        None => view! { <h1>"Something went wrong"</h1> }.into_any(),
    }
}
