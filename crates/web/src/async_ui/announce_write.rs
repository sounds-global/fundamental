//! [`announce_write`]: telling the navigator that a write went through.

/// Tells the navigator that a write went through, so it drops every page it fetched ahead and the
/// next page a person opens shows what was written.
///
/// It sends the `fundamental:write` event on the document. Nothing listens where the navigator
/// is not running, and with nothing fetched ahead the navigator does nothing. On the server the
/// call does nothing.
pub(crate) fn announce_write() {
    #[cfg(feature = "hydrate")]
    browser::announce();
}

#[cfg(feature = "hydrate")]
mod browser {
    use web_sys::{CustomEvent, console, window};

    /// The event the navigator listens for.
    const WRITE: &str = "fundamental:write";

    pub(super) fn announce() {
        let Some(document) = window().and_then(|window| window.document()) else {
            console::error_1(
                &"fundamental: a write went through, but no document was found to announce it on"
                    .into(),
            );
            return;
        };
        let sent = CustomEvent::new(WRITE).and_then(|event| document.dispatch_event(&event));
        if let Err(error) = sent {
            console::error_2(
                &"fundamental: a write could not be announced".into(),
                &error,
            );
        }
    }
}
