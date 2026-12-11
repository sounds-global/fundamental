//! [`navigate`]: moving to another page from an island's code.

use crate::HistoryEntry;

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
/// The example is not run by the doctests: with the `hydrate` feature the call needs a browser
/// window, which a host test run does not have.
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
    use web_sys::{CustomEvent, CustomEventInit, Document, Location, Url, console, window};

    use crate::HistoryEntry;

    /// The event the navigator listens for; it cancels it when it takes the address.
    const REQUEST: &str = "fundamental:navigate";

    /// Reports in the console that the call went wrong at `what`, with the browser's `error`.
    fn report(what: &str, error: &JsValue) {
        console::error_2(&format!("fundamental: navigate {what}").into(), error);
    }

    /// Reports in the console that the call refused an address, and why.
    fn refuse(reason: &str) {
        console::error_1(&format!("fundamental: navigate refused {reason}").into());
    }

    /// Loads `href` as a whole page, adding a history entry or replacing the current one.
    fn load_whole(location: &Location, href: &str, entry: HistoryEntry) {
        let loaded = match entry {
            HistoryEntry::Push => location.assign(href),
            HistoryEntry::Replace => location.replace(href),
        };
        if let Err(error) = loaded {
            report(&format!("could not load {href}"), &error);
        }
    }

    /// Sets `key` on `detail`, reporting a refusal of the browser.
    fn set(detail: &Object, key: &str, value: &JsValue) {
        if let Err(error) = Reflect::set(detail, &key.into(), value) {
            report(&format!("could not set {key} on its request"), &error);
        }
    }

    pub(super) fn navigate(address: &str, entry: HistoryEntry) {
        let Some(window) = window() else {
            console::error_1(
                &"fundamental: navigate found no window to move; the call was dropped".into(),
            );
            return;
        };
        let location = window.location();
        let base = match location.href() {
            Ok(base) => base,
            Err(error) => {
                report("could not read the page's address", &error);
                return;
            }
        };
        let Ok(url) = Url::new_with_base(address, &base) else {
            refuse(&format!("an address that cannot be read: {address}"));
            return;
        };
        let scheme = url.protocol();
        if scheme != "http:" && scheme != "https:" {
            refuse(&format!("the {scheme} address {address}"));
            return;
        }
        let href = url.href();
        let same_origin = match location.origin() {
            Ok(origin) => origin == url.origin(),
            Err(error) => {
                report("could not read the page's origin", &error);
                false
            }
        };
        if !same_origin {
            load_whole(&location, &href, entry);
            return;
        }
        let Some(document) = window.document() else {
            console::error_1(
                &"fundamental: navigate found no document; loading the page whole".into(),
            );
            load_whole(&location, &href, entry);
            return;
        };
        if !navigator_takes(&document, &href, entry) {
            load_whole(&location, &href, entry);
        }
    }

    /// Asks the navigator to show `href`; whether it took the address (it cancelled the event).
    fn navigator_takes(document: &Document, href: &str, entry: HistoryEntry) -> bool {
        let detail = Object::new();
        set(&detail, "href", &JsValue::from_str(href));
        set(
            &detail,
            "replace",
            &JsValue::from_bool(entry == HistoryEntry::Replace),
        );
        let init = CustomEventInit::new();
        init.set_cancelable(true);
        init.set_detail(&detail);
        let event = match CustomEvent::new_with_event_init_dict(REQUEST, &init) {
            Ok(event) => event,
            Err(error) => {
                report("could not build its request to the navigator", &error);
                return false;
            }
        };
        match document.dispatch_event(&event) {
            Ok(not_cancelled) => !not_cancelled,
            Err(error) => {
                report("could not send its request to the navigator", &error);
                false
            }
        }
    }
}
