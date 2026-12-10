//! The apps one `fun dev` runs as servers, and the surfaces they run.

use std::slice::from_ref;

use super::surface_names::surface_names;
use crate::Surface;

/// The apps `fun dev` runs as servers: a set with every surface each declares, or one app with
/// every surface it declares or the subset named.
///
/// A subset is a property of one app, so only [`ServerRun::One`] carries one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ServerRun {
    /// Several apps, each with every surface it declares.
    Set(Vec<String>),
    /// One app; `subset` is the surfaces named, `None` running every surface it declares.
    One {
        app: String,
        subset: Option<Vec<Surface>>,
    },
}

impl ServerRun {
    /// Several apps, each with every surface it declares.
    pub(crate) fn set(apps: Vec<String>) -> Self {
        Self::Set(apps)
    }

    /// One app with the `surfaces` named; none named runs every surface it declares.
    pub(crate) fn one(app: String, surfaces: Vec<Surface>) -> Self {
        Self::One {
            app,
            subset: (!surfaces.is_empty()).then_some(surfaces),
        }
    }

    /// The apps run, in the order named.
    pub(crate) fn apps(&self) -> &[String] {
        match self {
            Self::Set(apps) => apps,
            Self::One { app, .. } => from_ref(app),
        }
    }

    /// The apps whose web bundle is built: each that declares web, by `declares_web`, when web
    /// runs.
    pub(crate) fn web_apps(&self, declares_web: impl Fn(&str) -> bool) -> Vec<String> {
        if !self.runs(Surface::Web) {
            return Vec::new();
        }
        self.apps()
            .iter()
            .filter(|app| declares_web(app))
            .cloned()
            .collect()
    }

    /// The surfaces named, comma-separated, as the section title and `FUNDAMENTAL_SURFACES`
    /// carry them; `None` when every declared surface runs.
    pub(crate) fn surface_list(&self) -> Option<String> {
        self.subset().map(|surfaces| surface_names(surfaces, ","))
    }

    /// The surfaces named, as the spans record them; empty when every declared surface runs.
    pub(crate) fn surfaces(&self) -> &[Surface] {
        self.subset().unwrap_or_default()
    }

    /// The surfaces named; `None` when every declared surface runs.
    fn subset(&self) -> Option<&[Surface]> {
        match self {
            Self::Set(_) => None,
            Self::One { subset, .. } => subset.as_deref(),
        }
    }

    /// Whether `surface` runs where it is declared.
    fn runs(&self, surface: Surface) -> bool {
        self.subset()
            .is_none_or(|surfaces| surfaces.contains(&surface))
    }
}

#[cfg(test)]
mod tests {
    use super::ServerRun;
    use crate::Surface;
    use crate::commands::dev::targets::targets;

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
    }

    #[test]
    fn one_app_alone_builds_no_bundle_when_it_does_not_declare_web() {
        let run = ServerRun::one("main".to_owned(), Vec::new());
        assert!(run.web_apps(|_| false).is_empty());
    }

    #[test]
    fn the_surfaces_named_are_listed_in_their_order() {
        let run = ServerRun::one("main".to_owned(), vec![Surface::Web, Surface::Api]);
        assert_eq!(run.surface_list().as_deref(), Some("web,api"));
    }

    #[test]
    fn one_app_running_every_declared_surface_lists_none() {
        let run = ServerRun::one("main".to_owned(), Vec::new());
        assert_eq!(run.surface_list(), None);
    }

    #[test]
    fn a_set_lists_no_surfaces() {
        let run = ServerRun::set(targets(&["layer0", "main"]));
        assert_eq!(run.surface_list(), None);
    }

    #[test]
    fn the_surfaces_named_are_recorded_in_their_order() {
        let run = ServerRun::one("main".to_owned(), vec![Surface::Web, Surface::Api]);
        assert_eq!(run.surfaces(), [Surface::Web, Surface::Api]);
    }

    #[test]
    fn one_app_running_every_declared_surface_records_none() {
        let run = ServerRun::one("main".to_owned(), Vec::new());
        assert!(run.surfaces().is_empty());
    }

    #[test]
    fn a_set_records_no_surfaces() {
        let run = ServerRun::set(targets(&["layer0", "main"]));
        assert!(run.surfaces().is_empty());
    }

    #[test]
    fn one_app_is_the_only_app_run() {
        let run = ServerRun::one("main".to_owned(), vec![Surface::Web]);
        assert_eq!(run.apps(), targets(&["main"]));
    }

    #[test]
    fn a_set_runs_its_apps_in_the_order_named() {
        let run = ServerRun::set(targets(&["main", "layer0"]));
        assert_eq!(run.apps(), targets(&["main", "layer0"]));
    }
}
