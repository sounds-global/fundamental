use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{Function, Promise, Reflect};
use tracing::debug;
use wasm_bindgen::prelude::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Document, Window};

use super::navigation_error::told;

/// A change to the page made inside a view transition, where the browser has them: it shows
/// the page as it was, lets the change be made, and moves from the one to the other (a
/// cross-fade, unless the app's stylesheet says otherwise).
///
/// The change is made at once, with no transition, in a browser without them and for a reader
/// who asked for less motion.
pub(crate) struct ViewTransition {
    /// Settles when the transition has finished moving, or was skipped.
    finished: Option<Promise>,
}

impl ViewTransition {
    /// Makes `change` to `document`, inside a view transition when there can be one, and
    /// answers what the change answered with the transition it was made in. The answer is
    /// `None` only if the change was never made, which no browser leaves it at.
    pub(crate) async fn around<T: 'static>(
        window: &Window,
        document: &Document,
        change: impl FnOnce() -> T + 'static,
    ) -> (Option<T>, Self) {
        let Some(start) = start_of(window, document) else {
            return (Some(change()), Self { finished: None });
        };
        // Taken by the browser's call, or after it when the browser never called.
        let change = Rc::new(RefCell::new(Some(change)));
        let changed = Rc::new(RefCell::new(None));
        let update = {
            let (change, changed) = (Rc::clone(&change), Rc::clone(&changed));
            Closure::once_into_js(move || {
                let change = change.borrow_mut().take();
                *changed.borrow_mut() = change.map(|change| change());
            })
        };
        let finished = match start.call1(document, &update) {
            Ok(transition) => {
                wait_for(&transition, "updateCallbackDone").await;
                promise_of(&transition, "finished")
            }
            Err(error) => {
                debug!(error = %told(&error), "a view transition did not start; the change is made without one");
                None
            }
        };
        let made = changed.borrow_mut().take();
        let made = made.or_else(|| change.borrow_mut().take().map(|change| change()));
        (made, Self { finished })
    }

    /// Waits until the transition has finished moving. A page under a transition takes no
    /// click, so a navigation is over only once this is.
    pub(crate) async fn finished(self) {
        if let Some(finished) = self.finished {
            // A skipped transition rejects, and is as finished as one that ran.
            let _skipped = JsFuture::from(finished).await;
        }
    }
}

/// The document's `startViewTransition`, when the browser has it and the reader did not ask
/// for less motion.
fn start_of(window: &Window, document: &Document) -> Option<Function> {
    let less_motion = window
        .match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten()
        .is_some_and(|query| query.matches());
    if less_motion {
        return None;
    }
    Reflect::get(document, &JsValue::from_str("startViewTransition"))
        .ok()?
        .dyn_into()
        .ok()
}

/// The promise `transition` holds under `name`.
fn promise_of(transition: &JsValue, name: &str) -> Option<Promise> {
    Reflect::get(transition, &JsValue::from_str(name))
        .ok()?
        .dyn_into()
        .ok()
}

/// Waits for the promise `transition` holds under `name`, however it settles.
async fn wait_for(transition: &JsValue, name: &str) {
    if let Some(promise) = promise_of(transition, name) {
        let _settled = JsFuture::from(promise).await;
    }
}
