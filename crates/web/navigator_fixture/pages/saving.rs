//! The saving page, at `/saving`: the controls and one probe, so a write made here is seen by
//! the islands still on the page and by none that left it.

use fundamental::web::prelude::*;

use crate::{Controls, Probe};

/// The page at `/saving`: the controls, a link (`#written`) to `/written`, which shows what
/// the controls' "Save" wrote, and the probe `arrived`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"Saving"</h1>
        <Controls />
        <a id="written" href="/written">"Written"</a>
        <Probe name="arrived".to_owned() />
    }
}
