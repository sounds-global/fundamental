use std::sync::Arc;

use fundamental_core::validate::ValidationErrors;
use tracing::instrument;

use crate::job_kind::{refuse_no_kind, validate_kinds};
use crate::job_mounts::Mounted;
use crate::kind_set::{HandlerSet, KindSet};
use crate::{JobError, JobHandler, JobInterval, JobKind, JobMounts, JobScope};

/// The kind sets a surface or a drain serves, and the rules for growing the list: no kind may be
/// served by two sets, whether the sets are enum-based or mounted `#[job]` functions.
#[derive(Default)]
pub(crate) struct ServedSets {
    sets: Vec<Arc<dyn KindSet>>,
    kinds: Vec<&'static str>,
    intervals: Vec<Option<JobInterval>>,
}

impl ServedSets {
    /// Serving `K`'s kinds through `handler` alone.
    ///
    /// # Errors
    ///
    /// [`JobError::InvalidKinds`] when `K` declares no kind, a malformed one, or one twice.
    pub(crate) fn of_handler<K, H>(handler: Arc<H>) -> Result<Self, JobError>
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
            return Err(JobError::InvalidKinds { problems });
        }
        Self::default().add_mounts(mounts)
    }

    /// Serving `sets`, which a surface or drain already serves.
    ///
    /// The list is trusted: no check is made that its kinds are disjoint.
    pub(crate) fn from_served(sets: Vec<Arc<dyn KindSet>>) -> Self {
        let kinds = sets
            .iter()
            .flat_map(|set| set.kinds().iter().copied())
            .collect();
        let intervals = sets
            .iter()
            .flat_map(|set| set.intervals().iter().copied())
            .collect();
        Self {
            sets,
            kinds,
            intervals,
        }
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
            (job.check)()?;
            self = self.add_set(job.set)?;
        }
        Ok(self)
    }

    /// These sets also serving `set`, which no served kind may be in.
    fn add_set(mut self, set: Arc<dyn KindSet>) -> Result<Self, JobError> {
        validate_unserved(set.kinds(), &self.kinds)?;
        self.kinds.extend_from_slice(set.kinds());
        self.intervals.extend_from_slice(set.intervals());
        self.sets.push(set);
        Ok(self)
    }

    /// The stored value of every kind served, set by set in the order the sets were added.
    pub(crate) fn kinds(&self) -> &[&'static str] {
        &self.kinds
    }

    /// The interval of every kind served, in the order of [`Self::kinds`]: `None` for a kind
    /// that fires once per subject.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "arming and firing by hand read it in a later change"
        )
    )]
    pub(crate) fn intervals(&self) -> &[Option<JobInterval>] {
        &self.intervals
    }

    /// The scope that claims the kinds served, and the finished list of sets that fire them.
    pub(crate) fn into_scope_and_sets(self) -> (JobScope, Vec<Arc<dyn KindSet>>) {
        (JobScope::of_kinds(self.kinds), self.sets)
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fundamental_core::AnyError;
    use fundamental_core::Error as _;
    use fundamental_macros::Variant;
    use fundamental_sql::{SqlConfig, SqlPool, SqlTransaction};

    use super::*;
    use crate::kind_set::FireFuture;
    use crate::test_log::logged;
    use crate::{
        Fire, FireOutcome, FiringJob, JobContext, JobFunction, JobsDrain, JobsSettings,
        JobsSurface, ManualJobs, ScheduledJob,
    };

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

    /// A set that declares `kinds`, each with its interval; no test here fires it.
    struct Declared(&'static [&'static str], Vec<Option<JobInterval>>);

    impl Declared {
        /// `kinds`, every one of them one-shot.
        fn of(kinds: &'static [&'static str]) -> Self {
            Self(kinds, vec![None; kinds.len()])
        }

        /// `kinds`, repeating every `secs` seconds where one is given.
        fn repeating(kinds: &'static [&'static str], secs: &[Option<u64>]) -> Self {
            let interval = |secs| JobInterval::new(Duration::from_secs(secs)).expect("valid");
            let intervals = secs.iter().map(|secs| secs.map(interval)).collect();
            Self(kinds, intervals)
        }
    }

    impl KindSet for Declared {
        fn kinds(&self) -> &[&'static str] {
            self.0
        }

        fn intervals(&self) -> &[Option<JobInterval>] {
            &self.1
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

    /// A mounted job named `name`, whose declaration passes its check.
    fn mounted_job(name: &'static str, kinds: &'static [&'static str]) -> Mounted {
        Mounted {
            name,
            set: Arc::new(Declared::of(kinds)),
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
        ServedSets::of_handler::<Deadline, Handler>(Arc::new(Handler)).expect("accepted")
    }

    #[test]
    fn an_enum_set_beside_mounted_jobs_serves_every_kind_in_the_order_added() {
        let served = enum_sets()
            .add_set(Arc::new(Declared::of(&["library.expire"])))
            .expect("accepted")
            .add_mounted(vec![mounted_job("lapse_hold", &["lapse_hold"])])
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
        let (_scope, sets) = served.into_scope_and_sets();
        assert_eq!(sets.len(), 3);
    }

    #[test]
    fn every_kind_served_answers_whether_it_repeats_in_the_order_added() {
        let every = |secs| Some(JobInterval::new(Duration::from_secs(secs)).expect("valid"));
        let served = enum_sets()
            .add_set(Arc::new(Declared::repeating(
                &["library.expire", "library.tick"],
                &[None, Some(60)],
            )))
            .expect("accepted")
            .add_mounted(vec![Mounted {
                name: "lapse_hold",
                set: Arc::new(Declared::repeating(&["lapse_hold"], &[Some(900)])),
                check: || Ok(()),
            }])
            .expect("accepted");

        assert_eq!(
            served.intervals(),
            [None, None, None, every(60), every(900)]
        );
        assert_eq!(served.intervals().len(), served.kinds().len());
    }

    #[test]
    fn a_set_the_list_starts_from_keeps_its_intervals() {
        let served = ServedSets::from_served(vec![
            Arc::new(Declared::repeating(&["tick"], &[Some(1)])),
            Arc::new(Declared::of(&["lapse_hold"])),
        ]);

        let one_second = JobInterval::new(Duration::from_secs(1)).expect("valid");
        assert_eq!(served.intervals(), [Some(one_second), None]);
    }

    /// A kind that repeats faster than once a second, which nothing may serve.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
    enum Blink {
        #[variant(value = "blink")]
        Blink,
    }

    impl JobKind for Blink {
        fn every(&self) -> Option<Duration> {
            Some(Duration::from_millis(500))
        }
    }

    impl JobFunction for Blink {
        type State = ();

        const NAME: &'static str = "blink";

        async fn fire(_ctx: JobContext<'_, ()>, _job: &FiringJob<Self>) -> Result<Fire, AnyError> {
            Ok(Fire::Done)
        }
    }

    /// Asserts that `error` refuses the interval of `blink` as a problem of the kinds.
    fn assert_blink_refused(error: JobError) {
        assert_eq!(error.error_code(), "JOBS_002");
        let JobError::InvalidKinds { problems } = error else {
            panic!("not an InvalidKinds: {error:?}");
        };
        let problems = problems.errors_for_field("kinds");
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].code, "interval");
        assert!(problems[0].message.contains("`blink`"), "{problems:?}");
        assert!(
            problems[0].message.contains("at least one second"),
            "{problems:?}"
        );
    }

    fn lazy_pool() -> SqlPool {
        SqlPool::connect_lazy(&SqlConfig::development(
            "postgresql://jobs@127.0.0.1:1/jobs",
        ))
        .expect("a lazy pool")
    }

    #[tokio::test]
    async fn an_interval_below_one_second_is_refused_by_the_drain_the_surface_and_the_by_hand_firer()
     {
        let drain = JobsDrain::<Blink, Handler>::new(
            lazy_pool(),
            Arc::new(Handler),
            JobsSettings::default(),
        );
        assert_blink_refused(drain.err().expect("the drain refuses"));

        let surface = JobsSurface::<Blink, Handler>::new(
            "jobs",
            lazy_pool(),
            Arc::new(Handler),
            JobsSettings::default(),
        );
        assert_blink_refused(surface.err().expect("the surface refuses"));

        let mounts = JobMounts::new(()).mount::<Blink>();
        let by_hand = ManualJobs::mounting(lazy_pool(), mounts, JobsSettings::default());
        assert_blink_refused(by_hand.expect_err("the by-hand firer refuses"));
    }

    #[test]
    fn the_interval_a_kind_is_served_at_is_the_one_it_declares() {
        let served = enum_sets()
            .add_set(Arc::new(Declared::repeating(&["tick"], &[Some(60)])))
            .expect("accepted");

        // No settings, environment or stored row takes part: a kind set is built from the
        // declarations of its kinds alone.
        let sixty = JobInterval::new(Duration::from_secs(60)).expect("valid");
        assert_eq!(served.intervals(), [None, None, Some(sixty)]);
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
            .add_mounted(vec![mounted_job("invoice.reminder", &["invoice.reminder"])])
            .err()
            .expect("refused");

        assert_served_twice(error, "invoice.reminder");
    }

    #[test]
    fn an_enum_set_declaring_a_mounted_jobs_name_is_refused_and_named() {
        let error = ServedSets::default()
            .add_mounted(vec![mounted_job("library.expire", &["library.expire"])])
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
                mounted_job("lapse_hold", &["lapse_hold"]),
                mounted_job("lapse_hold", &["lapse_hold"]),
            ])
            .err()
            .expect("refused");

        assert_served_twice(error, "lapse_hold");
    }

    #[test]
    fn a_mounted_job_whose_declaration_fails_its_check_is_refused() {
        let broken = Mounted {
            name: "Lapse Hold",
            set: Arc::new(Declared::of(&["Lapse Hold"])),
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

    #[test]
    fn a_set_the_list_starts_from_keeps_its_kinds_in_order() {
        let served = ServedSets::from_served(vec![
            Arc::new(Declared::of(&["hold.lapse", "invoice.reminder"])),
            Arc::new(Declared::of(&["lapse_hold"])),
        ]);

        assert_eq!(
            served.kinds(),
            ["hold.lapse", "invoice.reminder", "lapse_hold"]
        );
    }

    #[test]
    fn mounting_opens_a_span_naming_the_jobs_and_the_kinds_already_served() {
        let (answer, log) = logged(|| enum_sets().add_mounts(empty_mounts()));

        assert!(answer.is_ok());
        assert!(log.contains("jobs.mount.sets"), "{log}");
        assert!(log.contains("jobs=[]"), "{log}");
        assert!(
            log.contains("served=[\"hold.lapse\", \"invoice.reminder\"]"),
            "{log}"
        );
    }
}
