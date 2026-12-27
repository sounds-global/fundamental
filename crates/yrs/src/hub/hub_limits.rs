//! The bounds a hub holds its clients to.

use crate::hub::DocumentLimits;

/// What a client may ask of a hub at most; a
/// [`DocumentHubBuilder`](crate::hub::DocumentHubBuilder) sets each.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HubLimits {
    /// The most bytes an update or a state vector may hold.
    pub(crate) max_message_bytes: usize,
    /// The most documents one connection may have open at once.
    pub(crate) max_open_documents: usize,
    /// The bounds on an update and on the document after it.
    pub(crate) document: DocumentLimits,
}

impl Default for HubLimits {
    fn default() -> Self {
        Self {
            max_message_bytes: 1 << 20,
            max_open_documents: 64,
            document: DocumentLimits::default(),
        }
    }
}
