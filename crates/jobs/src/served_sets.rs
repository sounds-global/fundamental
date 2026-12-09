use std::sync::Arc;

use fundamental_core::Error as _;
use fundamental_core::validate::ValidationErrors;
use tracing::{error, instrument};

use crate::job_kind::{refuse_no_kind, validate_kinds};
use crate::job_mounts::Mounted;
use crate::kind_set::{HandlerSet, KindSet};
use crate::{JobError, JobHandler, JobKind, JobMounts};

/// The kind sets a surface or a drain serves, and the rules for growing the list: no kind may be
/// served by two sets, whether the sets are enum-based or mounted `#[job]` functions.
#[derive(Default)]
pub(crate) struct ServedSets {
    sets: Vec<Arc<dyn KindSet>>,
    kinds: Vec<&'static str>,
}

impl ServedSets {
    /// Serving `K`'s kinds through `handler` alone.
    ///
    /// # Errors
    ///
    /// [`JobError::InvalidKinds`] when `K` declares no kind, a malformed one, or one twice.
    pub(crate) fn of_kinds<K, H>(handler: Arc<H>) -> Result<Self, JobError>
    where
        K: JobKind,
        H: JobHandler<K>,
    {
        Self::default().add_kinds::<K, H>(handler)
    }

    /// Serving the jobs in `mounts` alone.
    ///
    /// # Errors
    ///
    /// [`JobError::InvalidKinds`] when `mounts` is empty, or as [`Self::add_mounts`].
    pub(crate) fn of_mounts<S>(mounts: JobMounts<S>) -> Result<Self, JobError> {
        if mounts.is_empty() {
            let mut problems = ValidationErrors::new();
            refuse_no_kind(&mut problems);
            return Err(refused(JobError::InvalidKinds { problems }));
        }
        Self::default().add_mounts(mounts)
    }

    /// The sets already served, to serve beside them the sets `sets` declare.
    pub(crate) fn of_sets(sets: Vec<Arc<dyn KindSet>>) -> Self {
        let kinds = sets
            .iter()
            .flat_map(|set| set.kinds().iter().copied())
            .collect();
        Self { sets, kinds }
    }

    /// These sets also serving `K`'s kinds through `handler`.
    ///
    /// # Errors
    ///
    /// [`JobError::InvalidKinds`] when `K` declares no kind, a malformed one, one twice, or one a
    /// set already served declares.
    pub(crate) fn add_kinds<K, H>(self, handler: Arc<H>) -> Result<Self, JobError>
    where
        K: JobKind,
        H: JobHandler<K>,
    {
        validate_kinds::<K>()?;
        self.add_set(Arc::new(HandlerSet::<K, H>::new(handler)))
    }

    /// These sets also serving every job in `mounts`.
    ///
    /// # Errors
    ///
    /// [`JobError::InvalidKinds`] for a malformed name, or one already served or mounted earlier.
    #[instrument(
        name = "jobs.mount.sets",
        skip_all,
        fields(jobs = ?mounts.names(), served = ?self.kinds)
    )]
    pub(crate) fn add_mounts<S>(self, mounts: JobMounts<S>) -> Result<Self, JobError> {
        self.add_mounted(mounts.into_mounted())
    }

    /// These sets also serving each of `mounted`, checking its declaration first.
    fn add_mounted(mut self, mounted: Vec<Mounted>) -> Result<Self, JobError> {
        for job in mounted {
            (job.check)().map_err(refused)?;
            self = self.add_set(job.set).map_err(refused)?;
        }
        Ok(self)
    }

    /// These sets also serving `set`, which no served kind may be in.
    fn add_set(mut self, set: Arc<dyn KindSet>) -> Result<Self, JobError> {
        validate_unserved(set.kinds(), &self.kinds)?;
        self.kinds.extend_from_slice(set.kinds());
        self.sets.push(set);
        Ok(self)
    }

    /// The stored value of every kind served, set by set in the order the sets were added.
    pub(crate) fn kinds(&self) -> &[&'static str] {
        &self.kinds
    }

    /// The finished list of sets.
    pub(crate) fn into_sets(self) -> Vec<Arc<dyn KindSet>> {
        self.sets
    }
}

/// Checks that none of `declared`'s kind values is one a served set already declares.
fn validate_unserved(declared: &[&'static str], served: &[&'static str]) -> Result<(), JobError> {
    let mut problems = ValidationErrors::new();
    for name in declared {
        if served.contains(name) {
            problems.add_for_field(
                "kinds",
                "served_twice",
                format!("`{name}` is already served by another set on this surface"),
            );
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(JobError::InvalidKinds { problems })
    }
}

/// Reports a refused mount in the span of the operation that asked for it, which names the
/// jobs being mounted.
fn refused(error: JobError) -> JobError {
    error!(
        code = error.error_code(),
        ?error,
        "jobs not mounted: the surface or drain is refused"
    );
    error
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fundamental_core::AnyError;
    use fundamental_macros::Variant;
    use fundamental_sql::{SqlPool, SqlTransaction};

    use super::*;
    use crate::kind_set::FireFuture;
    use crate::{Fire, FireOutcome, FiringJob, ScheduledJob};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
    enum Deadline {
        #[variant(value = "hold.lapse")]
        HoldLapse,
        #[variant(value = "invoice.reminder")]
        Reminder,
    }

    impl JobKind for Deadline {}

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
    enum Overlap {
        #[variant(value = "invoice.reminder")]
        Reminder,
    }

    impl JobKind for Overlap {}

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
    enum Library {
        #[variant(value = "library.expire")]
        Expire,
    }

    impl JobKind for Library {}

    struct Handler;

    impl<K: JobKind> JobHandler<K> for Handler {
        async fn fire(
            &self,
            _tx: &mut SqlTransaction,
            _job: &FiringJob<K>,
        ) -> Result<Fire, AnyError> {
            Ok(Fire::Done)
        }
    }

    /// A set that declares `kinds`; no test here fires it.
    struct Declared(&'static [&'static str]);

    impl KindSet for Declared {
        fn kinds(&self) -> &[&'static str] {
            self.0
        }

        fn fire<'a>(
            &'a self,
            _pool: &'a SqlPool,
            _job: &'a ScheduledJob,
            _defer: Duration,
        ) -> FireFuture<'a> {
            Box::pin(async { Ok(FireOutcome::AlreadyFired) })
        }
    }

    /// A mounted job named `name`, whose declaration passes its check.
    fn job(name: &'static str, kinds: &'static [&'static str]) -> Mounted {
        Mounted {
            name,
            set: Arc::new(Declared(kinds)),
            check: || Ok(()),
        }
    }

    /// Asserts that `error` refuses `clash`, and only it, as served twice.
    fn assert_served_twice(error: JobError, clash: &str) {
        assert_eq!(error.error_code(), "JOBS_002");
        let JobError::InvalidKinds { problems } = error else {
            panic!("not an InvalidKinds: {error:?}");
        };
        let problems = problems.errors_for_field("kinds");
        assert_eq!(problems.len(), 1, "only the clashing kind is named");
        assert_eq!(problems[0].code, "served_twice");
        assert!(problems[0].message.contains(clash), "{problems:?}");
    }

    fn enum_sets() -> ServedSets {
        ServedSets::of_kinds::<Deadline, Handler>(Arc::new(Handler)).expect("accepted")
    }

    #[test]
    fn an_enum_set_beside_mounted_jobs_serves_every_kind_in_the_order_added() {
        let served = enum_sets()
            .add_set(Arc::new(Declared(&["library.expire"])))
            .expect("accepted")
            .add_mounted(vec![job("lapse_hold", &["lapse_hold"])])
            .expect("accepted");

        assert_eq!(
            served.kinds(),
            [
                "hold.lapse",
                "invoice.reminder",
                "library.expire",
                "lapse_hold"
            ]
        );
        assert_eq!(served.into_sets().len(), 3);
    }

    #[test]
    fn a_kind_two_enum_sets_both_declare_is_refused_and_named() {
        let error = enum_sets()
            .add_kinds::<Overlap, Handler>(Arc::new(Handler))
            .err()
            .expect("refused");

        assert_served_twice(error, "invoice.reminder");
    }

    #[test]
    fn a_disjoint_enum_set_is_accepted() {
        let served = enum_sets()
            .add_kinds::<Library, Handler>(Arc::new(Handler))
            .expect("accepted");

        assert_eq!(
            served.kinds(),
            ["hold.lapse", "invoice.reminder", "library.expire"]
        );
    }

    #[test]
    fn a_mounted_job_named_like_an_enum_kind_is_refused_and_named() {
        let error = enum_sets()
            .add_mounted(vec![job("invoice.reminder", &["invoice.reminder"])])
            .err()
            .expect("refused");

        assert_served_twice(error, "invoice.reminder");
    }

    #[test]
    fn an_enum_set_declaring_a_mounted_jobs_name_is_refused_and_named() {
        let error = ServedSets::default()
            .add_mounted(vec![job("library.expire", &["library.expire"])])
            .expect("accepted")
            .add_kinds::<Library, Handler>(Arc::new(Handler))
            .err()
            .expect("refused");

        assert_served_twice(error, "library.expire");
    }

    #[test]
    fn a_job_mounted_twice_is_refused_and_named() {
        let error = ServedSets::default()
            .add_mounted(vec![
                job("lapse_hold", &["lapse_hold"]),
                job("lapse_hold", &["lapse_hold"]),
            ])
            .err()
            .expect("refused");

        assert_served_twice(error, "lapse_hold");
    }

    #[test]
    fn a_mounted_job_whose_declaration_fails_its_check_is_refused() {
        let broken = Mounted {
            name: "Lapse Hold",
            set: Arc::new(Declared(&["Lapse Hold"])),
            check: validate_kinds::<Empty>,
        };
        let error = ServedSets::default()
            .add_mounted(vec![broken])
            .err()
            .expect("refused");

        assert_eq!(error.error_code(), "JOBS_002");
    }

    #[test]
    fn an_empty_mount_list_is_refused_as_no_kind() {
        let error = ServedSets::of_mounts(empty_mounts())
            .err()
            .expect("refused");

        assert_eq!(error.error_code(), "JOBS_002");
        let JobError::InvalidKinds { problems } = error else {
            panic!("not an InvalidKinds: {error:?}");
        };
        let problems = problems.errors_for_field("kinds");
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].code, "empty");
    }

    /// Declared by hand, so it can be empty, which the derive refuses.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Empty {}

    impl fundamental_core::Variant for Empty {
        const KEY: &'static str = "empty";
        const OPTIONS: &'static [Self] = &[];

        fn value(&self) -> &'static str {
            match *self {}
        }

        fn from_value(_value: &str) -> Option<Self> {
            None
        }
    }

    impl JobKind for Empty {}

    fn empty_mounts() -> JobMounts<()> {
        JobMounts::new(())
    }

    #[test]
    fn a_set_the_list_starts_from_keeps_its_kinds_in_order() {
        let served = ServedSets::of_sets(vec![
            Arc::new(Declared(&["hold.lapse", "invoice.reminder"])),
            Arc::new(Declared(&["lapse_hold"])),
        ]);

        assert_eq!(
            served.kinds(),
            ["hold.lapse", "invoice.reminder", "lapse_hold"]
        );
    }
}
