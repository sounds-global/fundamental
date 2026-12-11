use leptos::prelude::*;

#[cfg(feature = "ssr")]
use crate::page_context::PageContext;

/// The address of the page on screen, read reactively: its path, then `?` and its query when it
/// has one. A fragment is no part of it, as the server never sees one.
///
/// A shell island stays mounted across navigations, so it reads this to learn that the page
/// changed: to close its menu, to close a drawer, to mark something. The value changes when the
/// navigator shows another page, by a link, a form, or Back and Forward. It does not change when
/// a page is only fetched ahead, nor when the navigator hands a navigation to a full page load.
///
/// On the server the island renders with the request's address, and in the browser it starts
/// from the page's, so it hydrates without a mismatch. Call it in the island's body: the
/// listener it adds goes when the island is cleaned up.
///
/// ```
/// # extern crate fundamental_web;
/// use fundamental_web::current_address;
/// use fundamental_web::prelude::*;
///
/// #[island]
/// pub fn Menu() -> impl IntoView {
///     let address = current_address();
///     let (open, set_open) = signal(false);
///     Effect::new(move |_| {
///         address.track();
///         set_open.set(false);
///     });
///     view! {
///         <button on:click=move |_| set_open.update(|open| *open = !*open)>"Menu"</button>
///         <p>{move || address.get()}</p>
///         <ul hidden=move || !open.get()><li>"Home"</li></ul>
///     }
/// }
/// ```
#[must_use]
pub fn current_address() -> Signal<String> {
    let address = RwSignal::new(first_address());
    #[cfg(feature = "hydrate")]
    follow(address);
    address.into()
}

/// The address the island starts from: the browser's location when there is one, else the
/// request's, which a page render provides.
fn first_address() -> String {
    #[cfg(feature = "hydrate")]
    if let Some(shown) = shown() {
        return shown;
    }
    #[cfg(feature = "ssr")]
    if let Some(page) = use_context::<PageContext>() {
        return address_of(page.path(), page.query_raw());
    }
    String::new()
}

/// The path, then `?` and the query when there is one: how both the server and the browser spell
/// the address.
#[cfg(any(feature = "ssr", feature = "hydrate"))]
fn address_of(path: &str, query: &str) -> String {
    if query.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{query}")
    }
}

/// The path and query of the browser's location, or `None` outside a browser.
#[cfg(feature = "hydrate")]
fn shown() -> Option<String> {
    let location = web_sys::window()?.location();
    let path = location.pathname().ok()?;
    let search = location.search().ok()?;
    Some(address_of(
        &path,
        search.strip_prefix('?').unwrap_or(&search),
    ))
}

/// Keeps `address` at the browser's location whenever the navigator ends a navigation that
/// showed another page (`swap`), or dropped one for the page on screen (`superseded`). One it
/// handed to a full page load (`load`) changes nothing: the document is about to go.
#[cfg(feature = "hydrate")]
fn follow(address: RwSignal<String>) {
    use send_wrapper::SendWrapper;
    use tracing::{debug, warn};
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    const EVENT: &str = "fundamental:navigation";
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        warn!(
            event = EVENT,
            "no document to follow the address on; the island keeps its first address"
        );
        return;
    };
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let detail = js_sys::Reflect::get(&event, &"detail".into()).unwrap_or_else(|error| {
            debug!(
                event = EVENT,
                ?error,
                "the navigation event carries no readable detail"
            );
            wasm_bindgen::JsValue::UNDEFINED
        });
        let outcome = js_sys::Reflect::get(&detail, &"outcome".into())
            .ok()
            .and_then(|outcome| outcome.as_string());
        if matches!(outcome.as_deref(), Some("swap" | "superseded"))
            && let Some(now) = shown()
        {
            address.set(now);
        }
    });
    if let Err(error) =
        document.add_event_listener_with_callback(EVENT, listener.as_ref().unchecked_ref())
    {
        warn!(
            event = EVENT,
            ?error,
            "the address listener could not be added; the island keeps its first address"
        );
        return;
    }
    let held = SendWrapper::new((document, listener));
    on_cleanup(move || {
        let (document, listener) = held.take();
        if let Err(error) =
            document.remove_event_listener_with_callback(EVENT, listener.as_ref().unchecked_ref())
        {
            debug!(
                event = EVENT,
                ?error,
                "the address listener could not be removed"
            );
        }
    });
}

#[cfg(all(test, feature = "ssr"))]
mod tests {
    use super::*;
    use crate::page_context::PageContext;

    fn read_in(page: PageContext) -> String {
        let owner = Owner::new();
        owner.with(|| {
            page.provide();
            current_address().get_untracked()
        })
    }

    #[test]
    fn an_island_renders_with_the_requests_path() {
        let page = PageContext::new(Vec::new(), "req").with_path("/people/ada");
        assert_eq!(read_in(page), "/people/ada");
    }

    #[test]
    fn the_requests_query_follows_the_path() {
        let page = PageContext::new(Vec::new(), "req")
            .with_path("/people")
            .with_query("tab=files");
        assert_eq!(read_in(page), "/people?tab=files");
    }

    #[test]
    fn outside_a_page_render_the_address_is_empty() {
        let owner = Owner::new();
        assert_eq!(owner.with(|| current_address().get_untracked()), "");
    }
}
