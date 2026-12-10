//! A probe island with children, which may hold islands of their own.

use fundamental::web::prelude::*;

use crate::watched::watched;

/// A probe, as [`Probe`](crate::Probe), around `children`.
#[island]
pub fn ProbeFrame(name: String, children: Children) -> impl IntoView {
    watched(&name);
    view! {
        <div class="probe-frame">
            <p class="probe">{name}</p>
            {children()}
        </div>
    }
}
