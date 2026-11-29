//! [`DomainProvision`]: what a domain crate lacks for a command, checked before anything is written.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use tracing::{debug, instrument};

use crate::CliError;
use crate::helpers::{
    CrateManifest, DomainAddition, DomainCargoFeature, DomainContent, DomainContentHome,
    DomainCrate, DomainDependency, DomainMessages, DomainModule, ensure_gated_module_decl,
    ensure_module_decl, quoted_list, write_file,
};
use crate::ui::Ui;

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
    additions: Vec<DomainAddition>,
}

impl DomainProvision {
    /// What `domain`, a crate of the workspace at `root`, lacks to hold each of `contents` and to
    /// declare each of `features`, with what those imply. Nothing is written.
    ///
    /// # Errors
    /// [`CliError::DomainFeatureConflict`] for a feature the crate defines without an entry the
    /// feature needs; [`CliError::Io`] or [`CliError::TomlParse`] when the crate's or the
    /// workspace's `Cargo.toml`, or the crate root, cannot be read, or an entry of the crate's
    /// manifest that is to gain something is not a table.
    #[instrument(
        skip_all,
        fields(package = domain.package(), contents = ?contents, features = ?features),
        err(Debug)
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn plan(
        root: &Path,
        domain: &DomainCrate,
        contents: &[DomainContent],
        features: &[DomainCargoFeature],
    ) -> Result<Self, CliError> {
        let dir = domain.dir_under(root);
        let src = dir.join("src");
        let workspace = CrateManifest::load(&root.join("Cargo.toml"))?;
        let mut provision = Self {
            package: domain.package().to_owned(),
            manifest: CrateManifest::load(&dir.join("Cargo.toml"))?,
            dir,
            src,
            additions: Vec::new(),
        };
        provision.plan_modules(contents)?;
        let (dependencies, features) = DomainContent::takes(contents, features.iter().copied());
        provision.plan_dependencies(&workspace, &dependencies)?;
        provision.plan_features(&features)?;
        debug!(additions = ?provision.additions, "planned what the domain crate lacks");
        Ok(provision)
    }

    /// What [`Self::apply`] adds, in the order it adds them; empty when the crate lacks nothing.
    pub(crate) fn additions(&self) -> &[DomainAddition] {
        &self.additions
    }

    /// Writes what [`Self::plan`] staged: the manifest when it gained anything, each module's
    /// `mod.rs` when it has none, each module's declaration in the crate root, and each part of
    /// the messages the crate lacks. Each addition
    /// is logged and told to the developer on `ui`, one line each, once it is written.
    ///
    /// # Errors
    /// [`CliError::Io`] when a file cannot be written.
    #[instrument(skip_all, fields(package = %self.package, additions = self.additions.len()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn apply(&self, ui: &Ui) -> Result<(), CliError> {
        if self.additions.iter().any(|addition| {
            matches!(
                addition,
                DomainAddition::Dependency(_) | DomainAddition::Feature(_)
            )
        }) {
            self.manifest.save()?;
        }
        for addition in &self.additions {
            match addition {
                DomainAddition::Module(module) => self.write_module(*module)?,
                DomainAddition::Messages(part) => DomainMessages::add(*part, &self.dir)?,
                DomainAddition::Dependency(_) | DomainAddition::Feature(_) => {}
            }
            addition.report(ui, &self.package);
        }
        Ok(())
    }

    /// Stages each module of `contents` the crate root does not declare or that has no `mod.rs`,
    /// and, for `messages`, each part of them the crate lacks.
    ///
    /// # Errors
    /// [`CliError::Io`] when the crate root exists but cannot be read, and
    /// [`CliError::BuildScriptTaken`] for messages in a crate whose `build.rs` builds something
    /// else.
    #[instrument(skip(self), fields(package = %self.package), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn plan_modules(&mut self, contents: &[DomainContent]) -> Result<(), CliError> {
        let root = read_or_empty(&self.src.join("lib.rs"))?;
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
            let declared = root.lines().any(|line| line.trim() == declaration);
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
    #[instrument(skip(self, workspace), fields(package = %self.package), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn plan_dependencies(
        &mut self,
        workspace: &CrateManifest,
        dependencies: &[DomainDependency],
    ) -> Result<(), CliError> {
        for &dependency in dependencies {
            if self.manifest.has_domain_dependency(dependency) {
                debug!(
                    dep = dependency.name(),
                    table = ?dependency.table(),
                    "the domain crate already takes the dependency; kept"
                );
                continue;
            }
            let from_workspace = workspace.declares_workspace_dependency(dependency.name());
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
    #[instrument(skip(self), fields(package = %self.package), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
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
    #[instrument(skip(self), fields(package = %self.package), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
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
    /// [`CliError::Io`] when either cannot be written.
    #[instrument(skip(self), fields(package = %self.package), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn write_module(&self, module: DomainModule) -> Result<(), CliError> {
        let mod_rs = self.mod_rs(module);
        let has_mod_rs = mod_rs.is_file();
        debug!(has_mod_rs, "writing the module");
        if !has_mod_rs {
            write_file(&mod_rs, module.stub())?;
        }
        let root = self.src.join("lib.rs");
        match module.gate() {
            Some(gate) => {
                ensure_gated_module_decl(&root, gate.name(), &module.declaration())?;
            }
            None => {
                ensure_module_decl(&root, &module.declaration())?;
            }
        }
        Ok(())
    }
}

/// The text at `path`, or empty when there is no file yet (which is logged).
///
/// # Errors
/// [`CliError::Io`] when the file exists but cannot be read.
#[instrument(skip_all, fields(path = %path.display()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn read_or_empty(path: &Path) -> Result<String, CliError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            debug!("no crate root yet; every module is to declare");
            Ok(String::new())
        }
        Err(e) => Err(CliError::Io {
            path: path.display().to_string(),
            reason: e.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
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
            matches!(&error, CliError::Io { path, .. } if path.ends_with("lib.rs")),
            "{error:?}"
        );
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
            logs.contains("no crate root yet; every module is to declare"),
            "{logs}"
        );
    }
}
