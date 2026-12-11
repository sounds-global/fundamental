//! A nested layout under `/people`: the list of people beside the detail of the one open.

use fundamental::web::prelude::*;

/// The list beside the detail, with the person's page as `children`.
pub fn layout(children: impl IntoView + 'static) -> impl IntoView {
    view! {
        <div class="people">
            <ul class="list">
                <li><a href="/people/ada">"Ada"</a></li>
                <li><a href="/people/grace">"Grace"</a></li>
            </ul>
            <section class="detail">{children}</section>
        </div>
    }
}
