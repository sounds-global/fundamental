use std::cell::OnceCell;
use std::sync::Arc;

use hydration_context::{HydrateSharedContext, SharedContext};
use leptos::mount::hydrate_islands;
use leptos::reactive::owner::Owner;
use tracing::{instrument, warn};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::first_page_data::FirstPageData;

thread_local! {
    /// The root owner every island hydrates beneath, which lives as long as the page.
    static ISLANDS_ROOT: OnceCell<Owner> = const { OnceCell::new() };
}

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
    ISLANDS_ROOT.with(|root| {
        if root.set(owner).is_err() {
            already_hydrated();
        }
    });
}

/// Ends the page's first hydration: the island bootstrap calls it once its first walk is over,
/// whether every island of it came to life or one failed, and from then on no island reads the
/// data serialised into the first page.
// The span wraps the body only: inside `wasm_bindgen`, its code would reach the export's
// description, which `wasm-bindgen` reads by interpreting it.
#[instrument(level = "debug")]
#[wasm_bindgen(js_name = "fundamentalFirstWalkDone")]
pub fn first_walk_done() {
    match ISLANDS_ROOT.with(|root| root.get().cloned()) {
        Some(root) => end_first_hydration(&root),
        None => no_root_to_end(),
    }
}

/// Ends the first hydration beneath `root`, and leaves the page as it was before the walk: an
/// island whose hydration threw never handed the current owner back, nor unmarked its part as
/// hydrating, so a later island would hydrate beneath the failed one.
fn end_first_hydration(root: &Owner) {
    root.set();
    if let Some(context) = root.shared_context() {
        context.set_is_hydrating(false);
        context.hydration_complete();
    }
}

/// Says that the page's islands were set up a second time, beneath the first root.
fn already_hydrated() {
    warn!("`hydrate` ran again on a page whose islands are set up; the first root is kept");
}

/// Says that the first walk ended with no islands' root to end.
fn no_root_to_end() {
    warn!(
        "the first walk ended with no hydration context to end: `hydrate` sets one up before the \
         walk, so the first page's data was never served to an island"
    );
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use tracing_test::traced_test;

    use super::first_walk_done;

    #[test]
    #[traced_test]
    fn a_first_walk_ended_with_no_hydration_context_says_so() {
        first_walk_done();

        assert!(logs_contain("no hydration context to end"));
    }
}
