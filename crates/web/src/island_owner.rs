//! [`IslandOwner`], the reactive owner an island is brought to life beneath, so it can be
//! disposed.
//!
//! Stands in for Leptos 0.9's own island disposal, and is removed at that upgrade. Leptos 0.8
//! hydrates an island under whatever owner is current and never cleans it up, so an island
//! that leaves the page would keep running its effects, timers and refetches. The island
//! bootstrap therefore makes an [`IslandOwner`] for each island's element, makes it current
//! while the island starts, remembers it for that element, and disposes it when the part of
//! the page holding the island is disposed.
//!
//! Known limit on Leptos 0.8: the island macro forgets the island's view state
//! (`std::mem::forget`), so disposing an island stops its effects and runs its clean-up, but
//! that view state is not freed until the next full page load.

use leptos::reactive::owner::Owner;
use tracing::debug;
use wasm_bindgen::prelude::wasm_bindgen;

/// The reactive owner of one island, created and held by the island bootstrap.
///
/// Made in two steps, around the `<leptos-children>` callback that makes a parent island's
/// owner current for an island in its children:
///
/// 1. [`IslandOwner::new`], before that callback, remembers the owner current then;
/// 2. [`IslandOwner::enter`], after it, makes the island's owner as a child of the owner
///    current then, so an island nested in another's children is owned by its parent island
///    too, and is disposed with it.
///
/// [`IslandOwner::leave`] puts back the owner remembered in step 1, not the parent's, so the
/// islands the walk reaches after a parent's children do not start beneath that parent.
#[wasm_bindgen(js_name = FundamentalIslandOwner)]
pub struct IslandOwner {
    /// The island's owner, made by [`IslandOwner::enter`].
    owner: Option<Owner>,
    /// The owner that was current when this was made, put back by [`IslandOwner::leave`].
    previous: Option<Owner>,
}

#[wasm_bindgen(js_class = FundamentalIslandOwner)]
impl IslandOwner {
    /// Remembers the owner current now, for [`IslandOwner::leave`] to put back.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self {
            owner: None,
            previous: Owner::current(),
        }
    }

    /// Makes the island's owner, beneath the one current now, and makes it current for the
    /// island's start, which may run past this call when it is a promise.
    pub fn enter(&mut self) {
        let owner = Owner::new();
        owner.set();
        self.owner = Some(owner);
    }

    /// Puts back the owner that was current when this was made.
    pub fn leave(&mut self) {
        match self.previous.take() {
            Some(previous) => previous.set(),
            None => debug!("an island owner left with no owner to put back; it stays current"),
        }
    }

    /// Cleans the owner up: the island's clean-up runs, its effects stop, and the islands it
    /// owns are cleaned up with it. Consumes the owner, so it is disposed at most once.
    pub fn dispose(self) {
        // One never entered owns nothing, so there is nothing to clean up.
        debug!(
            entered = self.owner.is_some(),
            "an island owner is disposed"
        );
        if let Some(owner) = self.owner {
            owner.cleanup();
        }
    }
}

impl Default for IslandOwner {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    //! Run with:
    //!   wasm-pack test --headless --firefox crates/web --no-default-features --features hydrate

    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use leptos::reactive::owner::{Owner, on_cleanup};
    use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

    use super::IslandOwner;

    wasm_bindgen_test_configure!(run_in_browser);

    /// A flag a clean-up raises, registered on the owner current now.
    struct CleanedUp(Arc<AtomicBool>);

    impl CleanedUp {
        fn get(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
    }

    fn cleaned_up() -> CleanedUp {
        let flag = Arc::new(AtomicBool::new(false));
        let raised = Arc::clone(&flag);
        on_cleanup(move || raised.store(true, Ordering::SeqCst));
        CleanedUp(flag)
    }

    #[wasm_bindgen_test]
    fn leaving_puts_back_the_owner_current_when_it_was_made() {
        let root = Owner::new();
        root.set();
        let mut island = IslandOwner::new();
        island.enter();
        island.leave();

        let roots = cleaned_up();
        island.dispose();
        assert!(!roots.get(), "the root's clean-up is not the island's");
        root.cleanup();
        assert!(roots.get(), "the root was current again");
    }

    #[wasm_bindgen_test]
    fn leaving_skips_an_owner_made_current_after_it_was_made() {
        let root = Owner::new();
        root.set();
        let mut island = IslandOwner::new();
        // What a parent island's children callback does between `new` and `enter`.
        let parent = Owner::new();
        parent.set();
        island.enter();
        island.leave();

        let roots = cleaned_up();
        parent.cleanup();
        assert!(!roots.get(), "the parent's owner did not stay current");
        root.cleanup();
        assert!(roots.get());
    }

    #[wasm_bindgen_test]
    fn disposing_runs_the_clean_up_of_the_island_and_of_one_nested_in_it() {
        let root = Owner::new();
        root.set();
        let mut parent = IslandOwner::new();
        parent.enter();
        let parents = cleaned_up();
        let mut child = IslandOwner::new();
        child.enter();
        let childs = cleaned_up();
        child.leave();
        parent.leave();

        parent.dispose();
        assert!(parents.get(), "the island's clean-up ran");
        assert!(childs.get(), "the nested island's clean-up ran");
    }

    #[wasm_bindgen_test]
    fn disposing_an_owner_never_entered_cleans_up_nothing() {
        let root = Owner::new();
        root.set();
        let roots = cleaned_up();
        IslandOwner::new().dispose();
        assert!(!roots.get());
    }
}
