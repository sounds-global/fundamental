//! [`DomainProvision`]: what a domain crate lacks for a command, checked before anything is written.

use std::path::{Path, PathBuf};

use tracing::{debug, instrument};

use crate::CliError;
use crate::engine::Engine;
use crate::helpers::{
    CrateManifest, DomainAddition, DomainCargoFeature, DomainContent, DomainContentHome,
    DomainCrate, DomainDependency, DomainMessages, DomainModule, FeatureListEdit,
    FeatureListGrowth, ModuleSource, SqlxSqlitePatch, WorkspaceManifest, ensure_module_decl,
    quoted_list, write_file,
};
use crate::ui::Ui;

/// Logs whether a feature staged for the crate brings sqlx, which decides the `sqlx-sqlite`
/// patch; a helper so the event's expansion stays out of
/// [`DomainProvision::plan_sqlx_sqlite_patch`]'s `cognitive_complexity` score, as
/// `practices/rust/instrument-sync.md` asks.
fn log_sqlx_brought(brings_sqlx: bool) {
    debug!(
        brings_sqlx,
        "checked whether a feature added to the domain crate brings sqlx"
    );
}

/// The modules, dependencies and Cargo features a domain crate lacks to hold some kinds of
/// domain code and declare some features, staged in memory by [`Self::plan`] and written, and
/// reported to the developer, by [`Self::apply`].
///
/// A feature the crate already defines is kept when its definition lists every entry the
/// feature needs; any other definition is a deliberate one, and refused rather than edited.
#[derive(Debug)]
pub(crate) struct DomainProvision {
    package: String,
    dir: PathBuf,
    src: PathBuf,
    manifest: CrateManifest,
    /// The workspace's `Cargo.toml`, which says whether a dependency comes from the workspace,
    /// and takes the `sqlx-sqlite` patch [`Self::plan_sqlx_sqlite_patch`] stages.
    workspace: WorkspaceManifest,
    additions: Vec<DomainAddition>,
    /// Whether [`Self::plan_sqlx_sqlite_patch`] staged the `sqlx-sqlite` line in `workspace`.
    patches_sqlx_sqlite: bool,
}

impl DomainProvision {
    /// What `domain`, a crate of the workspace at `root`, lacks to hold each of `contents` and to
    /// declare each of `features`, with what those imply. Nothing is written.
    ///
    /// # Errors
    /// [`CliError::DomainFeatureConflict`] for a feature the crate defines without an entry the
    /// feature needs; [`CliError::FileIo`] or [`CliError::TomlParse`] when the crate's or the
    /// workspace's `Cargo.toml`, or the crate root, cannot be read, or an entry of the crate's
    /// manifest that is to gain something is not a table.
    #[instrument(
        skip_all,
        fields(package = domain.package(), contents = ?contents, features = ?features)
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    pub(crate) fn plan(
        root: &Path,
        domain: &DomainCrate,
        contents: &[DomainContent],
        features: &[DomainCargoFeature],
    ) -> Result<Self, CliError> {
        let dir = domain.dir_under(root);
        let src = dir.join("src");
        let mut provision = Self {
            package: domain.package().to_owned(),
            manifest: CrateManifest::load(&dir.join("Cargo.toml"))?,
            workspace: WorkspaceManifest::load(root)?,
            dir,
            src,
            additions: Vec::new(),
            patches_sqlx_sqlite: false,
        };
        provision.plan_modules(contents)?;
        let (dependencies, features) = DomainContent::takes(contents, features.iter().copied());
        provision.plan_dependencies(&dependencies)?;
        provision.plan_features(&features)?;
        debug!(additions = ?provision.additions, "planned what the domain crate lacks");
        Ok(provision)
    }

    /// Stages, beside what [`Self::plan`] staged, what a generated model or slice row stored with
    /// `engine` (`sql`, `cql`) needs: the `uuid` dependency its id is minted with, the engine's
    /// feature forwarding `fundamental`'s, and the engine in the `server` feature, which is
    /// written as it is defined when the crate lacks it. Each is staged only when the crate lacks
    /// it, and [`Self::apply`] writes and reports it.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `dependencies` or `features` entry is not a table.
    #[instrument(skip(self), fields(package = %self.package))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    pub(crate) fn plan_storage(&mut self, engine: &'static str) -> Result<(), CliError> {
        self.plan_dependencies(&[DomainDependency::Uuid])?;
        let forwarded = self.manifest.ensure_crate_feature(
            engine,
            &format!("fundamental/{engine}"),
            FeatureListGrowth::Appended,
        )? == FeatureListEdit::Added;
        if forwarded {
            self.additions.push(DomainAddition::EngineFeature(engine));
        }
        let server = DomainCargoFeature::Server;
        let has_server = self.manifest.feature_entries(server.name()).is_some();
        if !has_server {
            self.manifest.insert_feature(server)?;
            self.additions.push(DomainAddition::Feature(server));
        }
        let joined = self.manifest.ensure_crate_feature(
            server.name(),
            engine,
            FeatureListGrowth::Appended,
        )? == FeatureListEdit::Added;
        if joined {
            self.additions.push(DomainAddition::ServerEngine(engine));
        }
        debug!(
            engine,
            forwarded, has_server, joined, "planned the engine of the domain's stored types"
        );
        Ok(())
    }

    /// Stages, beside what [`Self::plan`] and [`Self::plan_storage`] staged, the `sqlx-sqlite`
    /// patch in the workspace's `Cargo.toml` when a feature staged for the crate brings sqlx (one
    /// that [does](DomainCargoFeature::brings_sqlx), or the feature of an engine that
    /// [does](Engine::brings_sqlx)) and the workspace lacks the patch; [`Self::apply`] writes and
    /// reports it. Whether a staged feature brings sqlx is logged.
    ///
    /// A generator calls it, since it edits the root manifest nowhere else. A command that edits
    /// the root manifest itself (`fun add app`, `fun add surface`, `fun add domain`) makes the
    /// patch within its own edit instead, so the manifest is written once.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the workspace's `patch` or `patch.crates-io` is not a table.
    #[instrument(skip(self), fields(package = %self.package))]
    pub(crate) fn plan_sqlx_sqlite_patch(&mut self) -> Result<(), CliError> {
        let brings_sqlx = self.additions.iter().any(|addition| match addition {
            DomainAddition::Feature(feature) => feature.brings_sqlx(),
            DomainAddition::EngineFeature(engine) => Engine::parse(engine).brings_sqlx(),
            DomainAddition::Module(_)
            | DomainAddition::Messages(_)
            | DomainAddition::Dependency(_)
            | DomainAddition::ServerEngine(_) => false,
        });
        log_sqlx_brought(brings_sqlx);
        self.patches_sqlx_sqlite = self
            .workspace
            .make_sqlx_sqlite_patch(SqlxSqlitePatch::when(brings_sqlx))?;
        Ok(())
    }

    /// The package of the domain crate this provision is for.
    pub(crate) fn package(&self) -> &str {
        &self.package
    }

    /// What [`Self::apply`] adds, in the order it adds them; empty when the crate lacks nothing.
    pub(crate) fn additions(&self) -> &[DomainAddition] {
        &self.additions
    }

    /// Writes what [`Self::plan`] staged: the manifest when it gained anything, each module's
    /// `mod.rs` when it has none, each module's declaration in the crate root, and each part of
    /// the messages the crate lacks; then the workspace's `Cargo.toml` when
    /// [`Self::plan_sqlx_sqlite_patch`] staged the `sqlx-sqlite` patch in it. Each addition
    /// is logged and told to the developer on `ui`, one line each, once it is written.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when a file cannot be written.
    #[instrument(skip_all, fields(package = %self.package, additions = self.additions.len()))]
    pub(crate) fn apply(&self, ui: &Ui) -> Result<(), CliError> {
        if self
            .additions
            .iter()
            .any(|addition| addition.edits_manifest())
        {
            self.manifest.save()?;
        }
        for addition in &self.additions {
            match addition {
                DomainAddition::Module(module) => self.write_module(*module)?,
                DomainAddition::Messages(part) => DomainMessages::add(*part, &self.dir)?,
                DomainAddition::Dependency(_)
                | DomainAddition::Feature(_)
                | DomainAddition::EngineFeature(_)
                | DomainAddition::ServerEngine(_) => {}
            }
            addition.report(ui, &self.package);
        }
        if self.patches_sqlx_sqlite {
            self.workspace.save()?;
            WorkspaceManifest::report_sqlx_sqlite_patch_added(ui);
        }
        Ok(())
    }

    /// Stages each module of `contents` the crate root does not declare or that has no `mod.rs`,
    /// and, for `messages`, each part of them the crate lacks.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the crate root exists but cannot be read, and
    /// [`CliError::BuildScriptTaken`] for messages in a crate whose `build.rs` builds something
    /// else.
    #[instrument(skip(self), fields(package = %self.package))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    fn plan_modules(&mut self, contents: &[DomainContent]) -> Result<(), CliError> {
        let root_path = self.src.join("lib.rs");
        let root = ModuleSource::read(&root_path)?;
        for content in contents {
            let module = match content.home() {
                DomainContentHome::Module(module) => module,
                DomainContentHome::Messages => {
                    let lacking = DomainMessages::lacking(&self.dir, &root)?;
                    self.additions
                        .extend(lacking.into_iter().map(DomainAddition::Messages));
                    continue;
                }
            };
            let declaration = module.declaration();
            let declared = root.has_line(&declaration);
            let has_mod_rs = self.mod_rs(module).is_file();
            debug!(
                module = module.name(),
                declared, has_mod_rs, "checked a module of the domain crate"
            );
            if !declared || !has_mod_rs {
                self.additions.push(DomainAddition::Module(module));
            }
        }
        Ok(())
    }

    /// Stages each of `dependencies` the crate lacks, each from the workspace when the workspace
    /// declares it; one the crate already takes is kept, which is logged.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the table a dependency belongs in is not a table.
    #[instrument(skip(self), fields(package = %self.package))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    fn plan_dependencies(&mut self, dependencies: &[DomainDependency]) -> Result<(), CliError> {
        for &dependency in dependencies {
            if self.manifest.has_domain_dependency(dependency) {
                debug!(
                    dep = dependency.name(),
                    table = ?dependency.table(),
                    "the domain crate already takes the dependency; kept"
                );
                continue;
            }
            let from_workspace = self
                .workspace
                .declares_workspace_dependency(dependency.name());
            debug!(
                dep = dependency.name(),
                from_workspace, "the domain crate lacks a dependency"
            );
            self.manifest
                .insert_domain_dependency(dependency, from_workspace)?;
            self.additions.push(DomainAddition::Dependency(dependency));
        }
        Ok(())
    }

    /// Stages each of `features` the crate does not declare.
    ///
    /// # Errors
    /// [`CliError::DomainFeatureConflict`] for one it defines without an entry it needs;
    /// [`CliError::TomlParse`] when its `features` entry is not a table.
    #[instrument(skip(self), fields(package = %self.package))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    fn plan_features(&mut self, features: &[DomainCargoFeature]) -> Result<(), CliError> {
        for feature in features {
            match self.manifest.feature_entries(feature.name()) {
                None => {
                    debug!(
                        feature = feature.name(),
                        "the domain crate lacks the feature"
                    );
                    self.manifest.insert_feature(*feature)?;
                    self.additions.push(DomainAddition::Feature(*feature));
                }
                Some(listed) => self.keep_or_refuse(*feature, &listed)?,
            }
        }
        Ok(())
    }

    /// Keeps a definition of `feature` that lists every entry it needs, and refuses `listed`
    /// otherwise; either way is logged.
    ///
    /// # Errors
    /// [`CliError::DomainFeatureConflict`] when `listed` lacks an entry the feature needs.
    #[instrument(skip(self), fields(package = %self.package))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    fn keep_or_refuse(
        &self,
        feature: DomainCargoFeature,
        listed: &[String],
    ) -> Result<(), CliError> {
        let kept = feature.is_defined_by(listed);
        debug!(
            feature = feature.name(),
            ?listed,
            kept,
            "the domain crate already defines the feature"
        );
        if kept {
            return Ok(());
        }
        Err(CliError::DomainFeatureConflict {
            package: self.package.clone(),
            feature: feature.name().to_owned(),
            expected: quoted_list(feature.entries()),
        })
    }

    /// The module's `mod.rs`.
    fn mod_rs(&self, module: DomainModule) -> PathBuf {
        self.src.join(module.name()).join("mod.rs")
    }

    /// Gives `module` its `mod.rs` when it has none, and its declaration in the crate root.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when either cannot be written.
    #[instrument(skip(self), fields(package = %self.package))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    fn write_module(&self, module: DomainModule) -> Result<(), CliError> {
        let mod_rs = self.mod_rs(module);
        let has_mod_rs = mod_rs.is_file();
        debug!(has_mod_rs, "writing the module");
        if !has_mod_rs {
            write_file(&mod_rs, module.stub())?;
        }
        let root = self.src.join("lib.rs");
        ensure_module_decl(
            &root,
            module.gate().map(DomainCargoFeature::name),
            &module.declaration(),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental::core::Error as _;

    use super::*;
    use crate::helpers::{MessagesPart, ShopProject, logged};

    /// What the shop's domain crate lacks for `contents` and `features`.
    fn plan_shop(
        shop: &ShopProject,
        contents: &[DomainContent],
        features: &[DomainCargoFeature],
    ) -> Result<DomainProvision, CliError> {
        DomainProvision::plan(
            shop.project().root(),
            &DomainCrate::scaffolded_as("shop"),
            contents,
            features,
        )
    }

    #[test]
    fn a_crate_that_holds_what_is_asked_lacks_nothing() {
        let shop = ShopProject::new();
        let provision = plan_shop(&shop, &[], &[DomainCargoFeature::Server]).unwrap();
        assert!(provision.additions().is_empty(), "{provision:?}");
    }

    #[test]
    fn slices_stage_their_module_then_their_dependencies_then_their_features() {
        use DomainCargoFeature::{Device, Sync, SyncServer};

        let shop = ShopProject::new();
        let provision = plan_shop(&shop, &[DomainContent::Slices], &[]).unwrap();
        assert_eq!(
            provision.additions(),
            [
                DomainAddition::Module(DomainModule::Slices),
                DomainAddition::Dependency(DomainDependency::Serde),
                DomainAddition::Feature(Sync),
                DomainAddition::Feature(Device),
                DomainAddition::Feature(SyncServer),
            ]
        );
    }

    #[test]
    fn messages_stage_their_parts_then_their_dependencies() {
        let shop = ShopProject::new();
        let provision = plan_shop(&shop, &[DomainContent::Messages], &[]).unwrap();
        assert_eq!(
            provision.additions(),
            [
                DomainAddition::Messages(MessagesPart::Directory),
                DomainAddition::Messages(MessagesPart::BuildScript),
                DomainAddition::Messages(MessagesPart::Module),
                DomainAddition::Dependency(DomainDependency::FundamentalMessages),
                DomainAddition::Dependency(DomainDependency::MessagesBuild),
            ]
        );
    }

    /// What the shop's domain crate lacks to hold models stored with `engine`.
    fn plan_storage(shop: &ShopProject, engine: &'static str) -> Result<DomainProvision, CliError> {
        let mut provision = plan_shop(shop, &[], &[])?;
        provision.plan_storage(engine)?;
        Ok(provision)
    }

    #[test]
    fn storage_stages_uuid_the_engine_feature_and_the_engine_in_server() {
        let shop = ShopProject::new();
        let provision = plan_storage(&shop, "sql").unwrap();
        assert_eq!(
            provision.additions(),
            [
                DomainAddition::Dependency(DomainDependency::Uuid),
                DomainAddition::EngineFeature("sql"),
                DomainAddition::ServerEngine("sql"),
            ]
        );
    }

    #[test]
    fn storage_writes_server_as_it_is_defined_when_the_crate_lacks_it() {
        let shop = ShopProject::new();
        shop.put(
            "domain/shop/Cargo.toml",
            "[package]\nname = \"domain_shop\"\n",
        );
        let provision = plan_storage(&shop, "cql").unwrap();
        assert_eq!(
            provision.additions()[1..],
            [
                DomainAddition::EngineFeature("cql"),
                DomainAddition::Feature(DomainCargoFeature::Server),
                DomainAddition::ServerEngine("cql"),
            ]
        );
        provision.apply(&Ui::new(true)).unwrap();
        let manifest = shop.read("domain/shop/Cargo.toml");
        assert!(
            manifest.contains("cql = [\"fundamental/cql\"]"),
            "{manifest}"
        );
        assert!(
            manifest.contains("server = [\"fundamental/server\", \"cql\"]"),
            "{manifest}"
        );
    }

    #[test]
    fn storage_applied_writes_uuid_with_the_features_a_model_s_id_needs() {
        let shop = ShopProject::new();
        plan_storage(&shop, "sql")
            .unwrap()
            .apply(&Ui::new(true))
            .unwrap();
        let manifest = shop.read("domain/shop/Cargo.toml");
        assert!(
            manifest.contains("uuid = { version = \"1\", features = [\"v4\", \"js\"] }"),
            "{manifest}"
        );
    }

    #[test]
    fn storage_applied_reports_each_addition() {
        let shop = ShopProject::new();
        let provision = plan_storage(&shop, "sql").unwrap();
        let (applied, logs) = logged(|| provision.apply(&Ui::new(true)));
        applied.unwrap();
        for addition in [
            "the `uuid` dependency",
            "the `sql` feature (`fundamental/sql`)",
            "the `server` feature's `sql` entry",
        ] {
            assert!(
                logs.contains("added to the domain crate") && logs.contains(addition),
                "{addition}: {logs}"
            );
        }
    }

    #[test]
    fn storage_a_crate_already_holds_stages_nothing() {
        let shop = ShopProject::new();
        plan_storage(&shop, "sql")
            .unwrap()
            .apply(&Ui::new(true))
            .unwrap();
        let again = plan_storage(&shop, "sql").unwrap();
        assert!(again.additions().is_empty(), "{again:?}");
    }

    #[test]
    fn storage_keeps_a_uuid_the_crate_already_takes_with_its_features() {
        let shop = ShopProject::new();
        shop.put(
            "domain/shop/Cargo.toml",
            "[package]\nname = \"domain_shop\"\n\n[dependencies]\n\
             uuid = { version = \"1\", features = [\"v4\", \"js\", \"serde\"] }\n\n\
             [features]\nserver = [\"fundamental/server\"]\n",
        );
        let provision = plan_storage(&shop, "sql").unwrap();
        assert!(
            !provision
                .additions()
                .contains(&DomainAddition::Dependency(DomainDependency::Uuid)),
            "{provision:?}"
        );
    }

    #[test]
    fn storage_is_refused_when_features_is_not_a_table() {
        let shop = ShopProject::new();
        shop.put(
            "domain/shop/Cargo.toml",
            "features = \"x\"\n\n[package]\nname = \"domain_shop\"\n",
        );
        let error = plan_storage(&shop, "sql").expect_err("features is a string");
        assert!(matches!(error, CliError::TomlParse { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_011");
    }

    /// The shop, its root a one-line doc, once its messages are planned and applied.
    fn shop_with_messages_applied() -> ShopProject {
        let shop = ShopProject::new();
        shop.put("domain/shop/src/lib.rs", "//! The shop.\n");
        let provision = plan_shop(&shop, &[DomainContent::Messages], &[]).unwrap();
        provision.apply(&Ui::new(true)).unwrap();
        shop
    }

    #[test]
    fn applying_messages_gives_fundamental_its_messages_feature() {
        let shop = shop_with_messages_applied();
        let manifest = shop.read("domain/shop/Cargo.toml");
        assert!(
            manifest.contains("fundamental = { workspace = true, features = [\"messages\"] }"),
            "{manifest}"
        );
    }

    #[test]
    fn applying_messages_adds_the_build_script_s_build_dependency() {
        let shop = shop_with_messages_applied();
        let manifest = shop.read("domain/shop/Cargo.toml");
        assert!(
            manifest.contains("[build-dependencies]\nfundamental_messages_build = "),
            "{manifest}"
        );
    }

    #[test]
    fn applying_messages_writes_the_source_language_file() {
        let shop = shop_with_messages_applied();
        assert_eq!(
            shop.read("domain/shop/locales/en/messages.mf2"),
            DomainMessages::STARTING_SOURCE
        );
    }

    #[test]
    fn applying_messages_writes_the_build_script() {
        let shop = shop_with_messages_applied();
        assert_eq!(
            shop.read("domain/shop/build.rs"),
            DomainMessages::BUILD_SCRIPT
        );
    }

    #[test]
    fn applying_messages_declares_the_messages_module_in_the_crate_root() {
        let shop = shop_with_messages_applied();
        let root = shop.read("domain/shop/src/lib.rs");
        assert!(
            root.contains("fundamental::messages::messages!();"),
            "{root}"
        );
    }

    #[test]
    fn messages_in_a_crate_whose_build_script_builds_something_else_are_refused() {
        use fundamental::core::Error as _;
        let shop = ShopProject::new();
        shop.put("domain/shop/build.rs", "fn main() {}\n");
        let error = plan_shop(&shop, &[DomainContent::Messages], &[]).expect_err("taken");
        assert_eq!(error.error_code(), "CLI_101");
    }

    #[test]
    fn a_dependency_the_crate_takes_is_kept_and_logged() {
        let shop = ShopProject::new();
        let (provision, logs) = logged(|| plan_shop(&shop, &[DomainContent::Models], &[]));
        assert!(
            !provision
                .unwrap()
                .additions()
                .contains(&DomainAddition::Dependency(DomainDependency::Fundamental))
        );
        assert!(
            logs.contains("the domain crate already takes the dependency; kept")
                && logs.contains("dep=\"fundamental\""),
            "{logs}"
        );
    }

    #[test]
    fn planning_writes_nothing() {
        let shop = ShopProject::new();
        let before = shop.read("domain/shop/Cargo.toml");
        plan_shop(&shop, &[DomainContent::Slices], &[]).unwrap();
        assert_eq!(shop.read("domain/shop/Cargo.toml"), before);
        assert!(!shop.path("domain/shop/src").exists());
    }

    #[test]
    fn the_plan_is_logged_with_what_the_crate_lacks() {
        let shop = ShopProject::new();
        let (_provision, logs) = logged(|| plan_shop(&shop, &[DomainContent::Actions], &[]));
        assert!(
            logs.contains("planned what the domain crate lacks")
                && logs.contains("Module(Actions)"),
            "{logs}"
        );
    }

    #[test]
    fn applying_writes_the_manifest_and_the_module_behind_its_gate() {
        let shop = ShopProject::new();
        let provision = plan_shop(&shop, &[DomainContent::Slices], &[]).unwrap();
        provision.apply(&Ui::new(true)).unwrap();
        let manifest = shop.read("domain/shop/Cargo.toml");
        assert!(
            manifest.contains(&DomainCargoFeature::SyncServer.line()),
            "{manifest}"
        );
        assert_eq!(
            shop.read("domain/shop/src/slices/mod.rs"),
            DomainModule::Slices.stub()
        );
        let root = shop.read("domain/shop/src/lib.rs");
        assert!(
            root.contains("#[cfg(feature = \"sync\")]\npub mod slices;"),
            "{root}"
        );
    }

    #[test]
    fn each_addition_is_logged_once_it_is_applied() {
        let shop = ShopProject::new();
        let provision = plan_shop(&shop, &[DomainContent::Models], &[]).unwrap();
        let (result, logs) = logged(|| provision.apply(&Ui::new(true)));
        result.unwrap();
        assert!(
            logs.contains("added to the domain crate")
                && logs.contains("addition=the `models` module")
                && logs.contains("addition=the `serde` dependency"),
            "{logs}"
        );
    }

    #[test]
    fn a_feature_defined_without_an_entry_it_needs_is_refused() {
        let shop = ShopProject::new();
        shop.put(
            "domain/shop/Cargo.toml",
            "[package]\nname = \"domain_shop\"\n\n[features]\nserver = []\n",
        );
        let error = plan_shop(&shop, &[], &[DomainCargoFeature::Server]).expect_err("server = []");
        assert!(
            matches!(&error, CliError::DomainFeatureConflict { package, feature, expected }
                if package == "domain_shop" && feature == "server"
                    && expected == "\"fundamental/server\""),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_091");
        assert_eq!(error.http_status_code(), 409);
    }

    #[test]
    fn a_features_entry_that_is_no_table_is_refused_not_a_panic() {
        let shop = ShopProject::new();
        shop.put(
            "domain/shop/Cargo.toml",
            "features = []\n\n[package]\nname = \"domain_shop\"\n",
        );
        let error = plan_shop(&shop, &[], &[DomainCargoFeature::Server]).expect_err("a list");
        assert!(
            matches!(&error, CliError::TomlParse { reason, .. } if reason.contains("features")),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_011");
    }

    #[test]
    fn a_crate_root_that_cannot_be_read_is_refused() {
        let shop = ShopProject::new();
        fs::create_dir_all(shop.path("domain/shop/src/lib.rs")).unwrap();
        let error = plan_shop(&shop, &[DomainContent::Models], &[]).expect_err("a directory");
        assert!(
            matches!(&error, CliError::FileIo { path, .. } if path.ends_with("lib.rs")),
            "{error:?}"
        );
    }

    /// The shop, its workspace's `Cargo.toml` holding no `sqlx-sqlite` patch.
    fn unpatched_shop() -> ShopProject {
        let shop = ShopProject::new();
        shop.put("Cargo.toml", "[workspace]\nmembers = [\"domain/shop\"]\n");
        shop
    }

    #[test]
    fn a_staged_feature_that_brings_sqlx_patches_the_workspace_once_applied() {
        let shop = unpatched_shop();
        let mut provision = plan_shop(&shop, &[DomainContent::Events], &[]).unwrap();
        let (planned, logs) = logged(|| provision.plan_sqlx_sqlite_patch());
        planned.unwrap();
        assert!(logs.contains("brings_sqlx=true"), "{logs}");
        assert!(!shop.read("Cargo.toml").contains("sqlx-sqlite"));
        provision.apply(&Ui::new(true)).unwrap();
        let manifest = shop.read("Cargo.toml");
        assert_eq!(manifest.matches("sqlx-sqlite").count(), 1, "{manifest}");
    }

    #[test]
    fn a_staged_sql_engine_patches_the_workspace_and_a_cql_one_does_not() {
        for (engine, patched) in [("sql", true), ("cql", false)] {
            let shop = unpatched_shop();
            let mut provision = plan_storage(&shop, engine).unwrap();
            provision.plan_sqlx_sqlite_patch().unwrap();
            provision.apply(&Ui::new(true)).unwrap();
            assert_eq!(
                shop.read("Cargo.toml").contains("sqlx-sqlite"),
                patched,
                "{engine}"
            );
        }
    }

    #[test]
    fn no_staged_feature_bringing_sqlx_leaves_the_workspace_and_says_why() {
        let shop = unpatched_shop();
        let before = shop.read("Cargo.toml");
        let mut provision = plan_shop(&shop, &[DomainContent::Actions], &[]).unwrap();
        let (planned, logs) = logged(|| provision.plan_sqlx_sqlite_patch());
        planned.unwrap();
        assert!(
            logs.contains("checked whether a feature added to the domain crate brings sqlx")
                && logs.contains("brings_sqlx=false"),
            "{logs}"
        );
        provision.apply(&Ui::new(true)).unwrap();
        assert_eq!(shop.read("Cargo.toml"), before);
    }

    #[test]
    fn a_workspace_patch_entry_that_is_not_a_table_is_refused_before_anything_is_written() {
        let shop = ShopProject::new();
        shop.put("Cargo.toml", "patch = 1\n\n[workspace]\n");
        let mut provision = plan_shop(&shop, &[DomainContent::Events], &[]).unwrap();
        let error = provision
            .plan_sqlx_sqlite_patch()
            .expect_err("patch is a number");
        assert!(matches!(error, CliError::TomlParse { .. }), "{error:?}");
        assert!(!shop.path("domain/shop/src/events").exists());
    }

    #[test]
    fn a_crate_with_no_root_yet_is_to_declare_every_module_and_logged() {
        let shop = ShopProject::new();
        let (provision, logs) = logged(|| plan_shop(&shop, &[DomainContent::Models], &[]));
        assert!(
            provision
                .unwrap()
                .additions()
                .contains(&DomainAddition::Module(DomainModule::Models))
        );
        assert!(
            logs.contains("no file yet; starting from empty") && logs.contains("lib.rs"),
            "{logs}"
        );
    }
}
