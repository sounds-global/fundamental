use std::sync::Arc;

use hydration_context::{HydrateSharedContext, SharedContext};
use leptos::mount::hydrate_islands;
use leptos::reactive::owner::Owner;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::first_page_data::FirstPageData;

/// Sets up the reactive hydration context for the current page's islands; the bootstrap walks the DOM.
///
/// Every island hydrates beneath the root owner made here. The data the server serialised into
/// the page is read only by the islands of the bootstrap's first walk: an island brought to life
/// after it loads its own.
pub fn hydrate() {
    // Starts the executor the islands run on, under a root of Leptos's own whose context would
    // serve the first page's data for as long as the page lives...
    hydrate_islands();
    // ...so the islands' root is set again, over one that serves it to the first walk only.
    // Islands mode starts outside an island: each island marks its own part as hydrating.
    let context = HydrateSharedContext::new();
    context.set_is_hydrating(false);
    let owner = Owner::new_root(Some(Arc::new(FirstPageData::new(context))));
    owner.set();
    // The root lives as long as the page.
    std::mem::forget(owner);
}

/// Ends the page's first hydration: the island bootstrap calls it once its first walk is done,
/// and from then on no island reads the data serialised into the first page.
#[wasm_bindgen(js_name = "fundamentalFirstWalkDone")]
pub fn first_walk_done() {
    if let Some(context) = Owner::current_shared_context() {
        context.hydration_complete();
    }
}
