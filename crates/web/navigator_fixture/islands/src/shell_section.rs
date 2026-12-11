//! The shell's island whose props name the section the page belongs to.

use fundamental::web::prelude::*;

use crate::run_probe::run_probe;

/// A counter in the shell that names the page's `section`, so its props change when the person
/// enters another section. It runs what a probe runs under the section's name: a clean-up, an
/// effect and a query, each said in the console.
#[island]
pub fn ShellSection(section: String) -> impl IntoView {
    run_probe(&section);
    let (count, set_count) = signal(0);
    view! {
        <button class="section-clicks" on:click=move |_| set_count.update(|count| *count += 1)>
            {section} " clicks: " {count}
        </button>
    }
}
