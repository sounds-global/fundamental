//! [`part_surfaces`]: every surface the app's parts run, their own and their background ones.

use std::time::Instant;

use fundamental_core::AnyError;
use fundamental_runtime::Surface;
use tracing::{debug, info, instrument};

use crate::added_part::AddedPart;
use crate::part_surface::PartSurface;
use crate::{AppError, Served};

/// Every surface `parts` run over what the app is `served` with, in the order the parts were
/// added: each part's own [`surfaces`](crate::AppPart::surfaces), then its
/// [`background`](crate::AppPart::background) surfaces over `state`.
///
/// With no `state` built, a part's own surfaces are still built but its background surfaces
/// are not, and that is logged once at debug.
///
/// # Errors
/// Whatever a part's `surfaces` refuses, passed through unchanged, or
/// [`AppError::BackgroundUnbuilt`] naming the first part whose background surfaces cannot be
/// built.
pub(crate) fn part_surfaces<S: 'static>(
    parts: &[AddedPart<S>],
    served: &Served,
    state: Option<&S>,
) -> Result<Vec<PartSurface>, AnyError> {
    if state.is_none() && !parts.is_empty() {
        debug!(
            parts = parts.len(),
            "no state is built, so no part's background surfaces are built over it"
        );
    }
    let mut built = Vec::new();
    for added in parts {
        let own = added.part.surfaces(served)?;
        let over_state = state
            .map(|state| background(added, served, state))
            .transpose()?
            .unwrap_or_default();
        built.extend(own.into_iter().chain(over_state).map(PartSurface::new));
    }
    Ok(built)
}

/// The background surfaces `added` runs over the app's `state`, built in a `background` span
/// naming the part and logged, when there are any, with their names and how long building them
/// took.
///
/// # Errors
/// [`AppError::BackgroundUnbuilt`], naming the part, when they could not be built.
#[instrument(name = "background", skip_all, fields(part = added.name))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's and the event's own expansion; the body is two steps"
)]
fn background<S: 'static>(
    added: &AddedPart<S>,
    served: &Served,
    state: &S,
) -> Result<Vec<Box<dyn Surface>>, AppError> {
    let started = Instant::now();
    let surfaces =
        added
            .part
            .background(served, state)
            .map_err(|source| AppError::BackgroundUnbuilt {
                part: added.name,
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

#[cfg(test)]
mod tests {
    use std::error::Error as StdError;
    use std::fs::write;
    use std::future::pending;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use fundamental_config::AppSettings;
    use fundamental_core::Environment;
    use fundamental_macros::Error;
    use fundamental_runtime::StartFuture;
    use fundamental_server::{Router, ServerConfig};
    use fundamental_sql::SqlConnections;
    use tempfile::tempdir;
    use tracing_test::traced_test;

    use super::*;
    use crate::AppPart;

    /// Why a test part could not build a surface.
    #[derive(Debug, Error)]
    enum PartError {
        #[error(code = "TEST_001", message = "the part's surface could not be built")]
        Refused,
    }

    /// A surface known only by its name; never started here.
    struct Named(&'static str);

    impl Surface for Named {
        fn name(&self) -> &'static str {
            self.0
        }

        fn start(self: Box<Self>) -> StartFuture {
            Box::pin(pending())
        }
    }

    /// What a test part builds: surfaces by name, or a refusal.
    type Builds = Result<Vec<&'static str>, ()>;

    /// A part whose own and background surfaces are given, and which records whether its
    /// `background` was called.
    struct Given {
        own: Builds,
        background: Builds,
        background_called: Arc<AtomicBool>,
    }

    impl Given {
        fn new(own: Builds, background: Builds) -> Self {
            Self {
                own,
                background,
                background_called: Arc::default(),
            }
        }
    }

    impl AppPart<()> for Given {
        fn install(
            &self,
            _served: &Served,
            router: Router<()>,
            server: ServerConfig,
        ) -> Result<(Router<()>, ServerConfig), AnyError> {
            Ok((router, server))
        }

        fn surfaces(&self, _served: &Served) -> Result<Vec<Box<dyn Surface>>, AnyError> {
            built(&self.own)
        }

        fn background(
            &self,
            _served: &Served,
            _state: &(),
        ) -> Result<Vec<Box<dyn Surface>>, AnyError> {
            self.background_called.store(true, Ordering::SeqCst);
            built(&self.background)
        }
    }

    fn built(builds: &Builds) -> Result<Vec<Box<dyn Surface>>, AnyError> {
        match builds {
            Ok(names) => Ok(names
                .iter()
                .map(|name| Box::new(Named(name)) as Box<dyn Surface>)
                .collect()),
            Err(()) => Err(PartError::Refused.into()),
        }
    }

    fn added(name: &'static str, part: Given) -> AddedPart<()> {
        AddedPart {
            name,
            part: Box::new(part),
        }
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

    fn names(surfaces: &[PartSurface]) -> Vec<&'static str> {
        surfaces.iter().map(Surface::name).collect()
    }

    #[test]
    fn no_parts_run_no_surface() {
        let surfaces = part_surfaces::<()>(&[], &served(), Some(&())).expect("built");

        assert!(surfaces.is_empty());
    }

    #[test]
    #[traced_test]
    fn with_no_state_own_surfaces_are_built_and_background_is_never_called() {
        let part = Given::new(Ok(vec!["mailer"]), Ok(vec!["outbox"]));
        let called = Arc::clone(&part.background_called);

        let surfaces = part_surfaces(&[added("www::Mail", part)], &served(), None).expect("built");

        assert_eq!(names(&surfaces), ["mailer"]);
        assert!(!called.load(Ordering::SeqCst), "background is never called");
        assert!(logs_contain(
            "no state is built, so no part's background surfaces are built over it"
        ));
    }

    #[test]
    fn own_surfaces_come_before_background_part_by_part_in_the_order_added() {
        let parts = [
            added(
                "www::Mail",
                Given::new(Ok(vec!["mailer"]), Ok(vec!["outbox"])),
            ),
            added(
                "www::Sessions",
                Given::new(Ok(vec!["sessions"]), Ok(vec!["sweeper", "reaper"])),
            ),
        ];

        let surfaces = part_surfaces(&parts, &served(), Some(&())).expect("built");

        assert_eq!(
            names(&surfaces),
            ["mailer", "outbox", "sessions", "sweeper", "reaper"]
        );
    }

    #[test]
    fn a_part_whose_surfaces_fail_passes_its_error_through_untouched() {
        let parts = [added("www::Mail", Given::new(Err(()), Ok(vec!["outbox"])))];

        let error = part_surfaces(&parts, &served(), Some(&()))
            .err()
            .expect("the part's surfaces cannot be built");

        assert!(error.downcast_ref::<PartError>().is_some(), "{error:?}");
        assert_eq!(error.get().error_code(), "TEST_001");
    }

    #[test]
    fn a_part_whose_background_fails_is_background_unbuilt_naming_it() {
        let parts = [added("www::Mail", Given::new(Ok(vec!["mailer"]), Err(())))];

        let error = part_surfaces(&parts, &served(), Some(&()))
            .err()
            .expect("the part's background surfaces cannot be built");

        let Some(AppError::BackgroundUnbuilt { part, .. }) = error.downcast_ref::<AppError>()
        else {
            panic!("expected BackgroundUnbuilt, got {error:?}");
        };
        assert_eq!(*part, "www::Mail");
        assert_eq!(error.get().error_code(), "SERVE_016");
        assert_eq!(error.get().http_status_code(), 500);
        let cause = StdError::source(error.get()).expect("the cause is kept");
        assert!(cause.to_string().contains("could not be built"), "{cause}");
    }

    #[test]
    #[traced_test]
    fn background_surfaces_are_built_in_a_span_naming_the_part_and_logged() {
        let parts = [added(
            "www::Sessions",
            Given::new(Ok(Vec::new()), Ok(vec!["sweeper"])),
        )];

        part_surfaces(&parts, &served(), Some(&())).expect("built");

        logs_assert(|lines: &[&str]| {
            let built: Vec<_> = lines
                .iter()
                .filter(|line| line.contains("the part's background surfaces are built"))
                .collect();
            match built.as_slice() {
                [line]
                    if line.contains("background{part=\"www::Sessions\"}")
                        && line.contains("surfaces=[\"sweeper\"]")
                        && line.contains("elapsed=") =>
                {
                    Ok(())
                }
                _ => Err(format!(
                    "one event in the part's background span, got {built:?}"
                )),
            }
        });
    }
}
