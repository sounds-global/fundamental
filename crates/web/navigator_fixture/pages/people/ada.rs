//! A person's detail, at `/people/ada`.

use fundamental::web::prelude::*;

/// The page at `/people/ada`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"Ada Lovelace"</h1>
        <p>"Wrote the first program."</p>
    }
}
