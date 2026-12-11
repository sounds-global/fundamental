//! The page at `/ready`: a form page whose field asks for focus with `autofocus`, below its
//! heading.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/ready`.
pub fn page() -> impl IntoView {
    expect_context::<PageContext>().set_title("Ready");
    view! {
        <h1>"Ready"</h1>
        <a id="before-the-field" href="/second">"A link before the field"</a>
        <label>"Name" <input id="name" name="name" autofocus /></label>
    }
}
