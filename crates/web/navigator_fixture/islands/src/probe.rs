//! A probe island, which says in the console what it runs.

use fundamental::web::prelude::*;

use crate::run_probe::run_probe;

/// A probe: runs a clean-up, an effect and a query, each said in the console under `name`.
#[island]
pub fn Probe(name: String) -> impl IntoView {
    run_probe(&name);
    view! { <p class="probe">{name}</p> }
}
