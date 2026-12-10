//! A probe island with children, which may hold islands of their own.

use fundamental::web::prelude::*;

use crate::run_probe::run_probe;

/// A probe, as [`Probe`](crate::Probe), around `children`.
#[island]
pub fn ProbeFrame(name: String, children: Children) -> impl IntoView {
    run_probe(&name);
    view! {
        <div class="probe-frame">
            <p class="probe">{name}</p>
            {children()}
        </div>
    }
}
