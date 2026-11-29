//! [`WorkerSample`]: the message the worker template subscribes to, kept in a domain's `events`.

use std::borrow::Cow;
use std::fs;
use std::path::Path;

use syn::{Item, Visibility, parse_file};
use tracing::{debug, info, instrument, warn};

use crate::CliError;
#[cfg(doc)]
use crate::helpers::DomainProvision;
use crate::helpers::{
    AppDomains, DomainCargoFeature, DomainContent, DomainCrate, DomainModule, ExistingFileRefusal,
    ScaffoldedContents, StagedDomains, ensure_module_decl, read_if_present, write_new_file,
};
use crate::ui::Ui;

/// The sample message's type.
const NAME: &str = "Hello";

/// The sample message's file stem, and the module its `mod.rs` declares.
const SNAKE: &str = "hello";

/// The declaration a kept sample file must hold for the app's handler to compile, as the warning
/// names it: a top-level `pub struct` named [`NAME`].
const DECLARATION: &str = "pub struct Hello";

/// The source of the sample message, `src/events/hello.rs` of the domain crate.
const SOURCE: &str = "//! The `Hello` event the worker template subscribes to.\n\n\
    use fundamental::nats::Message;\n\
    use serde::{Deserialize, Serialize};\n\n\
    /// The `hello` event, published on `events.hello`.\n\
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Message)]\n\
    #[subject = \"events.hello\"]\n\
    pub struct Hello {\n\
    \x20   /// Who says hello.\n\
    \x20   pub name: String,\n\
    }\n";

/// The worker template's sample message, `Hello`: its type lives in the `events` module of the
/// app's first domain, as every message a publisher and a subscriber share does, and its handler
/// and mount lists in the app.
///
/// The one owner of the rule "a worker needs the `events` module and feature, and its first
/// domain holds the sample": [`Self::stage`] serves a command that adds a worker to domains on
/// disk (`fun add app`, `fun add surface worker`), staging each domain's [`DomainProvision`]
/// with the `events` feature and the first's `events` module beside whatever else the command
/// asks of it, so one staged manifest holds every addition, and the sample write to run after
/// them. [`Self::scaffold`] serves `fun new`, which writes its domain from memory: it decides
/// in one call what the domain holds and whether its `events` module starts with the sample,
/// and the [`ScaffoldedContents`] it returns gives the plan's review the contents and the
/// generator each module's files, so the two moments cannot disagree.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WorkerSample;

impl WorkerSample {
    /// What a domain must hold for the sample: the `events` module, with its feature.
    const CONTENTS: [DomainContent; 1] = [DomainContent::Events];

    /// The name of the sample's file in the `events` module.
    const FILE_NAME: &str = "hello.rs";

    /// What each of `domains`, crates of the workspace at `root`, lacks to declare `features`
    /// and what a worker asks of every domain, the `events` feature, staged with the first's
    /// `events` module and the sample to write into it once the provisions are applied. A domain
    /// with no manifest is skipped by [`AppDomains::provision_holding`]; when it is the first, no
    /// sample is written either. Nothing is written until the result is applied.
    ///
    /// # Errors
    /// What [`DomainProvision::plan`] refuses for the first domain it refuses, which it logs.
    #[instrument(
        skip(root, domains),
        fields(root = %root.display(), domains = %domains.packages())
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `tracing` span and event expand past the threshold whatever the body holds"
    )]
    pub(crate) fn stage(
        root: &Path,
        domains: &AppDomains,
        features: &[DomainCargoFeature],
    ) -> Result<StagedDomains, CliError> {
        let features = Self::with_what_a_worker_asks(features);
        let first = domains.first();
        let provisions = domains.provision_holding(root, &features, |domain| {
            if domain == first {
                &Self::CONTENTS
            } else {
                &[]
            }
        })?;
        let sampled = provisions
            .first()
            .is_some_and(|provision| provision.package() == first.package());
        debug!(
            sampled,
            package = first.package(),
            "decided whether the first domain receives the worker's sample message"
        );
        Ok(if sampled {
            StagedDomains::sampled(provisions, root.to_path_buf(), first.clone())
        } else {
            StagedDomains::from(provisions)
        })
    }

    /// `features`, in their order, followed by each feature the sample's contents bring that
    /// they lack: what a worker asks of every domain of its app. What was added is logged.
    fn with_what_a_worker_asks(features: &[DomainCargoFeature]) -> Vec<DomainCargoFeature> {
        let mut asked = features.to_vec();
        let added: Vec<_> = DomainContent::features_of(&Self::CONTENTS, [])
            .into_iter()
            .filter(|needed| !features.contains(needed))
            .collect();
        debug!(
            added = ?added.iter().map(|feature| feature.name()).collect::<Vec<_>>(),
            "added what a worker asks of every domain to the features"
        );
        asked.extend(added);
        asked
    }

    /// What the domain `fun new` writes from memory holds: `contents`, with what a `worker`'s
    /// sample needs, the `events` module, kept in module order, and whether that module starts
    /// with the sample. The one call `fun new` makes: the plan keeps the result, so its review
    /// lists the contents before anything is written, and the generator later writes each
    /// module's files from it with [`ScaffoldedContents::module_files`]. Whether the module was
    /// added is logged.
    pub(crate) fn scaffold(mut contents: Vec<DomainContent>, worker: bool) -> ScaffoldedContents {
        let needed = worker && !contents.contains(&DomainContent::Events);
        debug!(
            worker,
            needed, "the worker's sample message needs the domain's `events` module"
        );
        if needed {
            contents.extend(Self::CONTENTS);
            contents.sort();
        }
        ScaffoldedContents::new(contents, worker)
    }

    /// The files `module` of a domain written from memory starts with, each a file name in the
    /// module's directory with its source: the sample, declared in `mod.rs`, for the `events`
    /// module of a `sampled` domain; the module's stub otherwise. Which was chosen is logged.
    /// [`ScaffoldedContents::module_files`] is its one caller, so the choice of `sampled` stays
    /// with [`Self::scaffold`].
    pub(super) fn scaffolded_files(
        module: DomainModule,
        sampled: bool,
    ) -> Vec<(&'static str, Cow<'static, str>)> {
        let sample = sampled && module == DomainModule::Events;
        debug!(
            module = module.name(),
            sampled,
            sample,
            "chose what the domain module starts with: the worker's sample or the stub"
        );
        if sample {
            vec![
                ("mod.rs", Cow::Owned(Self::module_source())),
                (Self::FILE_NAME, Cow::Borrowed(SOURCE)),
            ]
        } else {
            vec![("mod.rs", Cow::Borrowed(module.stub()))]
        }
    }

    /// The path an app names the sample by, in `domain`: `domain_shop::events::Hello`.
    pub(crate) fn path_in(domain: &DomainCrate) -> String {
        format!(
            "{}::{}::{NAME}",
            domain.crate_name(),
            DomainModule::Events.name()
        )
    }

    /// The `events/mod.rs` of a domain that holds only the sample, as `fun new` writes it.
    fn module_source() -> String {
        format!(
            "{}\nmod {SNAKE};\npub use {SNAKE}::*;\n",
            DomainModule::Events.stub()
        )
    }

    /// Writes the sample into the `events` module of `domain`, a crate of the workspace at
    /// `root`, and declares it in the module's `mod.rs`, reporting it on `ui`. A domain that
    /// already has the file keeps it, which is logged, and the file is still declared in
    /// `mod.rs`; a kept file that does not declare `pub struct Hello` is a warning on `ui` and in
    /// the log, since the app's handler names that type. A `mod.rs` that already declares
    /// `mod hello` in any form (`pub mod hello;`, `pub(crate) mod hello;`, behind an attribute)
    /// is not given a second one. The module itself is the staged provision's to add, so
    /// [`StagedDomains::apply`] calls this once the provisions are applied.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when a file cannot be read or written.
    #[instrument(skip(root, ui), fields(package = domain.package()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn write_into(root: &Path, domain: &DomainCrate, ui: &Ui) -> Result<(), CliError> {
        let events = domain
            .dir_under(root)
            .join("src")
            .join(DomainModule::Events.name());
        let file = events.join(Self::FILE_NAME);
        if file.exists() {
            Self::check_kept(&file, domain, ui)?;
        } else {
            write_new_file(&file, SOURCE, ExistingFileRefusal::Generated)?;
            info!(path = %file.display(), "wrote the worker's sample message into the domain");
            ui.status(format!(
                "added the sample message `{NAME}` to {} (`events::{NAME}`)",
                domain.package()
            ));
        }
        let module = events.join("mod.rs");
        if Self::declares_module(&module)? {
            debug!(path = %module.display(), "the events module already declares the sample; left");
        } else {
            ensure_module_decl(&module, None, &format!("mod {SNAKE};"))?;
        }
        ensure_module_decl(&module, None, &format!("pub use {SNAKE}::*;"))?;
        Ok(())
    }

    /// Keeps the sample file `file` the domain already has, logging whether it declares the
    /// type the app's handler names; one that does not is a warning on `ui` too.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the file cannot be read.
    #[instrument(
        skip_all,
        fields(path = %file.display(), package = domain.package()),
        err(Debug)
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn check_kept(file: &Path, domain: &DomainCrate, ui: &Ui) -> Result<(), CliError> {
        let kept = fs::read_to_string(file).map_err(|e| CliError::file_io(file, e))?;
        if declares_type(&kept) {
            debug!(path = %file.display(), "the domain already has the sample message; kept");
        } else {
            Self::warn_undeclared(file, domain, ui);
        }
        Ok(())
    }

    /// Whether the module source at `module` already declares the sample's module at its top
    /// level, whatever its visibility or attributes. A missing file declares nothing; a file that
    /// does not parse is logged and counts as not declaring it, so the exact-line check of
    /// [`ensure_module_decl`] decides.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the file exists but cannot be read.
    #[instrument(skip_all, fields(path = %module.display()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn declares_module(module: &Path) -> Result<bool, CliError> {
        let Some(source) = read_if_present(module)? else {
            debug!("no events module yet; the sample is not declared");
            return Ok(false);
        };
        match parse_file(&source) {
            Ok(parsed) => {
                let declared = parsed
                    .items
                    .iter()
                    .any(|item| matches!(item, Item::Mod(declared) if declared.ident == SNAKE));
                debug!(declared, "looked for the sample's module declaration");
                Ok(declared)
            }
            Err(e) => {
                warn!(
                    error = %e,
                    "the events module does not parse; falling back to an exact `mod hello;` line"
                );
                Ok(false)
            }
        }
    }

    /// Warns, in the log and on `ui`, that the kept sample file `file` lacks the type the app's
    /// handler names.
    fn warn_undeclared(file: &Path, domain: &DomainCrate, ui: &Ui) {
        warn!(
            path = %file.display(),
            declaration = DECLARATION,
            "the domain's sample message file does not declare the type the worker subscribes to; kept, the app will not build until it does"
        );
        ui.status(format!(
            "{} {} keeps its own src/events/{}, which does not declare `{DECLARATION}`: the worker's `on_hello` names `events::{NAME}`, so declare it there",
            ui.warn("warning:"),
            domain.package(),
            Self::FILE_NAME,
        ));
    }
}

/// Whether `source` declares the sample type at its top level as a `pub struct` named [`NAME`].
/// A comment, a longer name such as `HelloWorld`, a private struct or a source that does not
/// parse (which is logged) does not count.
fn declares_type(source: &str) -> bool {
    match parse_file(source) {
        Ok(parsed) => parsed.items.iter().any(|item| {
            matches!(
                item,
                Item::Struct(declared)
                    if declared.ident == NAME && matches!(declared.vis, Visibility::Public(_))
            )
        }),
        Err(e) => {
            debug!(error = %e, "the kept sample message file does not parse");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::{DomainAddition, ShopProject, logged};

    fn shop() -> DomainCrate {
        DomainCrate::scaffolded_as("shop")
    }

    fn sampled(project: &ShopProject) -> String {
        WorkerSample::write_into(project.project().root(), &shop(), &Ui::new(true)).unwrap();
        project.read("domain/shop/src/events/hello.rs")
    }

    /// The domains of `www` in `project`, staged with `features` for a worker.
    fn staged_for_a_worker(
        project: &ShopProject,
        features: &[DomainCargoFeature],
    ) -> StagedDomains {
        let domains = project.project().app_domains("www");
        WorkerSample::stage(project.project().root(), &domains, features).expect("staged")
    }

    /// Whether each provision of `staged` adds the `events` feature, by package.
    fn adds_the_events_feature(staged: &StagedDomains) -> Vec<(&str, bool)> {
        staged
            .provisions()
            .iter()
            .map(|provision| {
                (
                    provision.package(),
                    provision
                        .additions()
                        .contains(&DomainAddition::Feature(DomainCargoFeature::Events)),
                )
            })
            .collect()
    }

    #[test]
    fn a_worker_stages_the_events_module_and_feature_in_the_first_domain() {
        let project = ShopProject::beside_a_bare_billing();
        project.put(
            "apps/www/Cargo.toml",
            "[package]\nname = \"www\"\n\n[dependencies]\n\
             domain_shop = { workspace = true }\ndomain_billing = { workspace = true }\n",
        );
        let staged = staged_for_a_worker(&project, &[DomainCargoFeature::Events]);
        let held: Vec<_> = staged
            .provisions()
            .iter()
            .map(|provision| {
                (
                    provision.package(),
                    provision
                        .additions()
                        .contains(&DomainAddition::Module(DomainModule::Events)),
                    provision
                        .additions()
                        .contains(&DomainAddition::Feature(DomainCargoFeature::Events)),
                )
            })
            .collect();
        assert_eq!(
            held,
            [("domain_shop", true, true), ("domain_billing", false, true)]
        );
        assert_eq!(staged.sampled_domain(), Some(&shop()));
    }

    #[test]
    fn a_staged_worker_writes_its_sample_once_the_module_is_added() {
        let project = ShopProject::new();
        staged_for_a_worker(&project, &[DomainCargoFeature::Events])
            .apply(&Ui::new(true))
            .expect("applied");
        assert_eq!(project.read("domain/shop/src/events/hello.rs"), SOURCE);
        assert!(
            project
                .read("domain/shop/src/lib.rs")
                .contains("pub mod events;"),
            "{}",
            project.read("domain/shop/src/lib.rs")
        );
    }

    #[test]
    fn a_worker_asked_for_no_feature_stages_the_events_feature_in_every_domain() {
        let project = ShopProject::beside_a_bare_billing();
        project.put(
            "apps/www/Cargo.toml",
            "[package]\nname = \"www\"\n\n[dependencies]\n\
             domain_shop = { workspace = true }\ndomain_billing = { workspace = true }\n",
        );
        let staged = staged_for_a_worker(&project, &[]);
        assert_eq!(
            adds_the_events_feature(&staged),
            [("domain_shop", true), ("domain_billing", true)]
        );
    }

    #[test]
    fn a_worker_asks_for_the_events_feature_once() {
        assert_eq!(
            WorkerSample::with_what_a_worker_asks(&[
                DomainCargoFeature::Events,
                DomainCargoFeature::Server,
            ]),
            [DomainCargoFeature::Events, DomainCargoFeature::Server]
        );
    }

    #[test]
    fn a_worker_asks_for_the_events_feature_after_the_others() {
        assert_eq!(
            WorkerSample::with_what_a_worker_asks(&[DomainCargoFeature::Server]),
            [DomainCargoFeature::Server, DomainCargoFeature::Events]
        );
    }

    #[test]
    fn a_first_domain_with_no_manifest_is_staged_nothing_and_sampled_nothing() {
        let project = ShopProject::new();
        project.remove("domain/shop/Cargo.toml");
        let staged = staged_for_a_worker(&project, &[]);
        assert!(staged.provisions().is_empty(), "{staged:?}");
        assert_eq!(staged.sampled_domain(), None);
    }

    #[test]
    fn a_first_domain_with_no_manifest_is_one_warning_naming_it() {
        let project = ShopProject::new();
        project.remove("domain/shop/Cargo.toml");
        let domains = project.project().app_domains("www");
        let root = project.project().root();
        let (_staged, logs) = logged(|| WorkerSample::stage(root, &domains, &[]));
        assert_eq!(logs.matches("WARN").count(), 1, "{logs}");
        assert!(
            logs.contains("no manifest for the domain; skipped")
                && logs.contains("package=\"domain\""),
            "{logs}"
        );
    }

    #[test]
    fn the_three_commands_get_the_same_contents_and_sample_for_the_same_domain() {
        // `fun new`, from memory.
        let scaffolded = WorkerSample::scaffold(vec![DomainContent::Models], true);
        assert_eq!(
            scaffolded.as_slice(),
            [DomainContent::Models, DomainContent::Events]
        );
        let files = scaffolded.module_files(DomainModule::Events);
        let new_sample = files
            .iter()
            .find(|(name, _)| *name == "hello.rs")
            .map(|(_, source)| source.to_string());
        // `fun add app` asks its plan's features, `fun add surface worker` none of its own.
        let app_features = [DomainCargoFeature::Server, DomainCargoFeature::Events];
        let surface_features = [];
        for features in [&app_features[..], &surface_features[..]] {
            let project = ShopProject::new();
            let staged = staged_for_a_worker(&project, features);
            assert_eq!(staged.sampled_domain(), Some(&shop()), "{features:?}");
            assert!(
                staged.provisions()[0]
                    .additions()
                    .contains(&DomainAddition::Module(DomainModule::Events)),
                "{features:?}"
            );
            staged.apply(&Ui::new(true)).expect("applied");
            assert_eq!(
                Some(project.read("domain/shop/src/events/hello.rs")),
                new_sample,
                "{features:?}"
            );
        }
    }

    #[test]
    fn fun_new_keeps_events_it_was_asked_for_once() {
        assert_eq!(
            WorkerSample::scaffold(vec![DomainContent::Events], true).as_slice(),
            [DomainContent::Events]
        );
    }

    #[test]
    fn fun_new_without_a_worker_keeps_its_contents() {
        assert_eq!(
            WorkerSample::scaffold(vec![DomainContent::Models], false).as_slice(),
            [DomainContent::Models]
        );
    }

    #[test]
    fn fun_new_without_a_worker_writes_the_events_stub() {
        assert_eq!(
            WorkerSample::scaffold(vec![DomainContent::Events], false)
                .module_files(DomainModule::Events),
            [("mod.rs", Cow::Borrowed(DomainModule::Events.stub()))]
        );
    }

    #[test]
    fn fun_new_with_a_worker_writes_other_modules_as_stubs() {
        assert_eq!(
            WorkerSample::scaffold(vec![DomainContent::Models], true)
                .module_files(DomainModule::Models),
            [("mod.rs", Cow::Borrowed(DomainModule::Models.stub()))]
        );
    }

    #[test]
    fn an_app_names_the_sample_by_its_path_in_the_events_module() {
        assert_eq!(WorkerSample::path_in(&shop()), "domain_shop::events::Hello");
    }

    #[test]
    fn the_sample_is_a_public_message_on_its_subject() {
        assert!(
            SOURCE.contains("#[subject = \"events.hello\"]\npub struct Hello {"),
            "{SOURCE}"
        );
        parse_file(SOURCE).expect("the sample parses");
    }

    #[test]
    fn the_sample_is_written_and_declared_in_the_events_module() {
        let project = ShopProject::new();
        assert_eq!(sampled(&project), SOURCE);
        let module = project.read("domain/shop/src/events/mod.rs");
        assert!(
            module.contains("mod hello;") && module.contains("pub use hello::*;"),
            "{module}"
        );
    }

    #[test]
    fn the_sample_needs_the_events_module_with_its_feature() {
        use crate::helpers::DomainCargoFeature;
        assert_eq!(
            DomainContent::features_of(&WorkerSample::CONTENTS, []),
            [DomainCargoFeature::Events]
        );
    }

    const MINE: &str = "// mine\npub struct Hello;\n";

    #[test]
    fn a_sample_the_domain_already_has_is_kept_and_logged() {
        let project = ShopProject::new();
        project.put("domain/shop/src/events/hello.rs", MINE);
        let (sample, logs) = logged(|| sampled(&project));
        assert_eq!(sample, MINE);
        assert!(
            logs.contains("the domain already has the sample message; kept"),
            "{logs}"
        );
    }

    #[test]
    fn a_kept_sample_is_declared_in_the_events_module() {
        let project = ShopProject::new();
        project.put("domain/shop/src/events/hello.rs", MINE);
        project.put("domain/shop/src/events/mod.rs", "//! Events.\n");
        sampled(&project);
        let module = project.read("domain/shop/src/events/mod.rs");
        assert!(
            module.contains("\nmod hello;") && module.contains("\npub use hello::*;"),
            "{module}"
        );
    }

    #[test]
    fn a_kept_sample_without_the_type_is_kept_with_a_warning() {
        let project = ShopProject::new();
        project.put("domain/shop/src/events/hello.rs", "// mine\n");
        let (sample, logs) = logged(|| sampled(&project));
        assert_eq!(sample, "// mine\n");
        assert!(
            logs.contains("WARN")
                && logs.contains("does not declare the type the worker subscribes to")
                && logs.contains("declaration=\"pub struct Hello\""),
            "{logs}"
        );
    }

    #[test]
    fn a_kept_sample_that_declares_a_longer_name_is_warned_about() {
        let project = ShopProject::new();
        project.put(
            "domain/shop/src/events/hello.rs",
            "// pub struct Hello;\npub struct HelloWorld;\n",
        );
        let (_, logs) = logged(|| sampled(&project));
        assert!(
            logs.contains("WARN")
                && logs.contains("does not declare the type the worker subscribes to"),
            "{logs}"
        );
    }

    #[test]
    fn a_kept_sample_with_a_private_type_is_warned_about() {
        assert!(!declares_type("struct Hello;\n"));
    }

    #[test]
    fn a_kept_sample_that_does_not_parse_is_warned_about() {
        let project = ShopProject::new();
        project.put("domain/shop/src/events/hello.rs", "pub struct Hello {\n");
        let (_, logs) = logged(|| sampled(&project));
        assert!(
            logs.contains("does not parse")
                && logs.contains("does not declare the type the worker subscribes to"),
            "{logs}"
        );
    }

    #[test]
    fn a_public_generic_sample_type_counts_as_declared() {
        assert!(declares_type("pub struct Hello<T>(T);\n"));
    }

    #[test]
    fn a_kept_sample_is_logged_inside_a_span_naming_its_path() {
        let project = ShopProject::new();
        project.put("domain/shop/src/events/hello.rs", MINE);
        let (_, logs) = logged(|| sampled(&project));
        assert!(
            logs.contains("check_kept") && logs.contains("events/hello.rs"),
            "{logs}"
        );
    }

    #[test]
    fn a_kept_sample_that_cannot_be_read_fails_with_its_path() {
        let project = ShopProject::new();
        fs::create_dir_all(
            project
                .project()
                .root()
                .join("domain/shop/src/events/hello.rs"),
        )
        .unwrap();
        let (result, logs) =
            logged(|| WorkerSample::write_into(project.project().root(), &shop(), &Ui::new(true)));
        assert!(
            matches!(&result, Err(CliError::FileIo { path, .. }) if path.ends_with("events/hello.rs")),
            "{result:?}"
        );
        assert!(
            logs.contains("check_kept") && logs.contains("error="),
            "{logs}"
        );
    }

    #[test]
    fn a_module_declared_in_another_form_is_not_declared_again() {
        for declared in [
            "pub mod hello;",
            "pub(crate) mod hello;",
            "#[path = \"greeting.rs\"] mod hello;",
            "#[cfg(feature = \"events\")]\npub mod hello;",
        ] {
            let project = ShopProject::new();
            project.put("domain/shop/src/events/hello.rs", MINE);
            let before = format!("//! Events.\n{declared}\n");
            project.put("domain/shop/src/events/mod.rs", &before);
            sampled(&project);
            let module = project.read("domain/shop/src/events/mod.rs");
            assert_eq!(module, format!("{before}pub use hello::*;\n"), "{declared}");
        }
    }

    #[test]
    fn a_module_that_names_a_longer_module_still_gets_the_sample() {
        let project = ShopProject::new();
        project.put(
            "domain/shop/src/events/mod.rs",
            "//! Events.\npub mod hellos;\n",
        );
        sampled(&project);
        let module = project.read("domain/shop/src/events/mod.rs");
        assert!(module.contains("\nmod hello;\n"), "{module}");
    }

    #[test]
    fn the_sample_file_is_named_after_its_module() {
        assert_eq!(WorkerSample::FILE_NAME, format!("{SNAKE}.rs"));
    }

    #[test]
    fn the_module_fun_new_writes_declares_the_sample() {
        assert!(
            WorkerSample::module_source().ends_with("\nmod hello;\npub use hello::*;\n"),
            "{}",
            WorkerSample::module_source()
        );
    }
}
