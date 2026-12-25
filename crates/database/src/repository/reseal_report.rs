//! What a reseal run did.

use std::collections::BTreeMap;

/// What one [`RepositoryReseal::reseal`](super::RepositoryReseal::reseal) run did, counted in
/// stored values: one encrypted field of one instance.
///
/// A run is safe to repeat: a value it rewrote is current and is not read again, and a value
/// it could not rewrite is left exactly as it was.
///
/// ```
/// use fundamental_db::ResealReport;
///
/// let mut report = ResealReport::new();
/// report.record_rewritten(3);
/// report.record_not_held("pii", 1);
/// assert_eq!(report.failed(), 1);
/// assert_eq!(report.not_held().get(&("pii".to_owned(), 1)), Some(&1));
/// assert!(!report.is_clean());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[must_use]
pub struct ResealReport {
    rewritten: u64,
    skipped: u64,
    refused: u64,
    not_held: BTreeMap<(String, u32), u64>,
    batches: u64,
    complete: bool,
}

impl ResealReport {
    /// A report of a run that has done nothing yet, and is not complete.
    pub fn new() -> Self {
        Self::default()
    }

    /// Counts `values` values sealed again under their field's current key.
    pub const fn record_rewritten(&mut self, values: u64) {
        self.rewritten += values;
    }

    /// Counts `values` values left alone because a concurrent write changed them between the
    /// read and the rewrite: that write sealed them itself.
    pub const fn record_skipped(&mut self, values: u64) {
        self.skipped += values;
    }

    /// Counts one value whose envelope names `key_version` of `key_id`, which is not held.
    pub fn record_not_held(&mut self, key_id: &str, key_version: u32) {
        *self
            .not_held
            .entry((key_id.to_owned(), key_version))
            .or_default() += 1;
    }

    /// Counts one value that did not open though its key is held: it is no envelope, or it does
    /// not authenticate for its instance.
    pub const fn record_refused(&mut self) {
        self.refused += 1;
    }

    /// Counts one finished batch.
    pub const fn record_batch(&mut self) {
        self.batches += 1;
    }

    /// Marks the run as having read every stale value there was when it passed.
    pub const fn mark_complete(&mut self) {
        self.complete = true;
    }

    /// How many values were sealed again under their field's current key.
    #[must_use]
    pub const fn rewritten(&self) -> u64 {
        self.rewritten
    }

    /// How many values a concurrent write changed first, and so were left to it.
    #[must_use]
    pub const fn skipped(&self) -> u64 {
        self.skipped
    }

    /// How many values were not opened and are still stale: those whose key is
    /// [not held](Self::not_held), and those that are [refused](Self::refused).
    #[must_use]
    pub fn failed(&self) -> u64 {
        self.refused + self.not_held.values().sum::<u64>()
    }

    /// How many values name each `(key id, key version)` the key manager does not hold. None
    /// was rewritten: a key listed here cannot be retired, and its values wait for a run that
    /// holds it.
    #[must_use]
    pub const fn not_held(&self) -> &BTreeMap<(String, u32), u64> {
        &self.not_held
    }

    /// How many values did not open though their key is held.
    #[must_use]
    pub const fn refused(&self) -> u64 {
        self.refused
    }

    /// How many batches the run finished.
    #[must_use]
    pub const fn batches(&self) -> u64 {
        self.batches
    }

    /// Whether the run read every stale value: `false` when
    /// [`max_batches`](super::ResealOptions::with_max_batches) stopped it first.
    #[must_use]
    pub const fn complete(&self) -> bool {
        self.complete
    }

    /// Whether the run was complete and every value it read was rewritten or left to a
    /// concurrent write: nothing failed.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.complete && self.failed() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::ResealReport;

    #[test]
    fn a_new_report_counts_nothing_and_is_not_complete() {
        let report = ResealReport::new();
        assert_eq!(
            (report.rewritten(), report.skipped(), report.failed()),
            (0, 0, 0)
        );
        assert!(!report.complete());
        assert!(!report.is_clean());
    }

    #[test]
    fn what_failed_is_what_was_refused_and_what_named_a_key_not_held() {
        let mut report = ResealReport::new();
        report.record_refused();
        report.record_not_held("pii", 1);
        report.record_not_held("pii", 1);
        report.record_not_held("records", 3);
        report.mark_complete();

        assert_eq!(report.failed(), 4);
        assert_eq!(report.refused(), 1);
        let not_held: Vec<_> = report.not_held().iter().collect();
        assert_eq!(
            not_held,
            [
                (&("pii".to_owned(), 1), &2),
                (&("records".to_owned(), 3), &1)
            ]
        );
        assert!(report.complete() && !report.is_clean());
    }

    #[test]
    fn a_complete_run_with_no_failure_is_clean() {
        let mut report = ResealReport::new();
        report.record_rewritten(2);
        report.record_skipped(1);
        report.record_batch();
        report.mark_complete();

        assert_eq!(
            (report.rewritten(), report.skipped(), report.batches()),
            (2, 1, 1)
        );
        assert!(report.is_clean());
    }
}
