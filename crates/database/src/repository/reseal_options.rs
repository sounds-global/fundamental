//! How a reseal run is cut into batches.

/// How [`RepositoryReseal::reseal`](super::RepositoryReseal::reseal) walks a model's stored
/// values: how many it rewrites at a time, and when it stops.
///
/// ```
/// use fundamental_db::ResealOptions;
///
/// let options = ResealOptions::new().with_batch_size(200).with_max_batches(10);
/// assert_eq!(options.batch_size(), 200);
/// assert_eq!(options.max_batches(), Some(10));
/// assert_eq!(ResealOptions::default().batch_size(), 500);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub struct ResealOptions {
    batch_size: usize,
    max_batches: Option<u64>,
}

impl ResealOptions {
    /// The batch size a run uses when it is given none.
    pub const DEFAULT_BATCH_SIZE: usize = 500;

    /// Batches of [`DEFAULT_BATCH_SIZE`](Self::DEFAULT_BATCH_SIZE), until nothing stale is left.
    pub const fn new() -> Self {
        Self {
            batch_size: Self::DEFAULT_BATCH_SIZE,
            max_batches: None,
        }
    }

    /// At most `batch_size` instances are read, and their values rewritten, at a time: one
    /// batch is one transaction where the store has them. Zero is taken as one.
    pub const fn with_batch_size(mut self, batch_size: usize) -> Self {
        self.batch_size = if batch_size == 0 { 1 } else { batch_size };
        self
    }

    /// The run stops after `max_batches` batches, with its report not
    /// [`complete`](super::ResealReport::complete) when stale values may be left: a later run
    /// goes on from there.
    pub const fn with_max_batches(mut self, max_batches: u64) -> Self {
        self.max_batches = Some(max_batches);
        self
    }

    /// How many instances one batch reads.
    #[must_use]
    pub const fn batch_size(&self) -> usize {
        self.batch_size
    }

    /// After how many batches the run stops, when it is bounded.
    #[must_use]
    pub const fn max_batches(&self) -> Option<u64> {
        self.max_batches
    }

    /// Whether a run that has finished `batches` batches may start another.
    #[must_use]
    pub fn allows_another_batch(&self, batches: u64) -> bool {
        self.max_batches.is_none_or(|most| batches < most)
    }
}

impl Default for ResealOptions {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::ResealOptions;

    #[test]
    fn a_run_is_unbounded_in_batches_of_five_hundred_by_default() {
        let options = ResealOptions::default();
        assert_eq!(options.batch_size(), 500);
        assert_eq!(options.max_batches(), None);
        assert!(options.allows_another_batch(u64::MAX));
    }

    #[test]
    fn a_batch_of_zero_is_a_batch_of_one() {
        assert_eq!(ResealOptions::new().with_batch_size(0).batch_size(), 1);
    }

    #[test]
    fn a_bounded_run_stops_at_its_last_batch() {
        let options = ResealOptions::new().with_max_batches(2);
        assert!(options.allows_another_batch(1));
        assert!(!options.allows_another_batch(2));
    }
}
