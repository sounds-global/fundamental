//! A team's page, at `/teams/{team}`.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/teams/{team}`.
pub fn page() -> impl IntoView {
    let team = expect_context::<PageContext>()
        .param("team")
        .unwrap_or_default()
        .to_owned();
    view! {
        <h1>{format!("The work of {team}")}</h1>
    }
}
