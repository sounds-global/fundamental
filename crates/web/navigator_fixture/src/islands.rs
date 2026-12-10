//! The fixture's islands. They live here, not in `pages/`, as an app's do.

use fundamental::web::prelude::*;

/// The shell's island: a counter in the sidebar.
#[island]
pub fn ShellCounter() -> impl IntoView {
    let (count, set_count) = signal(0);
    view! {
        <button on:click=move |_| set_count.update(|count| *count += 1)>
            "Shell clicks: " {count}
        </button>
    }
}

/// The first page's island: a counter in the content.
#[island]
pub fn PageCounter() -> impl IntoView {
    let (count, set_count) = signal(0);
    view! {
        <button on:click=move |_| set_count.update(|count| *count += 1)>
            "Page clicks: " {count}
        </button>
    }
}

/// The name of each island and the component id the server writes for it, which the
/// island bootstrap asks the bundle for.
pub(crate) fn components() -> Vec<(&'static str, String)> {
    vec![
        ("ShellCounter", component(view! { <ShellCounter /> })),
        ("PageCounter", component(view! { <PageCounter /> })),
    ]
}

/// The `data-component` an island's server render carries.
fn component(island: impl RenderHtml) -> String {
    let html = Owner::new().with(|| island.to_html());
    html.split_once("data-component=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(id, _)| id.to_owned())
        .unwrap_or_else(|| panic!("an island renders a component id: {html}"))
}
