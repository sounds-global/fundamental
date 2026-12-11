//! The page at `/closed`, titled "Closed": its `autofocus` field is disabled, so it cannot take
//! focus.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/closed`.
pub fn page() -> impl IntoView {
    expect_context::<PageContext>().set_title("Closed");
    view! {
        <h1>"Closed"</h1>
        <label>"Name" <input id="name" name="name" autofocus disabled /></label>
    }
}
