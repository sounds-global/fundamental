//! A person's detail, at `/people/grace`.

use fundamental::web::prelude::*;

/// The page at `/people/grace`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"Grace Hopper"</h1>
        <p>"Wrote the first compiler."</p>
    }
}
