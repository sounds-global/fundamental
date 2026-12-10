//! The page's hydration context, which keeps the first page's serialised data for the islands
//! of the first walk.

use std::sync::atomic::{AtomicBool, Ordering};

use hydration_context::{PinnedFuture, PinnedStream, SerializedDataId, SharedContext};
use leptos::error::{Error, ErrorId};
use tracing::debug;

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

    /// What `read` reads from the first page's data while the first walk lasts; `empty` once it
    /// is done.
    fn first_walk<T>(&self, empty: T, read: impl FnOnce(&C) -> T) -> T {
        if self.walked.load(Ordering::Relaxed) {
            debug!("the first walk is done: the first page's serialised data is not served");
            empty
        } else {
            read(&self.context)
        }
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
        self.first_walk(None, |context| context.read_data(id))
    }

    fn await_data(&self, id: &SerializedDataId) -> Option<String> {
        self.first_walk(None, |context| context.await_data(id))
    }

    fn pending_data(&self) -> Option<PinnedStream<String>> {
        self.context.pending_data()
    }

    fn during_hydration(&self) -> bool {
        self.first_walk(false, SharedContext::during_hydration)
    }

    fn hydration_complete(&self) {
        self.walked.store(true, Ordering::Relaxed);
        self.context.hydration_complete();
        debug!("the first walk is done: an island brought to life from now on loads its own data");
    }

    fn get_is_hydrating(&self) -> bool {
        self.context.get_is_hydrating()
    }

    fn set_is_hydrating(&self, is_hydrating: bool) {
        self.context.set_is_hydrating(is_hydrating);
    }

    fn take_errors(&self) -> Vec<(SerializedDataId, ErrorId, Error)> {
        self.first_walk(Vec::new(), SharedContext::take_errors)
    }

    fn errors(&self, boundary_id: &SerializedDataId) -> Vec<(ErrorId, Error)> {
        self.first_walk(Vec::new(), |context| context.errors(boundary_id))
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
        self.first_walk(false, |context| context.get_incomplete_chunk(id))
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::atomic::{AtomicBool, Ordering};

    use hydration_context::{PinnedFuture, PinnedStream, SerializedDataId, SharedContext};
    use leptos::error::{Error, ErrorId};

    use super::FirstPageData;

    /// A page whose server serialised a value, an error and an unfinished chunk for every id,
    /// and which is hydrating.
    #[derive(Debug, Default)]
    struct SerialisedPage {
        completed: AtomicBool,
    }

    impl SharedContext for SerialisedPage {
        fn is_browser(&self) -> bool {
            true
        }

        fn next_id(&self) -> SerializedDataId {
            SerializedDataId::new(0)
        }

        fn write_async(&self, _id: SerializedDataId, _fut: PinnedFuture<String>) {}

        fn read_data(&self, _id: &SerializedDataId) -> Option<String> {
            Some("\"Ada Lovelace\"".to_owned())
        }

        fn await_data(&self, _id: &SerializedDataId) -> Option<String> {
            Some("\"Ada Lovelace\"".to_owned())
        }

        fn pending_data(&self) -> Option<PinnedStream<String>> {
            None
        }

        fn during_hydration(&self) -> bool {
            true
        }

        fn hydration_complete(&self) {
            self.completed.store(true, Ordering::Relaxed);
        }

        fn get_is_hydrating(&self) -> bool {
            true
        }

        fn set_is_hydrating(&self, _is_hydrating: bool) {}

        fn take_errors(&self) -> Vec<(SerializedDataId, ErrorId, Error)> {
            vec![(
                SerializedDataId::new(0),
                ErrorId::from(0),
                serialised_error(),
            )]
        }

        fn errors(&self, _boundary_id: &SerializedDataId) -> Vec<(ErrorId, Error)> {
            vec![(ErrorId::from(0), serialised_error())]
        }

        fn seal_errors(&self, _boundary_id: &SerializedDataId) {}

        fn register_error(
            &self,
            _error_boundary: SerializedDataId,
            _error_id: ErrorId,
            _error: Error,
        ) {
        }

        fn defer_stream(&self, _wait_for: PinnedFuture<()>) {}

        fn await_deferred(&self) -> Option<PinnedFuture<()>> {
            None
        }

        fn set_incomplete_chunk(&self, _id: SerializedDataId) {}

        fn get_incomplete_chunk(&self, _id: &SerializedDataId) -> bool {
            true
        }
    }

    fn serialised_error() -> Error {
        Error::from(io::Error::other("a load that failed on the server"))
    }

    #[test]
    fn the_first_walk_is_served_the_first_pages_data() {
        let data = FirstPageData::new(SerialisedPage::default());
        let id = SerializedDataId::new(0);

        assert_eq!(data.read_data(&id).as_deref(), Some("\"Ada Lovelace\""));
        assert_eq!(data.await_data(&id).as_deref(), Some("\"Ada Lovelace\""));
        assert_eq!(data.errors(&id).len(), 1);
        assert_eq!(data.take_errors().len(), 1);
        assert!(data.get_incomplete_chunk(&id));
        assert!(data.during_hydration());
    }

    #[test]
    fn once_the_first_walk_is_done_no_island_is_served_the_first_pages_data() {
        let data = FirstPageData::new(SerialisedPage::default());
        let id = SerializedDataId::new(0);

        data.hydration_complete();

        assert!(data.context.completed.load(Ordering::Relaxed));
        assert_eq!(data.read_data(&id), None);
        assert_eq!(data.await_data(&id), None);
        assert!(data.errors(&id).is_empty());
        assert!(data.take_errors().is_empty());
        assert!(!data.get_incomplete_chunk(&id));
        assert!(!data.during_hydration());
    }

    #[test]
    fn what_is_not_the_first_pages_data_is_passed_through_after_the_walk() {
        let data = FirstPageData::new(SerialisedPage::default());

        data.hydration_complete();

        assert!(data.is_browser());
        assert!(data.get_is_hydrating());
    }
}
