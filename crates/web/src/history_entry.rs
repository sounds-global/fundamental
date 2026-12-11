//! [`HistoryEntry`]: what a call to [`navigate`](crate::navigate) does to the browser's history.

/// What a call to [`navigate`](crate::navigate) does to the browser's history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryEntry {
    /// Adds an entry for the new page, as following a link does.
    Push,
    /// Puts the new page in the current entry: the history keeps its length.
    Replace,
}
