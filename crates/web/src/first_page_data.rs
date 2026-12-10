//! The page's hydration context, which keeps the first page's serialised data for the islands
//! of the first walk.

use std::sync::atomic::{AtomicBool, Ordering};

use hydration_context::{PinnedFuture, PinnedStream, SerializedDataId, SharedContext};
use leptos::error::{Error, ErrorId};

/// A shared context that serves the data the server serialised into the page (resource values,
/// errors, unfinished chunks) only until the first walk is done.
///
/// The values belong to the islands the first page was rendered with. Leptos 0.8 matches a
/// value to an island by a counter that runs on for the life of the page, and in islands mode
/// it never ends its first hydration by itself, so an island brought to life later would take
/// whatever value sits at its number: another island's, which may be for another record. Once
/// [`SharedContext::hydration_complete`] is called, every later island loads its own data.
///
/// Stands in for what Leptos 0.9 does itself, and goes at the upgrade.
#[derive(Debug)]
pub(crate) struct FirstPageData<C> {
    context: C,
    walked: AtomicBool,
}

impl<C> FirstPageData<C> {
    /// `context`'s data, kept for the first walk.
    pub(crate) const fn new(context: C) -> Self {
        Self {
            context,
            walked: AtomicBool::new(false),
        }
    }

    /// Whether the first walk is done.
    fn walked(&self) -> bool {
        self.walked.load(Ordering::Relaxed)
    }
}

impl<C: SharedContext> SharedContext for FirstPageData<C> {
    fn is_browser(&self) -> bool {
        self.context.is_browser()
    }

    fn next_id(&self) -> SerializedDataId {
        self.context.next_id()
    }

    fn write_async(&self, id: SerializedDataId, fut: PinnedFuture<String>) {
        self.context.write_async(id, fut);
    }

    fn read_data(&self, id: &SerializedDataId) -> Option<String> {
        if self.walked() {
            None
        } else {
            self.context.read_data(id)
        }
    }

    fn await_data(&self, id: &SerializedDataId) -> Option<String> {
        if self.walked() {
            None
        } else {
            self.context.await_data(id)
        }
    }

    fn pending_data(&self) -> Option<PinnedStream<String>> {
        self.context.pending_data()
    }

    fn during_hydration(&self) -> bool {
        !self.walked() && self.context.during_hydration()
    }

    fn hydration_complete(&self) {
        self.walked.store(true, Ordering::Relaxed);
        self.context.hydration_complete();
    }

    fn get_is_hydrating(&self) -> bool {
        self.context.get_is_hydrating()
    }

    fn set_is_hydrating(&self, is_hydrating: bool) {
        self.context.set_is_hydrating(is_hydrating);
    }

    fn take_errors(&self) -> Vec<(SerializedDataId, ErrorId, Error)> {
        if self.walked() {
            Vec::new()
        } else {
            self.context.take_errors()
        }
    }

    fn errors(&self, boundary_id: &SerializedDataId) -> Vec<(ErrorId, Error)> {
        if self.walked() {
            Vec::new()
        } else {
            self.context.errors(boundary_id)
        }
    }

    fn seal_errors(&self, boundary_id: &SerializedDataId) {
        self.context.seal_errors(boundary_id);
    }

    fn register_error(&self, error_boundary: SerializedDataId, error_id: ErrorId, error: Error) {
        self.context.register_error(error_boundary, error_id, error);
    }

    fn defer_stream(&self, wait_for: PinnedFuture<()>) {
        self.context.defer_stream(wait_for);
    }

    fn await_deferred(&self) -> Option<PinnedFuture<()>> {
        self.context.await_deferred()
    }

    fn set_incomplete_chunk(&self, id: SerializedDataId) {
        self.context.set_incomplete_chunk(id);
    }

    fn get_incomplete_chunk(&self, id: &SerializedDataId) -> bool {
        !self.walked() && self.context.get_incomplete_chunk(id)
    }
}
