//! [`AddedPart`] — a part added to an app, with the name of its type.

use std::time::Instant;

use fundamental_auth::SharedVerifier;
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, ReadinessProbe};
use fundamental_runtime::{MetricsRenderer, Surface};
use fundamental_server::{Router, ServerConfig};
use tracing::{debug, info, instrument};

use crate::given_by::GivenBy;
use crate::{AppError, AppPart, Served};

/// A part added with [`App::part`](crate::App::part), kept with its type's name so a log or an
/// error can say which part did what.
///
/// It is the only way the app calls a part's hooks: one method per [`AppPart`] hook, each
/// running in a span named for the hook with the part's `part` name as a field, and each
/// failure coming back as an [`AppError`] naming the part, the part's own error kept as its
/// source.
pub(crate) struct AddedPart<S> {
    /// The part's type, as [`type_name`](std::any::type_name) gives it.
    pub(crate) name: &'static str,
    /// The part itself.
    part: Box<dyn AppPart<S>>,
}

impl<S: 'static> AddedPart<S> {
    /// `part`, named `name`.
    pub(crate) fn new(name: &'static str, part: Box<dyn AppPart<S>>) -> Self {
        Self { name, part }
    }

    /// Adds the part's routes and settings to `router` and `server`.
    ///
    /// # Errors
    /// [`AppError::PartFailed`], naming the part and `install`, when the part refuses.
    #[instrument(skip_all, fields(part = self.name))]
    pub(crate) fn install(
        &self,
        served: &Served,
        router: Router<S>,
        server: ServerConfig,
    ) -> Result<(Router<S>, ServerConfig), AppError> {
        self.part
            .install(served, router, server)
            .map_err(|source| self.failed("install", source))
    }

    /// Prepares the part over what the app is `served` with and `router`, logged with how long
    /// it took.
    ///
    /// # Errors
    /// [`AppError::PreparationFailed`], naming the part, when it could not be prepared.
    #[instrument(skip_all, fields(part = self.name))]
    pub(crate) async fn prepare(
        &self,
        served: &Served,
        router: Option<&Router<S>>,
    ) -> Result<(), AppError> {
        let started = Instant::now();
        self.part
            .prepare(served, router)
            .await
            .map_err(|source| AppError::PreparationFailed {
                part: self.name,
                source,
            })?;
        info!(elapsed = ?started.elapsed(), "the part is prepared");
        Ok(())
    }

    /// The part's own surfaces.
    ///
    /// # Errors
    /// [`AppError::PartFailed`], naming the part and `surfaces`, when the part refuses.
    #[instrument(skip_all, fields(part = self.name))]
    pub(crate) fn surfaces(&self, served: &Served) -> Result<Vec<Box<dyn Surface>>, AppError> {
        self.part
            .surfaces(served)
            .map_err(|source| self.failed("surfaces", source))
    }

    /// The part's background surfaces over the app's `state`, logged, when there are any, with
    /// their names and how long building them took.
    ///
    /// # Errors
    /// [`AppError::BackgroundUnbuilt`], naming the part, when they could not be built.
    #[instrument(skip_all, fields(part = self.name))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the event's own expansion; the body is two steps"
    )]
    pub(crate) fn background(
        &self,
        served: &Served,
        state: &S,
    ) -> Result<Vec<Box<dyn Surface>>, AppError> {
        let started = Instant::now();
        let surfaces =
            self.part
                .background(served, state)
                .map_err(|source| AppError::BackgroundUnbuilt {
                    part: self.name,
                    source,
                })?;
        if !surfaces.is_empty() {
            let names: Vec<&'static str> = surfaces.iter().map(|surface| surface.name()).collect();
            info!(
                surfaces = ?names,
                elapsed = ?started.elapsed(),
                "the part's background surfaces are built"
            );
        }
        Ok(surfaces)
    }

    /// The part's readiness probes.
    ///
    /// # Errors
    /// [`AppError::PartFailed`], naming the part and `probes`, when a probe cannot be built.
    #[instrument(skip_all, fields(part = self.name))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's and the event's own expansion; the body is two steps"
    )]
    pub(crate) fn probes(&self, served: &Served) -> Result<Vec<Box<dyn ReadinessProbe>>, AppError> {
        let started = Instant::now();
        let probes = self
            .part
            .probes(served)
            .map_err(|source| self.failed("probes", source))?;
        debug!(
            probes = probes.len(),
            elapsed = ?started.elapsed(),
            "the part's readiness probes are built"
        );
        Ok(probes)
    }

    /// The part's metrics renderers.
    ///
    /// # Errors
    /// [`AppError::PartFailed`], naming the part and `metrics`, when a renderer cannot be built.
    #[instrument(skip_all, fields(part = self.name))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's and the event's own expansion; the body is two steps"
    )]
    pub(crate) fn metrics(&self, served: &Served) -> Result<Vec<MetricsRenderer>, AppError> {
        let started = Instant::now();
        let renderers = self
            .part
            .metrics(served)
            .map_err(|source| self.failed("metrics", source))?;
        debug!(
            renderers = renderers.len(),
            elapsed = ?started.elapsed(),
            "the part's metrics renderers are built"
        );
        Ok(renderers)
    }

    /// The session verifier the part attaches, over the app's `state`, if any.
    ///
    /// # Errors
    /// [`AppError::VerifierUnbuilt`], naming the part, when the verifier cannot be built.
    #[instrument(skip_all, fields(part = self.name))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's and the event's own expansion; the body is two steps"
    )]
    pub(crate) fn verifier(
        &self,
        served: &Served,
        state: &S,
    ) -> Result<Option<SharedVerifier>, AppError> {
        let started = Instant::now();
        let verifier = self
            .part
            .verifier(served, state)
            .map_err(|source| GivenBy::Part(self.name).verifier_unbuilt(source))?;
        debug!(
            attached = verifier.is_some(),
            elapsed = ?started.elapsed(),
            "the part's session verifier is built"
        );
        Ok(verifier)
    }

    /// Checks the part against `settings`.
    ///
    /// # Errors
    /// [`AppError::PartFailed`], naming the part and `check`, when the part refuses.
    #[instrument(skip_all, fields(part = self.name))]
    pub(crate) fn check(&self, settings: &AppSettings) -> Result<(), AppError> {
        self.part
            .check(settings)
            .map_err(|source| self.failed("check", source))
    }

    /// `source`, wrapped as the failure of the part's `hook`.
    ///
    /// Every hook goes through here except `prepare`, `background` and `verifier`, which keep
    /// their own [`AppError`] variants (`PreparationFailed`, `BackgroundUnbuilt`,
    /// `VerifierUnbuilt`); a new hook uses this unless it needs a variant of its own.
    fn failed(&self, hook: &'static str, source: AnyError) -> AppError {
        AppError::PartFailed {
            part: self.name,
            hook,
            source,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as StdError;
    use std::fs::write;

    use fundamental_core::Environment;
    use fundamental_core::Error as _;
    use fundamental_macros::Error;
    use fundamental_sql::SqlConnections;
    use tempfile::tempdir;
    use tracing::debug;
    use tracing_test::traced_test;

    use super::*;
    use crate::PrepareFuture;

    /// Why the test part refuses.
    #[derive(Debug, Error)]
    enum PartError {
        #[error(code = "TEST_001", message = "the part refused")]
        Refused,
    }

    /// A part whose every hook says it was called, then refuses when `refuses`.
    struct Hooks {
        refuses: bool,
    }

    impl Hooks {
        /// `Err` when the part refuses, `Ok` otherwise.
        fn outcome(&self, hook: &'static str) -> Result<(), AnyError> {
            debug!(hook, "the hook is called");
            if self.refuses {
                Err(PartError::Refused.into())
            } else {
                Ok(())
            }
        }
    }

    impl AppPart<()> for Hooks {
        fn install(
            &self,
            _served: &Served,
            router: Router<()>,
            server: ServerConfig,
        ) -> Result<(Router<()>, ServerConfig), AnyError> {
            self.outcome("install")?;
            Ok((router, server))
        }

        fn prepare<'a>(
            &'a self,
            _served: &'a Served,
            _router: Option<&'a Router<()>>,
        ) -> PrepareFuture<'a> {
            Box::pin(async move { self.outcome("prepare") })
        }

        fn surfaces(&self, _served: &Served) -> Result<Vec<Box<dyn Surface>>, AnyError> {
            self.outcome("surfaces").map(|()| Vec::new())
        }

        fn background(
            &self,
            _served: &Served,
            _state: &(),
        ) -> Result<Vec<Box<dyn Surface>>, AnyError> {
            self.outcome("background").map(|()| Vec::new())
        }

        fn probes(&self, _served: &Served) -> Result<Vec<Box<dyn ReadinessProbe>>, AnyError> {
            self.outcome("probes").map(|()| Vec::new())
        }

        fn metrics(&self, _served: &Served) -> Result<Vec<MetricsRenderer>, AnyError> {
            self.outcome("metrics").map(|()| Vec::new())
        }

        fn verifier(
            &self,
            _served: &Served,
            _state: &(),
        ) -> Result<Option<SharedVerifier>, AnyError> {
            self.outcome("verifier").map(|()| None)
        }

        fn check(&self, _settings: &AppSettings) -> Result<(), AnyError> {
            self.outcome("check")
        }
    }

    fn added(refuses: bool) -> AddedPart<()> {
        AddedPart::new("www::Mail", Box::new(Hooks { refuses }))
    }

    /// What the app `www` is served with, from a manifest declaring no pool.
    fn served() -> Served {
        let dir = tempdir().expect("a directory");
        let manifest = dir.path().join(AppSettings::MANIFEST);
        write(
            &manifest,
            "[server]\ntls = \"terminated_upstream\"\n[apps.www]\nweb = { port = 18080 }\n",
        )
        .expect("written");
        let settings = AppSettings::load_in("www", &manifest, Environment::Development)
            .expect("the manifest loads");
        let connections =
            SqlConnections::unconnected(&settings.config().database, settings.environment())
                .expect("no pool is declared");
        Served::new(settings, connections, Vec::new())
    }

    /// `Ok` when `lines` hold the one `hook` event, run in a span named `hook` with the part
    /// `www::Mail`.
    fn ran_in_span(lines: &[&str], hook: &'static str) -> Result<(), String> {
        let called = format!("hook=\"{hook}\"");
        let span = format!("{hook}{{part=\"www::Mail\"}}");
        match lines
            .iter()
            .filter(|line| line.contains("the hook is called") && line.contains(&called))
            .collect::<Vec<_>>()
            .as_slice()
        {
            [line] if line.contains(&span) => Ok(()),
            other => Err(format!("one `{hook}` event in `{span}`, got {other:?}")),
        }
    }

    /// Asserts `error` is a `PartFailed` naming `www::Mail` and `hook`, with the part's error
    /// as its source.
    fn assert_part_failed(error: &AppError, hook: &str) {
        let AppError::PartFailed {
            part, hook: named, ..
        } = error
        else {
            panic!("expected PartFailed, got {error:?}");
        };
        assert_eq!((*part, *named), ("www::Mail", hook));
        assert_eq!(error.error_code(), "SERVE_017");
        assert_eq!(error.http_status_code(), 500);
        let cause = StdError::source(error).expect("the cause is kept");
        assert!(cause.to_string().contains("the part refused"), "{cause}");
    }

    #[test]
    #[traced_test]
    fn install_runs_in_a_span_naming_the_part() {
        added(false)
            .install(
                &served(),
                Router::new(),
                ServerConfig::new(([127, 0, 0, 1], 0).into()),
            )
            .expect("installed");

        logs_assert(|lines: &[&str]| ran_in_span(lines, "install"));
    }

    #[test]
    fn a_failing_install_is_part_failed_naming_it() {
        let error = added(true)
            .install(
                &served(),
                Router::new(),
                ServerConfig::new(([127, 0, 0, 1], 0).into()),
            )
            .err()
            .expect("the part refuses");

        assert_part_failed(&error, "install");
    }

    #[tokio::test]
    #[traced_test]
    async fn prepare_runs_in_a_span_naming_the_part() {
        added(false)
            .prepare(&served(), None)
            .await
            .expect("prepared");

        logs_assert(|lines: &[&str]| ran_in_span(lines, "prepare"));
    }

    #[tokio::test]
    async fn a_failing_prepare_is_preparation_failed_naming_it() {
        let error = added(true)
            .prepare(&served(), None)
            .await
            .expect_err("the part refuses");

        let AppError::PreparationFailed { part, .. } = &error else {
            panic!("expected PreparationFailed, got {error:?}");
        };
        assert_eq!(*part, "www::Mail");
        assert_eq!(error.error_code(), "SERVE_015");
    }

    #[test]
    #[traced_test]
    fn surfaces_run_in_a_span_naming_the_part() {
        added(false).surfaces(&served()).expect("built");

        logs_assert(|lines: &[&str]| ran_in_span(lines, "surfaces"));
    }

    #[test]
    fn failing_surfaces_are_part_failed_naming_them() {
        let error = added(true)
            .surfaces(&served())
            .err()
            .expect("the part refuses");

        assert_part_failed(&error, "surfaces");
    }

    #[test]
    #[traced_test]
    fn background_runs_in_a_span_naming_the_part() {
        added(false).background(&served(), &()).expect("built");

        logs_assert(|lines: &[&str]| ran_in_span(lines, "background"));
    }

    #[test]
    fn a_failing_background_is_background_unbuilt_naming_it() {
        let error = added(true)
            .background(&served(), &())
            .err()
            .expect("the part refuses");

        let AppError::BackgroundUnbuilt { part, .. } = &error else {
            panic!("expected BackgroundUnbuilt, got {error:?}");
        };
        assert_eq!(*part, "www::Mail");
        assert_eq!(error.error_code(), "SERVE_016");
    }

    #[test]
    #[traced_test]
    fn probes_run_in_a_span_naming_the_part() {
        added(false).probes(&served()).expect("built");

        logs_assert(|lines: &[&str]| ran_in_span(lines, "probes"));
    }

    /// Asserts exactly one event says `message`, with `elapsed` and the part `www::Mail`.
    fn timed_event(lines: &[&str], message: &str) -> Result<(), String> {
        match lines
            .iter()
            .filter(|line| line.contains(message))
            .collect::<Vec<_>>()
            .as_slice()
        {
            [line] if line.contains("elapsed=") && line.contains("part=\"www::Mail\"") => Ok(()),
            other => Err(format!(
                "one `{message}` event with `elapsed` and the part, got {other:?}"
            )),
        }
    }

    #[test]
    #[traced_test]
    fn probes_are_logged_with_how_long_building_them_took_and_the_part() {
        added(false).probes(&served()).expect("built");

        logs_assert(|lines: &[&str]| timed_event(lines, "the part's readiness probes are built"));
    }

    #[test]
    #[traced_test]
    fn metrics_are_logged_with_how_long_building_them_took_and_the_part() {
        added(false).metrics(&served()).expect("built");

        logs_assert(|lines: &[&str]| timed_event(lines, "the part's metrics renderers are built"));
    }

    #[test]
    #[traced_test]
    fn the_verifier_is_logged_with_how_long_building_it_took_and_the_part() {
        added(false).verifier(&served(), &()).expect("built");

        logs_assert(|lines: &[&str]| timed_event(lines, "the part's session verifier is built"));
    }

    #[test]
    fn failing_probes_are_part_failed_naming_them() {
        let error = added(true)
            .probes(&served())
            .err()
            .expect("the part refuses");

        assert_part_failed(&error, "probes");
    }

    #[test]
    #[traced_test]
    fn metrics_run_in_a_span_naming_the_part() {
        added(false).metrics(&served()).expect("built");

        logs_assert(|lines: &[&str]| ran_in_span(lines, "metrics"));
    }

    #[test]
    fn failing_metrics_are_part_failed_naming_them() {
        let error = added(true)
            .metrics(&served())
            .err()
            .expect("the part refuses");

        assert_part_failed(&error, "metrics");
    }

    #[test]
    #[traced_test]
    fn verifier_runs_in_a_span_naming_the_part() {
        added(false).verifier(&served(), &()).expect("built");

        logs_assert(|lines: &[&str]| ran_in_span(lines, "verifier"));
    }

    #[test]
    fn a_failing_verifier_is_verifier_unbuilt_naming_it() {
        let error = added(true)
            .verifier(&served(), &())
            .expect_err("the part refuses");

        let AppError::VerifierUnbuilt { given_by, .. } = &error else {
            panic!("expected VerifierUnbuilt, got {error:?}");
        };
        assert_eq!(given_by, "the part www::Mail");
        assert_eq!(error.error_code(), "SERVE_014");
    }

    #[test]
    #[traced_test]
    fn check_runs_in_a_span_naming_the_part() {
        let served = served();
        added(false).check(served.settings()).expect("checked");

        logs_assert(|lines: &[&str]| ran_in_span(lines, "check"));
    }

    #[test]
    fn a_failing_check_is_part_failed_naming_it() {
        let served = served();
        let error = added(true)
            .check(served.settings())
            .expect_err("the part refuses");

        assert_part_failed(&error, "check");
    }
}
