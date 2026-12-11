//! A layout under a captured segment, `/teams/[team]`: the team's own header and its links.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The team's header above the team's page, which is `children`.
pub fn layout(children: impl IntoView + 'static) -> impl IntoView {
    let team = expect_context::<PageContext>()
        .param("team")
        .unwrap_or_default()
        .to_owned();
    view! {
        <div class="team">
            <header class="team-header">{format!("Team {team}")}</header>
            <a href="/teams/acme">"Acme"</a>
            <a href="/teams/zen">"Zen"</a>
            {children}
        </div>
    }
}
