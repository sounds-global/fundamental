//! The [`ProjectPlan`] describing exactly what to scaffold.

use std::path::PathBuf;

use super::AppSurfaces;
use crate::Surface;
use crate::engine::Engine;
use crate::helpers::{
    AppDomains, DomainCargoFeature, DomainContent, DomainCrate, ScaffoldedContents, WorkerSample,
    sanitize_crate_name,
};
use crate::typedb::TypedbApp;

pub(crate) const DEFAULT_APP: &str = "main";
pub(crate) const DEFAULT_SOCKET_PORT: u16 = 9000;
pub(crate) const DEFAULT_API_PORT: u16 = 16001;
pub(crate) const DEFAULT_WEB_PORT: u16 = 11001;
pub(crate) const DEFAULT_SYNC_PORT: u16 = 9100;

/// A fully-resolved description of the project to generate, the generator's single input.
#[expect(clippy::struct_excessive_bools, reason = "readability baseline")]
pub(crate) struct ProjectPlan {
    /// As typed, already validated.
    pub name: String,
    /// Its directory under `apps/` and its `[apps.<name>]` key.
    pub app_name: String,
    /// `app_name` as the app crate's package identifier.
    pub app_crate_name: String,
    pub path: PathBuf,
    pub worker: bool,
    pub socket: bool,
    pub socket_port: u16,
    pub api: bool,
    pub api_port: u16,
    pub web: bool,
    pub web_port: u16,
    pub sync: bool,
    pub sync_port: u16,
    pub native: bool,
    /// Tailwind for the web surface: `styles/input.css`, a `css_command`, and a stylesheet link.
    pub tailwind: bool,
    /// The engines to wire up (config and crate feature only): none, YSQL, YCQL or both.
    pub databases: Vec<Engine>,
    /// The slice store's backend when several are wired; `None` defaults it (YSQL when present).
    pub sync_store: Option<Engine>,
    /// The domain crates the app depends on; `fun new` scaffolds the first.
    pub domains: AppDomains,
    /// What the domain `fun new` scaffolds is set up for, each once, in module order, with
    /// whether its `events` module starts with the worker's sample.
    pub contents: ScaffoldedContents,
    /// The features apps outside the plan ask of the scaffolded domain: those of the apps
    /// `fun add domain --app` adds it to. The domain is written with them, as with the plan's own.
    pub asked_features: Vec<DomainCargoFeature>,
    /// The domains the scaffolded domain depends on: those `fun add domain --on` names, each
    /// once. Its `Cargo.toml` is written taking each through the workspace.
    pub bases: Vec<DomainCrate>,
}

impl ProjectPlan {
    /// A plan for the validated name, path and surfaces, whose app depends on each of `domains`:
    /// app [`DEFAULT_APP`] and no database.
    pub(crate) fn new(
        name: &str,
        path: PathBuf,
        surfaces: &[Surface],
        domains: AppDomains,
    ) -> Self {
        Self {
            name: name.to_string(),
            app_name: DEFAULT_APP.to_string(),
            app_crate_name: sanitize_crate_name(DEFAULT_APP),
            path,
            worker: surfaces.contains(&Surface::Worker),
            socket: surfaces.contains(&Surface::Socket),
            socket_port: DEFAULT_SOCKET_PORT,
            api: surfaces.contains(&Surface::Api),
            api_port: DEFAULT_API_PORT,
            web: surfaces.contains(&Surface::Web),
            web_port: DEFAULT_WEB_PORT,
            sync: surfaces.contains(&Surface::Sync),
            sync_port: DEFAULT_SYNC_PORT,
            native: surfaces.contains(&Surface::Native),
            tailwind: false,
            databases: Vec::new(),
            sync_store: None,
            domains,
            contents: ScaffoldedContents::default(),
            asked_features: Vec::new(),
            bases: Vec::new(),
        }
    }

    /// The domain crate `fun new` scaffolds: the first of the plan's domains.
    pub(crate) fn scaffolded_domain(&self) -> &DomainCrate {
        self.domains.first()
    }

    /// The features the app's crates ask of each of its domains: `server` for any app, `sync-server`
    /// for a sync server, `device` for its browser or native bundle, and `events` for a worker,
    /// whose handlers take the messages a domain's `events` module declares.
    pub(crate) fn domain_features(&self) -> Vec<DomainCargoFeature> {
        let mut features = Vec::new();
        if self.has_app() {
            features.push(DomainCargoFeature::Server);
        }
        if self.sync {
            features.push(DomainCargoFeature::SyncServer);
            if self.is_web_shaped() {
                features.push(DomainCargoFeature::Device);
            }
        }
        if self.worker {
            features.push(DomainCargoFeature::Events);
        }
        features
    }

    /// The names of [`Self::domain_features`], as a non-web app's dependency line on a domain
    /// asks for them.
    pub(crate) fn dependency_features(&self) -> Vec<&'static str> {
        self.domain_features()
            .into_iter()
            .map(DomainCargoFeature::name)
            .collect()
    }

    /// Set the features apps outside the plan ask of the scaffolded domain.
    #[must_use]
    pub(crate) fn with_asked_features(mut self, features: Vec<DomainCargoFeature>) -> Self {
        self.asked_features = features;
        self
    }

    /// Set the domains the scaffolded domain depends on, as given: [`PlanResolver::domain_bases`]
    /// already names each once.
    ///
    /// [`PlanResolver::domain_bases`]: super::PlanResolver::domain_bases
    #[must_use]
    pub(crate) fn with_bases(mut self, bases: Vec<DomainCrate>) -> Self {
        self.bases = bases;
        self
    }

    /// Set what the scaffolded domain is set up for: `contents`, with what the plan's worker
    /// needs of it, as [`WorkerSample::scaffold`] says.
    #[must_use]
    pub(crate) fn with_contents(mut self, contents: Vec<DomainContent>) -> Self {
        self.contents = WorkerSample::scaffold(contents, self.worker);
        self
    }

    #[must_use]
    pub(crate) fn with_sync_store(mut self, engine: Option<Engine>) -> Self {
        self.sync_store = engine;
        self
    }

    #[must_use]
    pub(crate) fn with_tailwind(mut self, tailwind: bool) -> Self {
        self.tailwind = tailwind;
        self
    }

    /// Set the app name and derive its crate identifier.
    #[must_use]
    pub(crate) fn with_app(mut self, app: &str) -> Self {
        self.app_name = app.to_string();
        self.app_crate_name = sanitize_crate_name(app);
        self
    }

    #[must_use]
    pub(crate) fn with_socket_port(mut self, port: u16) -> Self {
        self.socket_port = port;
        self
    }

    #[must_use]
    pub(crate) fn with_databases(mut self, databases: Vec<Engine>) -> Self {
        self.databases = databases;
        self
    }

    /// Whether the scaffolded domain starts with the registry of its TypeDB models: it holds
    /// models, and the plan wires TypeDB.
    pub(crate) fn has_typedb_registry(&self) -> bool {
        self.databases.contains(&Engine::TypeDb)
            && self.contents.as_slice().contains(&DomainContent::Models)
    }

    /// The TypeDB wiring of the plan's app: `Some` when the plan wires TypeDB and the app runs on
    /// a server, which a native-only app does not. It lists the scaffolded domain's registry
    /// when the plan writes one.
    pub(crate) fn typedb_app(&self) -> Option<TypedbApp> {
        let serves = self.web || (self.has_app() && !self.native);
        if !serves || !self.databases.contains(&Engine::TypeDb) {
            return None;
        }
        let registries = if self.has_typedb_registry() {
            vec![TypedbApp::registry_of(self.scaffolded_domain())]
        } else {
            Vec::new()
        };
        let wiring = TypedbApp::new(&self.app_name, &self.app_crate_name, self.is_web_shaped());
        Some(wiring.with_registries(registries))
    }

    /// Whether any runtime surface was selected (otherwise: domain-only).
    pub(crate) fn has_app(&self) -> bool {
        self.worker || self.socket || self.api || self.web || self.sync || self.native
    }

    /// A wasm library beside `pages/`: a web app, or a native app whose webview runs the same bundle.
    pub(crate) fn is_web_shaped(&self) -> bool {
        self.web || self.native
    }

    /// A web app's islands live in `apps/<app>/islands/`, unless it syncs or runs native.
    pub(crate) fn has_islands_crate(&self) -> bool {
        self.web && !self.sync && !self.native
    }

    /// The app crate plus, for a native app, its `native` crate and `hooks`; shared by `fun new` and `fun add app`.
    pub(crate) fn workspace_members(&self) -> Vec<String> {
        let app = &self.app_name;
        let mut members = Vec::new();
        if self.has_app() {
            members.push(format!("apps/{app}"));
        }
        if self.has_islands_crate() {
            members.push(format!("apps/{app}/islands"));
        }
        if self.native {
            members.push(format!("apps/{app}/native"));
            members.push(format!("apps/{app}/native/hooks"));
        }
        members
    }

    /// The app's surfaces and domains, as its surface handlers are rendered from them.
    pub(crate) fn app_surfaces(&self) -> AppSurfaces<'_> {
        AppSurfaces::new(self.surfaces(), &self.domains)
    }

    pub(crate) fn surfaces(&self) -> Vec<Surface> {
        let flags = [
            (self.worker, Surface::Worker),
            (self.socket, Surface::Socket),
            (self.api, Surface::Api),
            (self.web, Surface::Web),
            (self.sync, Surface::Sync),
            (self.native, Surface::Native),
        ];
        flags
            .into_iter()
            .filter_map(|(present, surface)| present.then_some(surface))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(name: &str, surfaces: &[Surface]) -> ProjectPlan {
        ProjectPlan::new(name, PathBuf::from(name), surfaces, AppDomains::single())
    }

    #[test]
    fn a_web_plans_app_surfaces_are_a_web_apps() {
        let plan = plan("shop", &[Surface::Api, Surface::Web]);
        let surfaces = plan.app_surfaces();
        assert!(surfaces.web());
    }

    #[test]
    fn a_non_web_plans_app_surfaces_are_not_a_web_apps() {
        let plan = plan("shop", &[Surface::Api, Surface::Worker]);
        let surfaces = plan.app_surfaces();
        assert!(!surfaces.web());
    }

    #[test]
    fn a_plans_app_surfaces_serve_the_plans_surfaces() {
        let plan = plan("shop", &[Surface::Worker, Surface::Sync]);
        let surfaces = plan.app_surfaces();
        assert!(
            surfaces.has(Surface::Worker) && surfaces.has(Surface::Sync),
            "{surfaces:?}"
        );
        assert!(!surfaces.has(Surface::Api), "{surfaces:?}");
    }

    #[test]
    fn a_plans_app_surfaces_hold_the_plans_domains() {
        let domains = AppDomains::scaffolded_as(&["shared", "billing"]);
        let plan = ProjectPlan::new("acme", PathBuf::from("acme"), &[Surface::Api], domains);
        assert_eq!(plan.app_surfaces().domains(), &plan.domains);
    }

    #[test]
    fn hyphens_become_underscores_in_the_app_crate_name() {
        let plan = plan("my-app", &[Surface::Worker]).with_app("my-svc");
        assert_eq!(plan.app_crate_name, "my_svc");
        assert_eq!(plan.name, "my-app");
    }

    #[test]
    fn the_plan_holds_the_domain_it_was_given() {
        let plan = plan("my-app", &[]);
        assert_eq!(plan.domains, AppDomains::single());
    }

    #[test]
    fn the_domain_fun_new_scaffolds_is_the_first_of_the_plans() {
        let domains = AppDomains::scaffolded_as(&["shared", "billing"]);
        let plan = ProjectPlan::new("acme", PathBuf::from("acme"), &[], domains);
        assert_eq!(
            plan.scaffolded_domain(),
            &DomainCrate::scaffolded_as("shared")
        );
    }

    #[test]
    fn no_surfaces_is_domain_only() {
        let plan = plan("acme", &[]);
        assert!(!plan.has_app());
        assert!(!plan.worker);
        assert!(!plan.socket);
    }

    #[test]
    fn surface_flags_track_the_selection() {
        let plan = plan("acme", &[Surface::Socket]);
        assert!(plan.has_app());
        assert!(plan.socket);
        assert!(!plan.worker);
    }

    #[test]
    fn defaults_are_the_main_app_on_the_default_port_with_no_database() {
        let plan = plan("acme", &[Surface::Socket]);
        assert_eq!(plan.app_name, "main");
        assert_eq!(plan.app_crate_name, "main");
        assert_eq!(plan.socket_port, DEFAULT_SOCKET_PORT);
        assert!(plan.databases.is_empty());
    }

    #[test]
    fn a_plan_carries_the_bases_it_is_given_in_their_order() {
        let shared = DomainCrate::scaffolded_as("shared");
        let ledger = DomainCrate::scaffolded_as("ledger");
        let plan = plan("acme", &[]).with_bases(vec![shared.clone(), ledger.clone()]);
        assert_eq!(plan.bases, [shared, ledger]);
    }

    #[test]
    fn a_plan_has_no_bases_until_given_some() {
        assert!(plan("acme", &[]).bases.is_empty());
    }

    #[test]
    fn builders_override_app_port_and_databases() {
        let plan = plan("acme", &[Surface::Socket])
            .with_app("billing-svc")
            .with_socket_port(8080)
            .with_databases(vec![Engine::SqlDb, Engine::CqlDb]);
        assert_eq!(plan.app_name, "billing-svc");
        assert_eq!(plan.app_crate_name, "billing_svc");
        assert_eq!(plan.socket_port, 8080);
        assert_eq!(plan.databases, vec![Engine::SqlDb, Engine::CqlDb]);
    }

    #[test]
    fn a_web_app_registers_its_islands_crate() {
        let plan = plan("acme", &[Surface::Web]).with_app("www");
        assert_eq!(
            plan.workspace_members(),
            vec!["apps/www".to_string(), "apps/www/islands".to_string()]
        );
    }

    #[test]
    fn a_syncing_or_native_app_keeps_its_islands_in_the_app_crate() {
        for surfaces in [
            vec![Surface::Web, Surface::Sync],
            vec![Surface::Web, Surface::Native],
        ] {
            let plan = plan("acme", &surfaces).with_app("www");
            assert!(!plan.has_islands_crate(), "{surfaces:?}");
        }
    }

    #[test]
    fn workspace_members_registers_native_and_its_hooks() {
        let plan = plan("acme", &[Surface::Native]).with_app("desk");
        assert_eq!(
            plan.workspace_members(),
            vec![
                "apps/desk".to_string(),
                "apps/desk/native".to_string(),
                "apps/desk/native/hooks".to_string(),
            ]
        );
    }
}
