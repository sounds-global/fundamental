use std::cell::{Cell, RefCell};
use std::rc::Rc;

use js_sys::{Date, Promise, Reflect};
use tracing::debug;
use wasm_bindgen::prelude::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::Window;

use super::fetched_page::FetchedPage;
use super::navigation_error::told;
use super::prefetched::Prefetched;

/// How long a pointer has to rest on a link before its page is fetched, in milliseconds: long
/// enough that a pointer crossing a list of links fetches none of them.
const REST_MS: i32 = 80;

/// Fetches a page when the reader shows they are about to ask for it, so the click that
/// follows finds it fetched: a pointer resting on its link, a finger touching it, or the
/// keyboard's focus arriving on it.
///
/// One page is held at a time, the latest, and only while it is fresh. Nothing is fetched
/// ahead for a reader who asked the browser to save data.
pub(crate) struct IntentPrefetch {
    window: Window,
    /// The page fetched ahead, until a click takes it or a later intent replaces it.
    held: Rc<RefCell<Option<Prefetched<Promise>>>>,
    /// The timer of a pointer resting on a link.
    resting: Cell<Option<i32>>,
}

impl IntentPrefetch {
    /// A prefetch for `window`, holding nothing.
    pub(crate) fn new(window: Window) -> Self {
        Self {
            window,
            held: Rc::new(RefCell::new(None)),
            resting: Cell::new(None),
        }
    }

    /// Fetches `url`, whose path and query are `page`, now.
    pub(crate) fn warm(&self, url: &str, page: &str) {
        warm(&self.window, &self.held, url, page);
    }

    /// Fetches `url`, whose path and query are `page`, once the pointer has rested, unless
    /// [`moved_off`](Self::moved_off) comes first.
    pub(crate) fn rest_on(&self, url: &str, page: &str) {
        self.moved_off();
        let (window, held) = (self.window.clone(), Rc::clone(&self.held));
        let (url, page) = (url.to_owned(), page.to_owned());
        let rested = Closure::once_into_js(move || warm(&window, &held, &url, &page));
        let timed = self
            .window
            .set_timeout_with_callback_and_timeout_and_arguments_0(rested.unchecked_ref(), REST_MS);
        match timed {
            Ok(timer) => self.resting.set(Some(timer)),
            Err(error) => debug!(error = %told(&error), "a resting pointer could not be timed"),
        }
    }

    /// Forgets the pointer that was resting: it moved off its link.
    pub(crate) fn moved_off(&self) {
        if let Some(timer) = self.resting.take() {
            self.window.clear_timeout_with_handle(timer);
        }
    }

    /// The fetch of `page` made ahead, when one is held and still fresh. It is handed over
    /// once: the next navigation to the page fetches it again.
    pub(crate) fn take(&self, page: &str) -> Option<Promise> {
        let held = self.held.borrow_mut().take()?;
        if held.serves(page, Date::now()) {
            debug!(page, "a navigation found its page fetched ahead");
            return Some(held.into_fetching());
        }
        None
    }
}

/// Starts fetching `url` into `held`, unless the page is held fresh already or the reader
/// asked to save data.
fn warm(window: &Window, held: &RefCell<Option<Prefetched<Promise>>>, url: &str, page: &str) {
    let now = Date::now();
    let fresh = held
        .borrow()
        .as_ref()
        .is_some_and(|held| held.serves(page, now));
    if fresh || saves_data(window) {
        return;
    }
    debug!(url, "a page is fetched ahead of its click");
    *held.borrow_mut() = Some(Prefetched::new(page, now, FetchedPage::start(window, url)));
}

/// Whether the reader asked the browser to save data (`navigator.connection.saveData`).
fn saves_data(window: &Window) -> bool {
    let get = |of: &JsValue, name: &str| {
        Reflect::get(of, &JsValue::from_str(name))
            .ok()
            .filter(JsValue::is_object)
    };
    get(window, "navigator")
        .and_then(|navigator| get(&navigator, "connection"))
        .and_then(|connection| Reflect::get(&connection, &JsValue::from_str("saveData")).ok())
        .is_some_and(|saves| saves.is_truthy())
}
