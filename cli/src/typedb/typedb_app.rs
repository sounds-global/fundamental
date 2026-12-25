//! [`TypedbApp`]: what an app that stores models in TypeDB has beside its surfaces.

use std::path::{Path, PathBuf};

use tracing::{debug, instrument};

use super::SchemaRegistries;
use crate::CliResult;
use crate::helpers::{CrateManifest, DomainCrate, FeatureListGrowth};

/// The `fundamental` features the app's TypeDB wiring needs: the driver, the migrate binary's
/// commands, and the telemetry the migrate binary boots.
const FEATURES: [&str; 3] = ["typeql", "migrator", "observability"];

/// The crate feature a web app's server build is gated on.
const SSR: &str = "ssr";

/// The TypeDB wiring of one app, as `fun new`, `fun add app` and
/// `fun add migrations --engine typeql` all write it: the `typedb` module (schema, migrations,
/// connection), the migrate binary, and the test `fun migrate generate` runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypedbApp {
    app: String,
    crate_name: String,
    web: bool,
    registries: Vec<String>,
}

impl TypedbApp {
    /// The wiring of the app `app`, whose crate is `crate_name`; `web` when its library also
    /// builds for the browser, so everything here is of its server build only.
    pub(crate) fn new(app: &str, crate_name: &str, web: bool) -> Self {
        Self {
            app: app.to_owned(),
            crate_name: crate_name.replace('-', "_"),
            web,
            registries: Vec::new(),
        }
    }

    /// The path an app names the `register` function of `domain`'s models by.
    pub(crate) fn registry_of(domain: &DomainCrate) -> String {
        format!("{}::models::typedb::register", domain.crate_name())
    }

    /// The wiring of the app at `app_dir`, read from its `manifest`: a web app is one with an
    /// `ssr` feature. It lists the registry of each of `domains` that has one under `root`.
    pub(crate) fn of_existing<'d>(
        app: &str,
        manifest: &CrateManifest,
        root: &Path,
        domains: impl IntoIterator<Item = &'d DomainCrate>,
    ) -> Self {
        let registries = domains
            .into_iter()
            .filter(|domain| {
                domain
                    .dir_under(root)
                    .join("src")
                    .join("models")
                    .join("typedb.rs")
                    .is_file()
            })
            .map(Self::registry_of)
            .collect();
        let web = manifest.feature_entries(SSR).is_some();
        Self::new(app, manifest.package_name().unwrap_or(app), web).with_registries(registries)
    }

    /// The same wiring with `registries` listed from the start, each the path of a model
    /// crate's `register` function.
    pub(crate) fn with_registries(mut self, registries: Vec<String>) -> Self {
        self.registries = registries;
        self
    }

    /// The path of the `typedb` module under `app_dir`.
    pub(crate) fn module_path(app_dir: &Path) -> PathBuf {
        app_dir.join("src").join("typedb.rs")
    }

    /// The files of the wiring under `app_dir`, each with its source.
    pub(crate) fn files(&self, app_dir: &Path) -> Vec<(PathBuf, String)> {
        vec![
            (Self::module_path(app_dir), self.module_rs()),
            (
                app_dir.join("src").join("bin").join("migrate.rs"),
                self.migrate_rs(),
            ),
            (
                app_dir.join("tests").join("migrations.rs"),
                self.migrations_test_rs(),
            ),
        ]
    }

    /// The crate feature the `typedb` module is declared behind in the app's `src/lib.rs`:
    /// `ssr` for a web app, none otherwise.
    pub(crate) const fn gate(&self) -> Option<&'static str> {
        if self.web { Some(SSR) } else { None }
    }

    /// The lines that declare the `typedb` module in the app's `src/lib.rs`.
    pub(crate) fn declaration(&self) -> String {
        let gate = self
            .gate()
            .map(|feature| format!("#[cfg(feature = \"{feature}\")]\n"))
            .unwrap_or_default();
        format!(
            "\n/// The app's TypeDB database: its schema, its migrations and its connection.\n\
             {gate}pub mod typedb;\n"
        )
    }

    /// Gives the app's manifest what the wiring needs: `fundamental`'s features and `tokio`,
    /// and for a web app the migrate binary and the migrations test as targets of its server
    /// build. `tokio` comes from the workspace when `tokio_from_workspace`.
    ///
    /// # Errors
    /// What [`CrateManifest`] refuses of a manifest whose tables are not tables, or that does
    /// not depend on `fundamental`.
    #[instrument(skip(self, manifest), fields(app = %self.app, web = self.web))]
    pub(crate) fn amend(
        &self,
        manifest: &mut CrateManifest,
        tokio_from_workspace: bool,
    ) -> CliResult<()> {
        if self.web {
            return amend_server_build(manifest);
        }
        for feature in FEATURES {
            manifest.ensure_dependency_feature(
                "fundamental",
                feature,
                FeatureListGrowth::Appended,
            )?;
        }
        if tokio_from_workspace {
            manifest.ensure_workspace_dependency("tokio")?;
        } else {
            manifest.ensure_dependency("tokio", "1", &["rt-multi-thread", "macros"])?;
        }
        Ok(())
    }

    /// The app's `src/typedb.rs`.
    fn module_rs(&self) -> String {
        format!(
            "//! The app's TypeDB database: the schema of its models, their migrations, and its connection.\n\
             //!\n\
             //! `fun generate model <Name> --db typeql` registers a model in its crate's\n\
             //! `models::typedb`, and lists that registry in `REGISTRIES`. `fun migrate generate <name>`\n\
             //! then writes the migration that makes the models, under `migrations/typeql/`.\n\n\
             use fundamental::typeql::migration::{{TypeqlMigrations, TypeqlSchema}};\n\
             use fundamental::typeql::{{TypeqlConnections, TypeqlPool}};\n\
             use fundamental::{{AnyError, AppSettings}};\n\n\
             /// The registry of each crate whose TypeDB models this app stores.\n\
             {registries}\n\n\
             /// Every TypeDB model of the app: what its migrations are generated from.\n\
             pub fn schema() -> TypeqlSchema {{\n\
             \x20   REGISTRIES\n\
             \x20       .iter()\n\
             \x20       .fold(TypeqlSchema::new(), |schema, register| register(schema))\n\
             }}\n\n\
             /// The schema with the migration files generated from it, under the app's `migrations/`.\n\
             pub fn migrations() -> TypeqlMigrations {{\n\
             \x20   TypeqlMigrations::new(schema(), concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/migrations\"))\n\
             }}\n\n\
             /// Connects the database `[apps.{app}.database.typeql]` configures in `fun.toml`.\n\
             ///\n\
             /// A database whose credentials Vault leases needs the Vault client in place of `None`.\n\
             ///\n\
             /// # Errors\n\
             /// When the settings configure no TypeDB database, or its server refuses the connection.\n\
             pub async fn connect(settings: &AppSettings) -> Result<TypeqlPool, AnyError> {{\n\
             \x20   let database = &settings.config().database;\n\
             \x20   let connections =\n\
             \x20       TypeqlConnections::from_settings(database, settings.environment(), None).await?;\n\
             \x20   Ok(connections.pool_for_domain(\"default\")?)\n\
             }}\n",
            registries = SchemaRegistries::declaration(&self.registries),
            app = self.app,
        )
    }

    /// The app's `src/bin/migrate.rs`.
    fn migrate_rs(&self) -> String {
        // In the order `rustfmt` sorts them, which the crate's name decides.
        let mut imports = [
            "use fundamental::db::migration::MigrationGuard;\n".to_owned(),
            format!("use {}::typedb::{{connect, schema}};\n", self.crate_name),
        ];
        imports.sort();
        format!(
            "//! The app's migration runner: `fun migrate apply`, `status`, `check` and `verify`.\n\n\
             {imports}\n\
             fundamental::migrate_main! {{\n\
             \x20   app = \"{app}\",\n\
             \x20   migrations_dir = \"apps/{app}/migrations\",\n\
             \x20   guard = MigrationGuard::unenforced(),\n\
             \x20   typeql = (connect(app).await?, schema),\n\
             }}\n",
            imports = imports.concat(),
            app = self.app,
        )
    }

    /// The app's `tests/migrations.rs`.
    fn migrations_test_rs(&self) -> String {
        format!(
            "//! The TypeDB models are their migrations: this fails when a model changed and no\n\
             //! migration under `migrations/typeql/` says so.\n\
             //!\n\
             //! `fun migrate generate <name>` runs it to write that migration.\n\n\
             #[test]\n\
             fn the_models_are_their_migrations() {{\n\
             \x20   {crate_name}::typedb::migrations().the_models_are_their_migrations();\n\
             }}\n",
            crate_name = self.crate_name,
        )
    }
}

/// Gives a web app's manifest the wiring as part of its server build: the features under `ssr`,
/// and the migrate binary and migrations test as targets that build only with it.
fn amend_server_build(manifest: &mut CrateManifest) -> CliResult<()> {
    for feature in FEATURES {
        manifest.ensure_crate_feature(
            SSR,
            &format!("fundamental/{feature}"),
            FeatureListGrowth::Appended,
        )?;
    }
    manifest.ensure_target("bin", "migrate", "src/bin/migrate.rs", &[SSR])?;
    manifest.ensure_target("test", "migrations", "tests/migrations.rs", &[SSR])?;
    debug!("the wiring is of the web app's server build");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(body: &str) -> CrateManifest {
        CrateManifest::parse(Path::new("apps/main/Cargo.toml"), body).unwrap()
    }

    fn files(app: &TypedbApp) -> Vec<(String, String)> {
        app.files(Path::new("apps/main"))
            .into_iter()
            .map(|(path, source)| (path.display().to_string(), source))
            .collect()
    }

    #[test]
    fn the_wiring_is_a_module_a_migrate_binary_and_the_migrations_test() {
        let written = files(&TypedbApp::new("main", "acme_main", false));
        let paths: Vec<&str> = written.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "apps/main/src/typedb.rs",
                "apps/main/src/bin/migrate.rs",
                "apps/main/tests/migrations.rs"
            ]
        );
        for (path, source) in &written {
            syn::parse_file(source).unwrap_or_else(|error| panic!("{path}: {error}"));
        }
    }

    #[test]
    fn the_module_starts_with_no_registry_and_folds_them_into_the_schema() {
        let written = files(&TypedbApp::new("main", "acme_main", false));
        let module = &written[0].1;
        assert!(
            module.contains("const REGISTRIES: &[fn(TypeqlSchema) -> TypeqlSchema] = &[];\n"),
            "{module}"
        );
        assert!(
            module.contains(".fold(TypeqlSchema::new(), |schema, register| register(schema))"),
            "{module}"
        );
        assert!(module.contains("`[apps.main.database.typeql]`"), "{module}");
    }

    #[test]
    fn registries_known_from_the_start_are_listed() {
        let app = TypedbApp::new("main", "acme_main", false).with_registries(vec![
            TypedbApp::registry_of(&DomainCrate::scaffolded_as("acme")),
        ]);
        let module = &files(&app)[0].1;
        assert!(
            module.contains("= &[domain_acme::models::typedb::register];\n"),
            "{module}"
        );
    }

    #[test]
    fn the_migrate_binary_runs_the_apps_schema_from_the_apps_migrations() {
        let written = files(&TypedbApp::new("shop", "acme-shop", false));
        assert_eq!(
            written[1].1,
            "//! The app's migration runner: `fun migrate apply`, `status`, `check` and `verify`.\n\n\
             use acme_shop::typedb::{connect, schema};\n\
             use fundamental::db::migration::MigrationGuard;\n\n\
             fundamental::migrate_main! {\n\
             \x20   app = \"shop\",\n\
             \x20   migrations_dir = \"apps/shop/migrations\",\n\
             \x20   guard = MigrationGuard::unenforced(),\n\
             \x20   typeql = (connect(app).await?, schema),\n\
             }\n"
        );
    }

    #[test]
    fn the_migrations_test_has_the_name_fun_migrate_generate_runs() {
        let written = files(&TypedbApp::new("main", "acme_main", false));
        assert!(
            written[2].1.contains(
                "#[test]\nfn the_models_are_their_migrations() {\n    acme_main::typedb::migrations().the_models_are_their_migrations();\n}\n"
            ),
            "{}",
            written[2].1
        );
    }

    #[test]
    fn an_app_asks_fundamental_for_typedb_and_the_migrate_binary_and_takes_tokio() {
        let mut manifest = manifest(
            "[package]\nname = \"acme_main\"\n\n[dependencies]\nfundamental = { workspace = true, features = [\"app\"] }\n",
        );
        let app = TypedbApp::new("main", "acme_main", false);
        app.amend(&mut manifest, true).unwrap();
        let text = manifest.text();
        assert!(
            text.contains("features = [\"app\", \"typeql\", \"migrator\", \"observability\"]"),
            "{text}"
        );
        assert!(text.contains("tokio = { workspace = true }"), "{text}");
        assert!(!text.contains("[[bin]]"), "{text}");
        assert_eq!(app.gate(), None);
        assert!(app.declaration().ends_with(
            "database: its schema, its migrations and its connection.\npub mod typedb;\n"
        ));
    }

    #[test]
    fn an_app_outside_a_workspace_that_declares_tokio_takes_it_by_version() {
        let mut manifest =
            manifest("[dependencies]\nfundamental = { workspace = true, features = [] }\n");
        TypedbApp::new("main", "acme_main", false)
            .amend(&mut manifest, false)
            .unwrap();
        assert!(
            manifest.text().contains(
                "tokio = { version = \"1\", features = [\"rt-multi-thread\", \"macros\"] }"
            ),
            "{}",
            manifest.text()
        );
    }

    #[test]
    fn a_web_apps_wiring_is_of_its_server_build() {
        let mut manifest = manifest(
            "[dependencies]\nfundamental = { workspace = true }\n\n[features]\nssr = [\"fundamental/web\"]\n",
        );
        let app = TypedbApp::new("main", "acme_main", true);
        app.amend(&mut manifest, true).unwrap();
        let text = manifest.text();
        assert!(
            text.contains(
                "ssr = [\"fundamental/web\", \"fundamental/typeql\", \"fundamental/migrator\", \"fundamental/observability\"]"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "[[bin]]\nname = \"migrate\"\npath = \"src/bin/migrate.rs\"\nrequired-features = [\"ssr\"]\n"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "[[test]]\nname = \"migrations\"\npath = \"tests/migrations.rs\"\nrequired-features = [\"ssr\"]\n"
            ),
            "{text}"
        );
        assert!(
            app.declaration()
                .ends_with("#[cfg(feature = \"ssr\")]\npub mod typedb;\n")
        );
    }

    #[test]
    fn amending_twice_changes_nothing_more() {
        let mut manifest = manifest(
            "[dependencies]\nfundamental = { workspace = true }\n\n[features]\nssr = []\n",
        );
        let app = TypedbApp::new("main", "acme_main", true);
        app.amend(&mut manifest, true).unwrap();
        let once = manifest.text();
        app.amend(&mut manifest, true).unwrap();
        assert_eq!(manifest.text(), once);
    }
}
