//! The first page's island.

use fundamental::web::prelude::*;

/// The first page's island: a counter in the content.
#[island]
pub(crate) fn PageCounter() -> impl IntoView {
    let (count, set_count) = signal(0);
    view! {
        <button on:click=move |_| set_count.update(|count| *count += 1)>
            "Page clicks: " {count}
        </button>
    }
}
