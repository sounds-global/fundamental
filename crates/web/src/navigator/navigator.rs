use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fundamental_core::Error as _;
use js_sys::{Date, Function, Object, Reflect};
use tracing::{debug, warn};
use wasm_bindgen::prelude::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    CustomEvent, CustomEventInit, Document, Element, Event, HtmlAnchorElement, MouseEvent, Node,
    ScrollRestoration, Url, Window,
};

use super::announcer::Announcer;
use super::arrival::Arrival;
use super::fetched_page::FetchedPage;
use super::focus_page::focus_page;
use super::intent_prefetch::IntentPrefetch;
use super::link::Link;
use super::navigation_error::{NavigationError, told};
use super::progress_cue::ProgressCue;
use super::scroll_memory::ScrollMemory;
use super::swap_part::swap_part;
use super::update_head::update_head;
use super::view_transition::ViewTransition;

/// The attribute of the root element that says whether a navigation is under way.
const NAVIGATION: &str = "data-navigation";

/// The value of [`NAVIGATION`] while no navigation is under way.
const IDLE: &str = "idle";

/// The value of [`NAVIGATION`] from a navigation's start until its page is on screen.
const BUSY: &str = "busy";

/// The event the document hears each time [`NAVIGATION`] changes, with the new value as its
/// detail's `state`.
const NAVIGATION_EVENT: &str = "fundamental:navigation";

/// The island bootstrap's entry that brings the islands of a part put in the page to life.
const HYDRATE_WITHIN: &str = "__hydrateWithin";

/// The key of a history entry's state under which the navigator names the entry.
const ENTRY: &str = "fundamentalEntry";

/// What follows links in place: it fetches the next page, swaps the part of the page on screen
/// that differs, keeps the browser's history in step, and puts the reader where a page load
/// would: scrolled to the page's top, its place or where they left it, with focus at its start.
pub(crate) struct Navigator {
    window: Window,
    document: Document,
    /// The origin the page was loaded from; a link elsewhere is the browser's.
    origin: String,
    /// The build the page on screen came from; an answer from another is loaded whole.
    build: String,
    /// The path and query of the page on screen.
    shown: RefCell<String>,
    /// The name of the history entry on screen.
    entry: Cell<f64>,
    /// The number of the navigation started last; an earlier one still under way gives up.
    latest: Cell<u32>,
    /// Where each history entry was scrolled to when it was left.
    scrolls: ScrollMemory,
    /// Says each page change to a screen reader.
    announcer: Announcer,
    /// The page fetched ahead of its click.
    prefetch: IntentPrefetch,
    /// Says a page is on its way, when it takes longer than a moment.
    progress: ProgressCue,
}

impl Navigator {
    /// Starts navigating `document` in place: names its history entry, listens for followed
    /// links and for the reader going back or forward, and declares the page idle.
    ///
    /// # Errors
    /// [`NavigationError::Dom`] when the page names no build, has no address the browser can
    /// read, or refuses a listener.
    pub(crate) fn start(window: Window, document: Document) -> Result<Rc<Self>, NavigationError> {
        let location = window.location();
        let origin = location
            .origin()
            .map_err(|error| NavigationError::Dom(told(&error)))?;
        let build = FetchedPage::build_of(&document)
            .ok_or_else(|| NavigationError::Dom("the page on screen names no build".to_owned()))?;
        let navigator = Rc::new(Self {
            shown: RefCell::new(page_of(&location.href().unwrap_or_default())),
            entry: Cell::new(Date::now()),
            latest: Cell::new(0),
            scrolls: ScrollMemory::new(window.clone()),
            announcer: Announcer::new(document.clone()),
            prefetch: IntentPrefetch::new(window.clone()),
            progress: ProgressCue::new(window.clone(), document.clone()),
            window,
            document,
            origin,
            build,
        });
        navigator.name_the_first_entry()?;
        navigator.listen("click", false, Self::on_click)?;
        navigator.listen("popstate", true, Self::on_traverse)?;
        navigator.listen("pointerover", false, Self::on_rest)?;
        navigator.listen("pointerout", false, Self::on_move_off)?;
        navigator.listen("touchstart", false, Self::on_reach)?;
        navigator.listen("focusin", false, Self::on_reach)?;
        navigator.listen("hashchange", true, Self::on_place)?;
        navigator.listen("pagehide", true, Self::on_leave)?;
        navigator.declare(IDLE);
        Ok(navigator)
    }

    /// Calls `heard` with each `event` of the document, or of the window when `on_window`,
    /// for as long as the page lives.
    fn listen(
        self: &Rc<Self>,
        event: &str,
        on_window: bool,
        heard: fn(&Rc<Self>, &Event),
    ) -> Result<(), NavigationError> {
        let navigator = Rc::clone(self);
        let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            heard(&navigator, &event);
        });
        let callback: &Function = listener.as_ref().unchecked_ref();
        let added = if on_window {
            self.window
                .add_event_listener_with_callback(event, callback)
        } else {
            self.document
                .add_event_listener_with_callback(event, callback)
        };
        added.map_err(|error| NavigationError::Dom(told(&error)))?;
        // The listener lives as long as the page does.
        listener.forget();
        Ok(())
    }

    /// Keeps the name the entry on screen already has, after a reload, or gives it one.
    fn name_the_first_entry(&self) -> Result<(), NavigationError> {
        let history = self
            .window
            .history()
            .map_err(|error| NavigationError::Dom(told(&error)))?;
        // The navigator scrolls: the browser would scroll the page on screen as soon as the
        // reader went back, before the entry's own page is fetched and put in.
        history
            .set_scroll_restoration(ScrollRestoration::Manual)
            .map_err(|error| NavigationError::Dom(told(&error)))?;
        let state = history.state().unwrap_or(JsValue::NULL);
        if let Some(entry) = entry_of(&state) {
            // A reload, or a return from another document: back where the reader was.
            self.entry.set(entry);
            self.scrolls.restore_kept(entry);
            return Ok(());
        }
        history
            .replace_state(&self.state(self.entry.get(), &state), "")
            .map_err(|error| NavigationError::Dom(told(&error)))
    }

    /// A name for a new history entry: later than every name given before it, also across a
    /// reload.
    fn next_entry(&self) -> f64 {
        Date::now().max(self.entry.get() + 1.0)
    }

    /// The state of the history entry named `entry`: what `over` already holds, when it is an
    /// object, and the name.
    fn state(&self, entry: f64, over: &JsValue) -> JsValue {
        let state = Object::new();
        if let Some(held) = over.dyn_ref::<Object>() {
            Object::assign(&state, held);
        }
        if let Err(error) = Reflect::set(&state, &JsValue::from_str(ENTRY), &entry.into()) {
            warn!(error = %told(&error), "a history entry could not be named");
        }
        state.into()
    }

    /// Follows a clicked link in place, when following it is the navigator's to do.
    fn on_click(self: &Rc<Self>, event: &Event) {
        let Some(mouse) = event.dyn_ref::<MouseEvent>() else {
            return;
        };
        let plain = mouse.button() == 0
            && !(mouse.meta_key() || mouse.ctrl_key() || mouse.shift_key() || mouse.alt_key());
        if event.default_prevented() || !plain {
            return;
        }
        let Some(link) = anchor_of(event).as_ref().and_then(Link::of) else {
            return;
        };
        if !link.is_ours(&self.origin, &self.shown.borrow()) {
            debug!(href = %link.href, "a link is left to the browser");
            // It may lead to a place in this page, which the browser makes a new entry for.
            self.scrolls.remember(self.entry.get());
            return;
        }
        event.prevent_default();
        let here = self.window.location().href().unwrap_or_default();
        let arrival = if link.href == here {
            Arrival::Replace
        } else {
            Arrival::Push
        };
        spawn_local(Rc::clone(self).go(link.href, arrival));
    }

    /// Shows the entry the reader went back or forward to.
    fn on_traverse(self: &Rc<Self>, _event: &Event) {
        let url = self.window.location().href().unwrap_or_default();
        let state = self
            .window
            .history()
            .and_then(|history| history.state())
            .unwrap_or(JsValue::NULL);
        let entry = entry_of(&state);
        if page_of(&url) == *self.shown.borrow() {
            // Only the place in the page changed: nothing is fetched, the reader is moved.
            debug!(url, "a traversal within the page on screen");
            self.scrolls.remember(self.entry.get());
            let known = entry.is_some_and(|entry| {
                self.entry.set(entry);
                self.scrolls.restore(entry)
            });
            if !known && ScrollMemory::to_place(&self.document, &hash_of(&url)).is_none() {
                self.scrolls.to_top();
            }
            return;
        }
        spawn_local(Rc::clone(self).go(url, Arrival::Traverse { entry }));
    }

    /// Fetches the page of a link the pointer came to rest on, ahead of its click.
    fn on_rest(self: &Rc<Self>, event: &Event) {
        if let Some(link) = self.link_ahead(event) {
            self.prefetch.rest_on(&link.href, &link.page);
        }
    }

    /// Forgets the pointer that was resting on a link: it moved off.
    fn on_move_off(self: &Rc<Self>, _event: &Event) {
        self.prefetch.moved_off();
    }

    /// Fetches the page of a link a finger touched or the keyboard's focus reached, ahead of
    /// its click.
    fn on_reach(self: &Rc<Self>, event: &Event) {
        if let Some(link) = self.link_ahead(event) {
            self.prefetch.warm(&link.href, &link.page);
        }
    }

    /// The link `event` happened on, when following it would be the navigator's to do and
    /// would lead to another page than the one on screen.
    fn link_ahead(&self, event: &Event) -> Option<Link> {
        let link = anchor_of(event).as_ref().and_then(Link::of)?;
        let shown = self.shown.borrow();
        (link.is_ours(&self.origin, &shown) && link.page != *shown).then_some(link)
    }

    /// Names the entry the browser made for a place in the page on screen, which a link to
    /// one leads to, so its scroll is remembered like any other's.
    fn on_place(self: &Rc<Self>, _event: &Event) {
        let Ok(history) = self.window.history() else {
            return;
        };
        let state = history.state().unwrap_or(JsValue::NULL);
        if entry_of(&state).is_some() {
            return;
        }
        let entry = self.next_entry();
        self.entry.set(entry);
        if let Err(error) = history.replace_state(&self.state(entry, &state), "") {
            warn!(error = %told(&error), "the entry of a place in the page was not named");
        }
    }

    /// Keeps the scroll of the entry on screen in its state when the document is left, so a
    /// reload, or coming back from another document, puts the reader where they were.
    fn on_leave(self: &Rc<Self>, _event: &Event) {
        self.scrolls.keep(self.entry.get());
    }

    /// Makes the navigation to `url`, and goes on as a page load when it cannot be made in
    /// place.
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    async fn go(self: Rc<Self>, url: String, arrival: Arrival) {
        let number = self.latest.get().wrapping_add(1);
        self.latest.set(number);
        self.declare(BUSY);
        self.progress.start();
        let moved = Cell::new(arrival.is_there_already());
        let made = self.arrive(&url, arrival, number, &moved).await;
        if self.latest.get() != number {
            debug!(url, "a navigation gave way to a later one");
            return;
        }
        self.progress.done();
        match made {
            Ok(()) => self.declare(IDLE),
            Err(error) => {
                warn!(
                    url,
                    code = error.error_code(),
                    %error,
                    moved = moved.get(),
                    "a navigation was not made in place; the page is loaded instead"
                );
                self.load(&url, moved.get());
            }
        }
    }

    /// Fetches the page at `url`, puts it on screen and brings its islands to life. `moved`
    /// is set once the browser's address is the page's.
    async fn arrive(
        &self,
        url: &str,
        arrival: Arrival,
        number: u32,
        moved: &Cell<bool>,
    ) -> Result<(), NavigationError> {
        let fetching = self
            .prefetch
            .take(&page_of(url))
            .unwrap_or_else(|| FetchedPage::start(&self.window, url));
        let page = FetchedPage::read(fetching, &self.origin, &self.build).await?;
        if self.latest.get() != number {
            return Ok(());
        }
        let address = format!("{}{}", page.url, hash_of(url));
        self.scrolls.remember(self.entry.get());
        self.record(&address, arrival)?;
        moved.set(true);
        let (window, document, incoming) = (
            self.window.clone(),
            self.document.clone(),
            page.document.clone(),
        );
        let (swapped, transition) =
            ViewTransition::around(&self.window, &self.document, move || {
                let put_in = swap_part(&window, &document, &incoming)?;
                update_head(&document, &incoming)?;
                Ok::<_, NavigationError>(put_in)
            })
            .await;
        if self.latest.get() == number {
            // The page is on screen: what follows is not waited for behind a cue.
            self.progress.done();
        }
        let put_in =
            swapped.ok_or_else(|| NavigationError::Dom("the swap was never made".to_owned()))??;
        *self.shown.borrow_mut() = page_of(&address);
        debug!(
            url,
            address,
            status = page.status,
            "a page was put on screen"
        );
        self.settle(arrival, &address, &put_in);
        self.hydrate(&put_in).await?;
        // The page takes no click while the transition moves, so the navigation is not over.
        transition.finished().await;
        Ok(())
    }

    /// Puts the reader where a page load of `address` would: scrolled to where they left the
    /// entry they came back to, else to the place the address names, else to the top; with
    /// focus at the page's start; and with the page's title said to a screen reader.
    fn settle(&self, arrival: Arrival, address: &str, put_in: &[Element]) {
        let back_where_left = match arrival {
            Arrival::Traverse { entry: Some(entry) } => self.scrolls.restore(entry),
            _ => false,
        };
        let place = if back_where_left {
            None
        } else {
            let place = ScrollMemory::to_place(&self.document, &hash_of(address));
            if place.is_none() {
                self.scrolls.to_top();
            }
            place
        };
        focus_page(&self.document, put_in, place);
        self.announcer.announce(&self.document.title());
    }

    /// Writes the navigation into the browser's history: a new entry, the entry on screen
    /// again, or nothing for a traversal, whose entry the browser already moved to.
    fn record(&self, address: &str, arrival: Arrival) -> Result<(), NavigationError> {
        let history = self
            .window
            .history()
            .map_err(|error| NavigationError::Dom(told(&error)))?;
        let written = match arrival {
            Arrival::Push => {
                let entry = self.next_entry();
                self.entry.set(entry);
                history.push_state_with_url(&self.state(entry, &JsValue::NULL), "", Some(address))
            }
            Arrival::Replace => history.replace_state_with_url(
                &self.state(self.entry.get(), &JsValue::NULL),
                "",
                Some(address),
            ),
            Arrival::Traverse { entry } => {
                let entry = entry.unwrap_or_else(|| self.next_entry());
                self.entry.set(entry);
                let state = history.state().unwrap_or(JsValue::NULL);
                history.replace_state(&self.state(entry, &state), "")
            }
        };
        written.map_err(|error| NavigationError::Dom(told(&error)))
    }

    /// Brings the islands of each element of `put_in` to life, in order, through the island
    /// bootstrap.
    async fn hydrate(&self, put_in: &[Element]) -> Result<(), NavigationError> {
        let entry: Function = Reflect::get(&self.window, &JsValue::from_str(HYDRATE_WITHIN))
            .ok()
            .and_then(|entry| entry.dyn_into().ok())
            .ok_or_else(|| {
                NavigationError::Hydration(format!("the page offers no `{HYDRATE_WITHIN}`"))
            })?;
        for element in put_in {
            let walking = entry
                .call1(&JsValue::NULL, element)
                .map_err(|error| NavigationError::Hydration(told(&error)))?;
            JsFuture::from(js_sys::Promise::resolve(&walking))
                .await
                .map_err(|error| NavigationError::Hydration(told(&error)))?;
        }
        Ok(())
    }

    /// Loads the page at `url` as the browser does: again when the address is already it,
    /// which a navigation that failed after it wrote history left so.
    fn load(&self, url: &str, moved: bool) {
        let location = self.window.location();
        let loading = if moved {
            location.reload()
        } else {
            location.assign(url)
        };
        if let Err(error) = loading {
            warn!(url, error = %told(&error), "the page could not be loaded either");
            self.declare(IDLE);
        }
    }

    /// Publishes whether a navigation is under way, on the root element and as an event.
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    fn declare(&self, state: &str) {
        let Some(root) = self.document.document_element() else {
            warn!(
                state,
                "the page has no root element to declare its navigation on"
            );
            return;
        };
        if let Err(error) = root.set_attribute(NAVIGATION, state) {
            warn!(state, error = %told(&error), "the navigation's state was not declared");
        }
        let detail = Object::new();
        let init = CustomEventInit::new();
        init.set_bubbles(true);
        let told_state = Reflect::set(&detail, &JsValue::from_str("state"), &state.into())
            .map(|_| init.set_detail(&detail))
            .and_then(|()| CustomEvent::new_with_event_init_dict(NAVIGATION_EVENT, &init))
            .and_then(|event| self.document.dispatch_event(&event));
        if let Err(error) = told_state {
            warn!(state, error = %told(&error), "the navigation's state was not announced");
        }
    }
}

/// The link the clicked node sits in, when it sits in one.
fn anchor_of(event: &Event) -> Option<HtmlAnchorElement> {
    let node: Node = event.target()?.dyn_into().ok()?;
    let element = match node.dyn_into::<Element>() {
        Ok(element) => element,
        Err(node) => node.parent_element()?,
    };
    element.closest("a[href]").ok()??.dyn_into().ok()
}

/// The path and query of `url`: what names a page, whatever place in it the fragment names.
fn page_of(url: &str) -> String {
    Url::new(url).map_or_else(
        |_| url.to_owned(),
        |url| format!("{}{}", url.pathname(), url.search()),
    )
}

/// The fragment of `url`, with its `#`, or nothing.
fn hash_of(url: &str) -> String {
    Url::new(url).map(|url| url.hash()).unwrap_or_default()
}

/// The name the navigator gave the history entry with this `state`, when it gave one.
fn entry_of(state: &JsValue) -> Option<f64> {
    if !state.is_object() {
        return None;
    }
    Reflect::get(state, &JsValue::from_str(ENTRY))
        .ok()?
        .as_f64()
}
