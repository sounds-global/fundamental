//! [`CompactionPolicy`]: when a hub compacts the log of a document.

/// How long the log of a document may grow after its last snapshot before the hub compacts it:
/// hand one to [`DocumentHubBuilder::compaction`](crate::hub::DocumentHubBuilder::compaction).
/// A log with no more updates and no more bytes than these is not touched.
///
/// # Example
/// ```rust
/// use fundamental_yrs::hub::CompactionPolicy;
///
/// let policy = CompactionPolicy::default().max_updates(100).max_bytes(64 * 1024);
/// assert_ne!(policy, CompactionPolicy::default());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub struct CompactionPolicy {
    max_updates: usize,
    max_bytes: usize,
}

impl CompactionPolicy {
    /// The most updates the log may hold after the last snapshot, 500 unless set.
    pub fn max_updates(mut self, updates: usize) -> Self {
        self.max_updates = updates;
        self
    }

    /// The most bytes the updates after the last snapshot may hold together, 1 MiB unless set.
    pub fn max_bytes(mut self, bytes: usize) -> Self {
        self.max_bytes = bytes;
        self
    }

    /// Whether a log of `updates` updates holding `bytes` bytes since the last snapshot is
    /// past the policy.
    pub(crate) fn is_due(self, updates: usize, bytes: usize) -> bool {
        updates > self.max_updates || bytes > self.max_bytes
    }
}

impl Default for CompactionPolicy {
    fn default() -> Self {
        Self {
            max_updates: 500,
            max_bytes: 1 << 20,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CompactionPolicy;

    #[test]
    fn a_log_at_the_default_bounds_is_not_due() {
        assert!(!CompactionPolicy::default().is_due(500, 1 << 20));
    }

    #[test]
    fn a_log_of_more_updates_than_the_policy_allows_is_due() {
        assert!(CompactionPolicy::default().is_due(501, 0));
    }

    #[test]
    fn a_log_of_more_bytes_than_the_policy_allows_is_due() {
        assert!(CompactionPolicy::default().is_due(1, (1 << 20) + 1));
    }

    #[test]
    fn each_bound_is_set_on_its_own() {
        let policy = CompactionPolicy::default().max_updates(2);

        assert!(policy.is_due(3, 0));
        assert!(!policy.is_due(2, 1 << 20));
    }
}
