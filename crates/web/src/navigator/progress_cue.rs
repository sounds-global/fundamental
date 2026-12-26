use std::cell::Cell;
use std::rc::Rc;

use tracing::warn;
use wasm_bindgen::prelude::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, HtmlElement, Window};

use super::navigation_error::told;

/// The `id` of the cue's element.
const CUE: &str = "fundamental-progress";

/// How long a navigation may take before the cue shows, in milliseconds: a page that arrives
/// within it is put on screen with no cue at all.
const A_MOMENT_MS: i32 = 150;

/// How long the cue takes to leave once the page is on screen, in milliseconds.
const LEAVING_MS: i32 = 400;

/// How the cue's element is laid out: a thin line along the top of the window, drawn above
/// the page, that takes no click. An app colours it with `--fundamental-progress`.
const LINE: [(&str, &str); 11] = [
    ("position", "fixed"),
    ("top", "0"),
    ("left", "0"),
    ("width", "100%"),
    ("height", "3px"),
    ("background", "var(--fundamental-progress, currentColor)"),
    ("transform-origin", "0 50%"),
    ("transform", "scaleX(0)"),
    ("opacity", "0"),
    ("pointer-events", "none"),
    ("z-index", "2147483647"),
];

/// A thin line along the top of the window that says a page is on its way, shown only when a
/// navigation takes longer than a moment.
///
/// It grows towards the far edge while the page is fetched, never reaching it, then fills and
/// fades once the page is on screen. For a reader who asked for less motion it does not grow:
/// it is shown whole and taken away.
pub(crate) struct ProgressCue {
    window: Window,
    document: Document,
    /// The timer that shows the cue once a moment has passed, or that clears it away.
    waiting: Cell<Option<i32>>,
    /// Whether the cue is on screen.
    shown: Rc<Cell<bool>>,
}

impl ProgressCue {
    /// A cue for `document`, whose element is put in now so its first showing can grow.
    pub(crate) fn new(window: Window, document: Document) -> Self {
        let cue = Self {
            window,
            document,
            waiting: Cell::new(None),
            shown: Rc::new(Cell::new(false)),
        };
        cue.line();
        cue
    }

    /// A navigation started: the cue shows once it has taken more than a moment.
    pub(crate) fn start(&self) {
        self.stop_waiting();
        let Some(line) = self.line() else {
            return;
        };
        // Back at its start, also when the last cue was stopped while it was leaving.
        style(
            &line,
            &[
                ("transition", "none"),
                ("transform", "scaleX(0)"),
                ("opacity", "0"),
            ],
        );
        self.shown.set(false);
        let (shown, still) = (Rc::clone(&self.shown), self.prefers_less_motion());
        self.wait(A_MOMENT_MS, move || {
            shown.set(true);
            let growing = if still {
                [("transition", "none"), ("transform", "scaleX(1)")]
            } else {
                [
                    ("transition", "transform 12s cubic-bezier(0.1, 0.6, 0.1, 1)"),
                    ("transform", "scaleX(0.9)"),
                ]
            };
            style(&line, &growing);
            style(&line, &[("opacity", "1")]);
        });
    }

    /// The navigation is over: a cue that never showed never does, and one on screen fills
    /// and leaves.
    pub(crate) fn done(&self) {
        self.stop_waiting();
        if !self.shown.replace(false) {
            return;
        }
        let Some(line) = self.line() else {
            return;
        };
        if self.prefers_less_motion() {
            style(&line, &[("opacity", "0"), ("transform", "scaleX(0)")]);
            return;
        }
        style(
            &line,
            &[
                (
                    "transition",
                    "transform 0.15s linear, opacity 0.2s linear 0.15s",
                ),
                ("transform", "scaleX(1)"),
                ("opacity", "0"),
            ],
        );
        self.wait(LEAVING_MS, move || {
            style(&line, &[("transition", "none"), ("transform", "scaleX(0)")]);
        });
    }

    /// Runs `then` after `after` milliseconds, unless [`stop_waiting`](Self::stop_waiting)
    /// comes first.
    fn wait(&self, after: i32, then: impl FnOnce() + 'static) {
        let then = Closure::once_into_js(then);
        let timed = self
            .window
            .set_timeout_with_callback_and_timeout_and_arguments_0(then.unchecked_ref(), after);
        match timed {
            Ok(timer) => self.waiting.set(Some(timer)),
            Err(error) => warn!(error = %told(&error), "the progress cue could not be timed"),
        }
    }

    /// Forgets the timer under way.
    fn stop_waiting(&self) {
        if let Some(timer) = self.waiting.take() {
            self.window.clear_timeout_with_handle(timer);
        }
    }

    /// Whether the reader asked for less motion.
    fn prefers_less_motion(&self) -> bool {
        self.window
            .match_media("(prefers-reduced-motion: reduce)")
            .ok()
            .flatten()
            .is_some_and(|query| query.matches())
    }

    /// The cue's element, made again when a swap of the whole body took it away.
    fn line(&self) -> Option<HtmlElement> {
        if let Some(line) = self.document.get_element_by_id(CUE) {
            return line.dyn_into().ok();
        }
        let made = self.document.create_element("div").and_then(|line| {
            line.set_id(CUE);
            line.set_attribute("aria-hidden", "true")?;
            let line: HtmlElement = line.dyn_into().map_err(JsValue::from)?;
            style(&line, &LINE);
            let body = self.document.body().ok_or("the document has no body")?;
            body.append_child(&line)?;
            Ok(line)
        });
        made.inspect_err(
            |error| warn!(error = %told(error), "the progress cue has no element to show in"),
        )
        .ok()
    }
}

/// Sets each of `properties` on `line`, through its style object, which a policy against
/// inline styles lets by.
fn style(line: &HtmlElement, properties: &[(&str, &str)]) {
    let style = line.style();
    for (property, value) in properties {
        if let Err(error) = style.set_property(property, value) {
            warn!(property, error = %told(&error), "the progress cue could not be styled");
        }
    }
}
