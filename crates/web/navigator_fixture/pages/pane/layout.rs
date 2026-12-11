//! A nested layout under `/pane`: a fixed shell, as an app lays it out, in which a sidebar of
//! its own and the content pane each scroll, and the window does not.

use fundamental::web::prelude::*;

/// How many links the pane's sidebar holds: more than it shows at once.
const CHAPTERS: usize = 40;

/// The sidebar beside the content pane, with the page as `children`.
pub fn layout(children: impl IntoView + 'static) -> impl IntoView {
    view! {
        <div class="pane-shell">
            <nav class="pane-sidebar" aria-label="Chapters">
                {(1..=CHAPTERS)
                    .map(|chapter| {
                        let href = if chapter % 2 == 1 { "/pane/one" } else { "/pane/two" };
                        view! { <a href=href>{format!("Chapter {chapter}")}</a> }
                    })
                    .collect_view()}
            </nav>
            <section class="pane">{children}</section>
        </div>
    }
}
