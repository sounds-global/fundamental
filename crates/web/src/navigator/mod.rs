//! Navigation in place: a followed link swaps the part of the page that differs.

mod arrival;
mod link;
mod navigation_error;
mod prefetched;
mod slot_mark;
mod slot_span;
mod swap_depth;

#[cfg(feature = "hydrate")]
mod announcer;
#[cfg(feature = "hydrate")]
mod fetched_page;
#[cfg(feature = "hydrate")]
mod focus_page;
#[cfg(feature = "hydrate")]
mod intent_prefetch;
#[cfg(feature = "hydrate")]
mod navigate_in_place;
#[cfg(feature = "hydrate")]
#[expect(
    clippy::module_inception,
    reason = "the file is named after the one type it holds"
)]
mod navigator;
#[cfg(feature = "hydrate")]
mod page_slot;
#[cfg(feature = "hydrate")]
mod progress_cue;
#[cfg(feature = "hydrate")]
mod scroll_memory;
#[cfg(feature = "hydrate")]
mod swap_part;
#[cfg(feature = "hydrate")]
mod update_head;
#[cfg(feature = "hydrate")]
mod view_transition;

#[cfg(feature = "hydrate")]
pub use navigate_in_place::navigate_in_place;
