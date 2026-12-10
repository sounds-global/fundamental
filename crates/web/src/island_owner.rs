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
use wasm_bindgen::prelude::wasm_bindgen;

/// The reactive owner of one island, created and held by the island bootstrap.
///
/// Created as a child of the owner current when the island starts, so an island nested in
/// another's children is owned by its parent island too, and is disposed with it.
#[wasm_bindgen(js_name = FundamentalIslandOwner)]
pub struct IslandOwner {
    owner: Owner,
    /// The owner that was current before [`IslandOwner::enter`], put back by
    /// [`IslandOwner::leave`].
    previous: Option<Owner>,
}

#[wasm_bindgen(js_class = FundamentalIslandOwner)]
impl IslandOwner {
    /// A new owner, beneath the one current now.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self {
            owner: Owner::new(),
            previous: None,
        }
    }

    /// Makes this owner current, for the island's start, which may run past this call when it
    /// is a promise.
    pub fn enter(&mut self) {
        self.previous = Owner::current();
        self.owner.set();
    }

    /// Puts back the owner that was current before [`IslandOwner::enter`].
    pub fn leave(&mut self) {
        if let Some(previous) = self.previous.take() {
            previous.set();
        }
    }

    /// Cleans the owner up: the island's clean-up runs, its effects stop, and the islands it
    /// owns are cleaned up with it. Consumes the owner, so it is disposed at most once.
    pub fn dispose(self) {
        self.owner.cleanup();
    }
}

impl Default for IslandOwner {
    fn default() -> Self {
        Self::new()
    }
}
