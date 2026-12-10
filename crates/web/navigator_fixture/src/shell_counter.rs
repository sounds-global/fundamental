//! The shell's island.

use fundamental::web::prelude::*;

/// The shell's island: a counter in the sidebar.
#[island]
pub(crate) fn ShellCounter() -> impl IntoView {
    let (count, set_count) = signal(0);
    view! {
        <button on:click=move |_| set_count.update(|count| *count += 1)>
            "Shell clicks: " {count}
        </button>
    }
}
