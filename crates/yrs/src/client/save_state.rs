//! [`SaveState`]: whether the server has what a person changed.

/// Whether the server has every change made on a
/// [`DocumentClient`](crate::client::DocumentClient).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SaveState {
    /// The document is open on a connection and the server acknowledged every local change.
    AllAcknowledged,
    /// A local change is on its way to the server or waits to be sent.
    Waiting,
    /// The document is not open on a connection: local changes are kept and sent later.
    Offline,
    /// The server refused a local change, or the document was closed before it was saved: the
    /// change is not on the server and never will be.
    Refused,
}
