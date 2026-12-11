//! [`navigate`]: moving to another page from an island's code.

/// What a call to [`navigate`] does to the browser's history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryEntry {
    /// Adds an entry for the new page, as following a link does.
    Push,
    /// Puts the new page in the current entry: the history keeps its length.
    Replace,
}

/// Takes the person to `address` from an island's code (after a mutation, from a keyboard
/// shortcut, from a list of commands), as following a link to it does.
///
/// An address of the app is shown by the navigator without a document request: the shell stays
/// mounted and only the content changes. An address on another origin is handed to the browser
/// as a normal navigation and is never fetched by the navigator, so an address built from what
/// a person typed cannot be fetched into the app's shell. Where the navigator is not running
/// (no script, or it did not load), the address is loaded as a whole page.
///
/// Only `http` and `https` addresses are followed, relative ones against the page on screen. Any
/// other scheme (`javascript:`, `data:`) is refused, reported in the browser console, and
/// nothing is run. On the server, where there is no page to move, the call does nothing.
///
/// ```no_run
/// use fundamental_web::{HistoryEntry, navigate};
///
/// // In an island's handler, after a save: show the saved record, leaving the form behind
/// // in the history.
/// navigate("/records/42", HistoryEntry::Replace);
/// ```
pub fn navigate(address: &str, entry: HistoryEntry) {
    #[cfg(feature = "hydrate")]
    browser::navigate(address, entry);
    #[cfg(not(feature = "hydrate"))]
    let _ = (address, entry);
}

#[cfg(feature = "hydrate")]
mod browser {
    use js_sys::{Object, Reflect};
    use wasm_bindgen::JsValue;
    use web_sys::{CustomEvent, CustomEventInit, Url, console, window};

    use super::HistoryEntry;

    /// The event the navigator listens for; it cancels it when it takes the address.
    const REQUEST: &str = "fundamental:navigate";

    pub(super) fn navigate(address: &str, entry: HistoryEntry) {
        let Some(window) = window() else { return };
        let location = window.location();
        let Ok(base) = location.href() else { return };
        let Ok(url) = Url::new_with_base(address, &base) else {
            console::error_1(
                &format!("fundamental: navigate refused an address that cannot be read: {address}")
                    .into(),
            );
            return;
        };
        let scheme = url.protocol();
        if scheme != "http:" && scheme != "https:" {
            console::error_1(
                &format!("fundamental: navigate refused the {scheme} address {address}").into(),
            );
            return;
        }
        let href = url.href();
        let load_whole = || {
            let _ = match entry {
                HistoryEntry::Push => location.assign(&href),
                HistoryEntry::Replace => location.replace(&href),
            };
        };
        if location.origin().ok().as_deref() != Some(url.origin().as_str()) {
            load_whole();
            return;
        }
        let Some(document) = window.document() else {
            load_whole();
            return;
        };
        let detail = Object::new();
        let _ = Reflect::set(&detail, &"href".into(), &JsValue::from_str(&href));
        let _ = Reflect::set(
            &detail,
            &"replace".into(),
            &JsValue::from_bool(entry == HistoryEntry::Replace),
        );
        let init = CustomEventInit::new();
        init.set_cancelable(true);
        init.set_detail(&detail);
        let taken = CustomEvent::new_with_event_init_dict(REQUEST, &init)
            .ok()
            .is_some_and(|event| document.dispatch_event(&event) == Ok(false));
        if !taken {
            load_whole();
        }
    }
}
