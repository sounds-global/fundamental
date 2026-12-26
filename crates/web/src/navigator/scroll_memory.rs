use std::cell::RefCell;
use std::collections::HashMap;

use js_sys::decode_uri_component;
use tracing::debug;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, Window};

use super::navigation_error::told;

/// What the session storage key of an entry's kept scroll position starts with; the entry's
/// name follows.
const KEPT: &str = "fundamental:scroll:";

/// Where the reader had scrolled to in each history entry, so that going back or forward
/// puts them where they were.
///
/// The browser's own restoring is turned off by the navigator: it would scroll the page on
/// screen before the entry's page is fetched and put in.
pub(crate) struct ScrollMemory {
    window: Window,
    /// The position of each entry left in this page load, by the bits of the entry's name.
    positions: RefCell<HashMap<u64, (f64, f64)>>,
}

impl ScrollMemory {
    /// A memory of `window`'s scrolling, with nothing remembered.
    pub(crate) fn new(window: Window) -> Self {
        Self {
            window,
            positions: RefCell::new(HashMap::new()),
        }
    }

    /// Where the window is scrolled to now.
    pub(crate) fn position(&self) -> (f64, f64) {
        (
            self.window.scroll_x().unwrap_or_default(),
            self.window.scroll_y().unwrap_or_default(),
        )
    }

    /// Remembers where the window is scrolled to as the position of `entry`.
    pub(crate) fn remember(&self, entry: f64) {
        let position = self.position();
        debug!(entry, ?position, "a history entry's scroll is remembered");
        self.positions
            .borrow_mut()
            .insert(entry.to_bits(), position);
    }

    /// Scrolls to where `entry` was left, and says whether it was remembered.
    pub(crate) fn restore(&self, entry: f64) -> bool {
        let position = self.positions.borrow().get(&entry.to_bits()).copied();
        if let Some((x, y)) = position {
            self.window.scroll_to_with_x_and_y(x, y);
        }
        position.is_some()
    }

    /// Scrolls to the top of the page.
    pub(crate) fn to_top(&self) {
        self.window.scroll_to_with_x_and_y(0.0, 0.0);
    }

    /// Scrolls to the place `hash` names in `document` (an element's `id`, or an anchor's
    /// `name`), and answers the element, or `None` when the hash is empty or names nothing.
    pub(crate) fn to_place(document: &Document, hash: &str) -> Option<Element> {
        let name = hash.strip_prefix('#').filter(|name| !name.is_empty())?;
        let name = decode_uri_component(name).map_or_else(|_| name.to_owned(), String::from);
        let place = document.get_element_by_id(&name).or_else(|| {
            let named = document.get_elements_by_name(&name);
            named.item(0).and_then(|node| node.dyn_into().ok())
        })?;
        place.scroll_into_view();
        Some(place)
    }

    /// Keeps where the window is scrolled to as the position of `entry` past this document,
    /// which is about to be left: in the tab's session storage, since a history entry's state
    /// can no longer be written while its document is going away.
    pub(crate) fn keep(&self, entry: f64) {
        let (x, y) = self.position();
        let kept = self
            .window
            .session_storage()
            .and_then(|storage| match storage {
                Some(storage) => storage.set_item(&kept_as(entry), &format!("{x} {y}")),
                None => Ok(()),
            });
        if let Err(error) = kept {
            debug!(entry, error = %told(&error), "a history entry's scroll was not kept for its next load");
        }
    }

    /// Scrolls to the position [`keep`](Self::keep) left for `entry`, when it left one: the
    /// reader reloaded the page, or came back to it from another document.
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn restore_kept(&self, entry: f64) {
        let Ok(Some(storage)) = self.window.session_storage() else {
            return;
        };
        let key = kept_as(entry);
        let Ok(Some(kept)) = storage.get_item(&key) else {
            return;
        };
        if let Err(error) = storage.remove_item(&key) {
            debug!(entry, error = %told(&error), "a kept scroll was not cleared");
        }
        let position = kept
            .split_once(' ')
            .and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)));
        if let Some((x, y)) = position {
            debug!(entry, x, y, "the scroll a page load left is put back");
            self.window.scroll_to_with_x_and_y(x, y);
        }
    }
}

/// The session storage key the position of `entry` is kept under.
fn kept_as(entry: f64) -> String {
    format!("{KEPT}{entry}")
}
