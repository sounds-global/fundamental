//! [`DocumentLimits`]: how large an update and the document after it may be.

/// The bounds a hub holds every update to, before it asks the gate: hand them to
/// [`DocumentHubBuilder::limits`](crate::hub::DocumentHubBuilder::limits).
///
/// # Example
/// ```rust
/// use fundamental_yrs::hub::DocumentLimits;
///
/// let limits = DocumentLimits::default()
///     .max_update_bytes(64 * 1024)
///     .max_document_bytes(4 * 1024 * 1024);
/// assert_ne!(limits, DocumentLimits::default());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub struct DocumentLimits {
    pub(crate) max_update_bytes: usize,
    pub(crate) max_document_bytes: usize,
}

impl DocumentLimits {
    /// The most bytes one update may hold, 1 MiB unless set; a longer one is refused before
    /// it is decoded.
    pub fn max_update_bytes(mut self, bytes: usize) -> Self {
        self.max_update_bytes = bytes;
        self
    }

    /// The most bytes the document's snapshot may hold once an update is applied, 16 MiB
    /// unless set; an update that makes it longer is refused.
    pub fn max_document_bytes(mut self, bytes: usize) -> Self {
        self.max_document_bytes = bytes;
        self
    }
}

impl Default for DocumentLimits {
    fn default() -> Self {
        Self {
            max_update_bytes: 1 << 20,
            max_document_bytes: 16 << 20,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DocumentLimits;

    #[test]
    fn each_bound_is_set_on_its_own() {
        let limits = DocumentLimits::default().max_update_bytes(7);

        assert_eq!(
            (limits.max_update_bytes, limits.max_document_bytes),
            (7, 16 << 20)
        );
    }
}
