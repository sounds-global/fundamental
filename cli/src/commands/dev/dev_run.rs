//! What one `fun dev <targets>` runs, decided from the manifest before anything starts.

use clap::ValueEnum;
use tracing::{debug, instrument};

use super::server_run::ServerRun;
use super::surface_names::surface_names;
use crate::helpers::Manifest;
use crate::{CliError, CliResult, Surface};

/// The one thing `fun dev` runs for its targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DevRun {
    /// One app's or a set's server surfaces, from one cargo invocation.
    Servers(ServerRun),
    /// One app's native surface, which runs alone under its own tooling's dev loop.
    Native { app: String },
}

impl DevRun {
    /// Resolve `targets` against `manifest`: a set of apps, one app's servers, or one native app.
    ///
    /// No app named falls back to the manifest's sole app.
    ///
    /// # Errors
    /// [`CliError::AppNotFound`] for a target that is neither an app nor a surface,
    /// [`CliError::SurfaceSubsetNeedsOneApp`] for surfaces named with several apps,
    /// [`CliError::NoApps`] or [`CliError::AmbiguousApps`] when no app is named and the manifest
    /// has none or several, [`CliError::SurfaceNotDeclared`] for a surface the app does not
    /// declare, and [`CliError::SurfaceRunsAlone`] for native named with another surface.
    #[instrument(name = "resolve_targets", level = "debug", skip(manifest))]
    pub(crate) fn resolve(manifest: &Manifest, targets: &[String]) -> CliResult<Self> {
        let (apps, surfaces) = split_targets(manifest, targets)?;
        if apps.len() > 1 {
            return set_of(apps, &surfaces);
        }
        let named = apps.into_iter().next();
        let defaulted = named.is_none();
        let app = manifest.resolve_app(named)?;
        one_app(manifest, app, defaulted, surfaces)
    }
}

/// Several apps: a surface subset is a property of one app, so a set runs every declared surface.
#[expect(
    clippy::cognitive_complexity,
    reason = "the span and events expand into branches"
)]
#[instrument(level = "debug")]
fn set_of(apps: Vec<String>, surfaces: &[Surface]) -> CliResult<DevRun> {
    if !surfaces.is_empty() {
        return Err(CliError::SurfaceSubsetNeedsOneApp {
            apps: apps.join(", "),
            surfaces: surface_names(surfaces, ", "),
        });
    }
    debug!(apps = ?apps, "fun dev: running a set of apps with every declared surface");
    Ok(DevRun::Servers(ServerRun::set(apps)))
}

/// One app: every named surface must be declared, and native runs alone.
#[expect(
    clippy::cognitive_complexity,
    reason = "the span and events expand into branches"
)]
#[instrument(level = "debug", skip(manifest))]
fn one_app(
    manifest: &Manifest,
    app: String,
    defaulted: bool,
    surfaces: Vec<Surface>,
) -> CliResult<DevRun> {
    if let Some(surface) = surfaces
        .iter()
        .find(|surface| !manifest.has_surface(&app, **surface))
    {
        return Err(CliError::SurfaceNotDeclared {
            app,
            surface: surface.as_str().to_string(),
        });
    }
    // The native surface is its own process with its own tooling's dev loop, so it runs alone.
    if surfaces.contains(&Surface::Native) {
        if surfaces.len() > 1 {
            return Err(CliError::SurfaceRunsAlone {
                app,
                surface: "native".to_owned(),
            });
        }
        debug!(app = %app, defaulted, "fun dev: running the app's native surface");
        return Ok(DevRun::Native { app });
    }
    debug!(app = %app, defaulted, surfaces = ?surfaces, "fun dev: running the app's servers");
    Ok(DevRun::Servers(ServerRun::one(app, surfaces)))
}

/// Split targets into apps and surfaces; a declared app wins over a same-named surface.
#[instrument(level = "debug", skip(manifest))]
fn split_targets(
    manifest: &Manifest,
    targets: &[String],
) -> CliResult<(Vec<String>, Vec<Surface>)> {
    let mut apps = Vec::new();
    let mut surfaces = Vec::new();
    for target in targets {
        if manifest.has_app(target) {
            apps.push(target.clone());
            continue;
        }
        match Surface::from_str(target, true) {
            Ok(surface) => surfaces.push(surface),
            // A typo here is almost always of an app.
            Err(_) => {
                return Err(CliError::AppNotFound {
                    app: target.clone(),
                });
            }
        }
    }
    Ok((apps, surfaces))
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::{DevRun, split_targets};
    use crate::commands::dev::server_run::ServerRun;
    use crate::commands::dev::targets::targets;
    use crate::helpers::{Manifest, assert_span, logged};
    use crate::{CliError, Surface};

    const TWO_APPS: &str = "[project]\nname = \"acme\"\n\n[apps.layer0]\napi = { port = 16000 }\n\n[apps.main]\nweb = { port = 11001 }\napi = { port = 11002 }\nnative = {}\n";

    fn manifest_with(body: &str) -> (TempDir, Manifest) {
        let tmp = TempDir::new().expect("a temporary directory");
        let path = tmp.path().join("fun.toml");
        write(&path, body).expect("fun.toml written");
        let manifest = Manifest::load(&path).expect("fun.toml loaded");
        (tmp, manifest)
    }

    #[test]
    fn several_apps_run_as_a_set() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let run = DevRun::resolve(&manifest, &targets(&["layer0", "main"])).expect("a run");
        assert_eq!(
            run,
            DevRun::Servers(ServerRun::set(targets(&["layer0", "main"])))
        );
    }

    #[test]
    fn one_app_with_surfaces_runs_those_servers() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let run = DevRun::resolve(&manifest, &targets(&["main", "web", "api"])).expect("a run");
        assert_eq!(
            run,
            DevRun::Servers(ServerRun::one(
                "main".to_owned(),
                vec![Surface::Web, Surface::Api]
            ))
        );
    }

    #[test]
    fn one_app_alone_runs_every_server_it_declares() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let run = DevRun::resolve(&manifest, &targets(&["main"])).expect("a run");
        assert_eq!(
            run,
            DevRun::Servers(ServerRun::one("main".to_owned(), Vec::new()))
        );
    }

    #[test]
    fn no_app_named_falls_back_to_the_sole_app() {
        let (_t, manifest) =
            manifest_with("[project]\nname = \"acme\"\n\n[apps.main]\nweb = { port = 11001 }\n");
        let run = DevRun::resolve(&manifest, &targets(&["web"])).expect("a run");
        assert_eq!(
            run,
            DevRun::Servers(ServerRun::one("main".to_owned(), vec![Surface::Web]))
        );
    }

    #[test]
    fn no_app_named_among_several_is_ambiguous() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let err = DevRun::resolve(&manifest, &[]).expect_err("ambiguous");
        assert!(matches!(err, CliError::AmbiguousApps { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_025");
    }

    #[test]
    fn native_named_alone_runs_the_native_app() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let run = DevRun::resolve(&manifest, &targets(&["main", "native"])).expect("a run");
        assert_eq!(
            run,
            DevRun::Native {
                app: "main".to_owned(),
            }
        );
    }

    #[test]
    fn surfaces_named_with_several_apps_are_refused() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let err = DevRun::resolve(&manifest, &targets(&["layer0", "main", "api"]))
            .expect_err("a subset of a set");
        match &err {
            CliError::SurfaceSubsetNeedsOneApp { apps, surfaces } => {
                assert_eq!((apps.as_str(), surfaces.as_str()), ("layer0, main", "api"));
            }
            other => panic!("expected SurfaceSubsetNeedsOneApp, got {other:?}"),
        }
        assert_eq!(err.error_code(), "CLI_042");
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn a_surface_the_app_does_not_declare_is_refused() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let err = DevRun::resolve(&manifest, &targets(&["layer0", "web"])).expect_err("undeclared");
        match &err {
            CliError::SurfaceNotDeclared { app, surface } => {
                assert_eq!((app.as_str(), surface.as_str()), ("layer0", "web"));
            }
            other => panic!("expected SurfaceNotDeclared, got {other:?}"),
        }
        assert_eq!(err.error_code(), "CLI_027");
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn native_named_with_another_surface_is_refused() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let err = DevRun::resolve(&manifest, &targets(&["main", "native", "web"]))
            .expect_err("native runs alone");
        match &err {
            CliError::SurfaceRunsAlone { app, surface } => {
                assert_eq!((app.as_str(), surface.as_str()), ("main", "native"));
            }
            other => panic!("expected SurfaceRunsAlone, got {other:?}"),
        }
        assert_eq!(err.error_code(), "CLI_029");
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn resolving_is_a_span_naming_the_targets() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let (run, logs) = logged(|| DevRun::resolve(&manifest, &targets(&["main", "web"])));
        run.expect("a run");
        assert_span(
            &logs,
            "resolve_targets",
            &[("targets", "[\"main\", \"web\"]")],
        );
    }

    #[test]
    fn a_set_refused_for_its_surfaces_is_a_span_naming_its_apps_and_surfaces() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let (run, logs) =
            logged(|| DevRun::resolve(&manifest, &targets(&["layer0", "main", "api"])));
        let err = run.expect_err("a subset of a set");
        assert!(
            matches!(err, CliError::SurfaceSubsetNeedsOneApp { .. }),
            "{err:?}"
        );
        assert_span(
            &logs,
            "set_of",
            &[("apps", "[\"layer0\", \"main\"]"), ("surfaces", "[Api]")],
        );
    }

    #[test]
    fn one_app_refused_for_its_surfaces_is_a_span_naming_the_app_and_its_surfaces() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let (run, logs) =
            logged(|| DevRun::resolve(&manifest, &targets(&["main", "native", "web"])));
        let err = run.expect_err("native runs alone");
        assert!(matches!(err, CliError::SurfaceRunsAlone { .. }), "{err:?}");
        assert_span(
            &logs,
            "one_app",
            &[
                ("app", "\"main\""),
                ("defaulted", "false"),
                ("surfaces", "[Native, Web]"),
            ],
        );
    }

    #[test]
    fn the_sole_app_taken_by_default_is_a_span_saying_so() {
        let (_t, manifest) =
            manifest_with("[project]\nname = \"acme\"\n\n[apps.main]\nweb = { port = 11001 }\n");
        let (run, logs) = logged(|| DevRun::resolve(&manifest, &targets(&["api"])));
        let err = run.expect_err("undeclared");
        assert!(
            matches!(err, CliError::SurfaceNotDeclared { .. }),
            "{err:?}"
        );
        assert_span(
            &logs,
            "one_app",
            &[
                ("app", "\"main\""),
                ("defaulted", "true"),
                ("surfaces", "[Api]"),
            ],
        );
    }

    #[test]
    fn targets_split_into_apps_and_surfaces_against_the_manifest() {
        let (_t, manifest) = manifest_with(TWO_APPS);
        let (apps, surfaces) = split_targets(&manifest, &targets(&["main", "web"])).expect("split");
        assert_eq!(apps, targets(&["main"]));
        assert_eq!(surfaces, vec![Surface::Web]);

        let (apps, surfaces) =
            split_targets(&manifest, &targets(&["layer0", "main"])).expect("split");
        assert_eq!(apps.len(), 2);
        assert!(surfaces.is_empty());
    }

    #[test]
    fn splitting_targets_is_a_span_naming_the_targets() {
        let (_t, manifest) =
            manifest_with("[project]\nname = \"acme\"\n\n[apps.main]\nweb = { port = 11001 }\n");
        let (split, logs) = logged(|| split_targets(&manifest, &targets(&["main", "web"])));
        split.expect("split");
        assert_span(
            &logs,
            "split_targets",
            &[("targets", "[\"main\", \"web\"]")],
        );
    }

    #[test]
    fn an_app_named_like_a_surface_is_still_the_app() {
        let (_t, manifest) =
            manifest_with("[project]\nname = \"acme\"\n\n[apps.web]\napi = { port = 16000 }\n");
        let (apps, surfaces) = split_targets(&manifest, &targets(&["web"])).expect("split");
        assert_eq!(apps, targets(&["web"]));
        assert!(surfaces.is_empty());
    }

    #[test]
    fn a_target_that_is_neither_is_a_typed_error() {
        let (_t, manifest) =
            manifest_with("[project]\nname = \"acme\"\n\n[apps.main]\nweb = { port = 11001 }\n");
        let err = split_targets(&manifest, &targets(&["layer9"])).expect_err("unknown");
        assert!(matches!(err, CliError::AppNotFound { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_009");
    }
}
