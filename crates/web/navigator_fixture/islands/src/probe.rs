//! A probe island, which says in the console what it runs.

use fundamental::web::prelude::*;

use crate::watched::watched;

/// A probe: runs a clean-up, an effect and a query, each said in the console under `name`.
#[island]
pub fn Probe(name: String) -> impl IntoView {
    watched(&name);
    view! { <p class="probe">{name}</p> }
}
