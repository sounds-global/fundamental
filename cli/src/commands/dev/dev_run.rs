//! What one `fun dev <targets>` runs, decided from the manifest before anything starts.

use clap::ValueEnum;
use tracing::{debug, instrument};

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

/// The apps `fun dev` runs as servers: a set with every surface each declares, or one app with
/// every surface it declares or the subset named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ServerRun {
    apps: Vec<String>,
    /// The surfaces named for the sole app of `apps`; `None` runs every surface declared.
    subset: Option<Vec<Surface>>,
}

impl ServerRun {
    /// Several apps, each with every surface it declares.
    pub(crate) fn set(apps: Vec<String>) -> Self {
        Self { apps, subset: None }
    }

    /// One app with the `surfaces` named; none named runs every surface it declares.
    pub(crate) fn one(app: String, surfaces: Vec<Surface>) -> Self {
        Self {
            apps: vec![app],
            subset: (!surfaces.is_empty()).then_some(surfaces),
        }
    }

    /// The apps run, in the order named.
    pub(crate) fn apps(&self) -> &[String] {
        &self.apps
    }

    /// The surfaces named; empty when every declared surface runs.
    pub(crate) fn surfaces(&self) -> &[Surface] {
        self.subset.as_deref().unwrap_or_default()
    }

    /// The apps whose web bundle is built: each that declares web, by `declares_web`, when web
    /// runs.
    pub(crate) fn web_apps(&self, declares_web: impl Fn(&str) -> bool) -> Vec<String> {
        if !self.runs(Surface::Web) {
            return Vec::new();
        }
        self.apps
            .iter()
            .filter(|app| declares_web(app))
            .cloned()
            .collect()
    }

    /// The surfaces named, comma-separated, as the section title and `FUNDAMENTAL_SURFACES`
    /// carry them; `None` when every declared surface runs.
    pub(crate) fn surface_list(&self) -> Option<String> {
        self.subset.as_ref().map(|surfaces| {
            surfaces
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(",")
        })
    }

    /// Whether `surface` runs where it is declared.
    fn runs(&self, surface: Surface) -> bool {
        self.subset
            .as_ref()
            .is_none_or(|surfaces| surfaces.contains(&surface))
    }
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
fn set_of(apps: Vec<String>, surfaces: &[Surface]) -> CliResult<DevRun> {
    if !surfaces.is_empty() {
        return Err(CliError::SurfaceSubsetNeedsOneApp {
            apps: apps.join(", "),
            surfaces: surfaces
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        });
    }
    debug!(apps = ?apps, "fun dev: running a set of apps with every declared surface");
    Ok(DevRun::Servers(ServerRun::set(apps)))
}

/// One app: every named surface must be declared, and native runs alone.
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

    use super::{DevRun, ServerRun, split_targets};
    use crate::helpers::{Manifest, logged};
    use crate::{CliError, Surface};

    const TWO_APPS: &str = "[project]\nname = \"acme\"\n\n[apps.layer0]\napi = { port = 16000 }\n\n[apps.main]\nweb = { port = 11001 }\napi = { port = 11002 }\nnative = {}\n";

    fn manifest_with(body: &str) -> (TempDir, Manifest) {
        let tmp = TempDir::new().expect("a temporary directory");
        let path = tmp.path().join("fun.toml");
        write(&path, body).expect("fun.toml written");
        let manifest = Manifest::load(&path).expect("fun.toml loaded");
        (tmp, manifest)
    }

    fn targets(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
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
        assert!(
            logs.contains("resolve_targets{targets=[\"main\", \"web\"]}"),
            "{logs}"
        );
    }

    #[test]
    fn a_set_builds_the_bundle_of_each_app_declaring_web() {
        let run = ServerRun::set(targets(&["layer0", "main"]));
        assert_eq!(run.web_apps(|app| app == "main"), targets(&["main"]));
    }

    #[test]
    fn one_app_with_web_named_builds_its_bundle() {
        let run = ServerRun::one("main".to_owned(), vec![Surface::Api, Surface::Web]);
        assert_eq!(run.web_apps(|_| true), targets(&["main"]));
    }

    #[test]
    fn one_app_without_web_named_builds_no_bundle() {
        let run = ServerRun::one("main".to_owned(), vec![Surface::Api]);
        assert!(run.web_apps(|_| true).is_empty());
    }

    #[test]
    fn one_app_alone_builds_its_bundle_when_it_declares_web() {
        let run = ServerRun::one("main".to_owned(), Vec::new());
        assert_eq!(run.web_apps(|_| true), targets(&["main"]));
        assert!(run.web_apps(|_| false).is_empty());
    }

    #[test]
    fn the_surfaces_named_are_listed_in_their_order() {
        let run = ServerRun::one("main".to_owned(), vec![Surface::Web, Surface::Api]);
        assert_eq!(run.surface_list().as_deref(), Some("web,api"));
        assert_eq!(run.surfaces(), [Surface::Web, Surface::Api]);
    }

    #[test]
    fn every_declared_surface_running_lists_none() {
        assert_eq!(
            ServerRun::one("main".to_owned(), Vec::new()).surface_list(),
            None
        );
        let set = ServerRun::set(targets(&["layer0", "main"]));
        assert_eq!(set.surface_list(), None);
        assert!(set.surfaces().is_empty());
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
        assert!(
            logs.contains("split_targets{targets=[\"main\", \"web\"]}"),
            "{logs}"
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
