//! The disposal page, at `/disposal`: probe islands in a part of the page that a test
//! disposes, and controls and a probe outside it.

use fundamental::web::prelude::*;

use crate::{Controls, Probe, ProbeFrame};

/// The page at `/disposal`.
///
/// `#part` holds the probe `outer`, with the probe `inner` in its children; `#empty` holds no
/// island; the controls sit outside both, before them, and the probe `after` after them, so the
/// walk reaches it once it has left `outer`'s children.
pub fn page() -> impl IntoView {
    view! {
        <h1>"Disposal"</h1>
        <Controls />
        <section id="part">
            <ProbeFrame name="outer".to_owned()>
                <Probe name="inner".to_owned() />
            </ProbeFrame>
        </section>
        <section id="empty">
            <p>"No island here."</p>
        </section>
        <Probe name="after".to_owned() />
    }
}
