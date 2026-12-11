//! The saving page, at `/saving`: the controls and one probe, so a write made here is seen by
//! the islands still on the page and by none that left it.

use fundamental::web::prelude::*;

use crate::{Controls, Probe};

/// The page at `/saving`: the controls, and the probe `arrived`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"Saving"</h1>
        <Controls />
        <Probe name="arrived".to_owned() />
    }
}
