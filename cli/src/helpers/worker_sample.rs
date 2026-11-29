//! [`WorkerSample`]: the message the worker template subscribes to, kept in a domain's `events`.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use syn::{Item, Visibility};
use tracing::{debug, info, instrument, warn};

use crate::CliError;
#[cfg(doc)]
use crate::helpers::DomainProvision;
use crate::helpers::{
    DomainContent, DomainCrate, DomainModule, ExistingFileRefusal, ensure_module_decl,
    write_new_file,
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
/// The domain is given the `events` module and feature by the caller's [`DomainProvision`],
/// planned with [`Self::CONTENTS`] beside whatever else the command asks of it, so one staged
/// manifest holds every addition; [`Self::write_into`] then writes the sample itself.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WorkerSample;

impl WorkerSample {
    /// What a domain must hold for the sample: the `events` module, with its feature.
    pub(crate) const CONTENTS: [DomainContent; 1] = [DomainContent::Events];

    /// The path an app names the sample by, in `domain`: `domain_shop::events::Hello`.
    pub(crate) fn path_in(domain: &DomainCrate) -> String {
        format!(
            "{}::{}::{NAME}",
            domain.crate_name(),
            DomainModule::Events.name()
        )
    }

    /// The name of the sample's file in the `events` module.
    pub(crate) const FILE_NAME: &str = "hello.rs";

    /// The sample's source file, as `fun new` writes it.
    pub(crate) const SOURCE: &str = SOURCE;

    /// The `events/mod.rs` of a domain that holds only the sample, as `fun new` writes it.
    pub(crate) fn module_source() -> String {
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
    /// is not given a second one. The module itself is the caller's provision's to add.
    ///
    /// # Errors
    /// [`CliError::Io`] when a file cannot be read or written.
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
            ensure_module_decl(&module, &format!("mod {SNAKE};"))?;
        }
        ensure_module_decl(&module, &format!("pub use {SNAKE}::*;"))?;
        Ok(())
    }

    /// Keeps the sample file `file` the domain already has, logging whether it declares the
    /// type the app's handler names; one that does not is a warning on `ui` too.
    ///
    /// # Errors
    /// [`CliError::Io`] when the file cannot be read.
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
        let kept = fs::read_to_string(file).map_err(|e| CliError::Io {
            path: file.display().to_string(),
            reason: e.to_string(),
        })?;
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
    /// [`CliError::Io`] when the file exists but cannot be read.
    #[instrument(skip_all, fields(path = %module.display()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn declares_module(module: &Path) -> Result<bool, CliError> {
        let source = match fs::read_to_string(module) {
            Ok(source) => source,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                debug!("no events module yet; the sample is not declared");
                return Ok(false);
            }
            Err(e) => {
                return Err(CliError::Io {
                    path: module.display().to_string(),
                    reason: e.to_string(),
                });
            }
        };
        match syn::parse_file(&source) {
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
    match syn::parse_file(source) {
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
    use crate::helpers::{ShopProject, logged};

    fn shop() -> DomainCrate {
        DomainCrate::scaffolded_as("shop")
    }

    fn sampled(project: &ShopProject) -> String {
        WorkerSample::write_into(project.project().root(), &shop(), &Ui::new(true)).unwrap();
        project.read("domain/shop/src/events/hello.rs")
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
        syn::parse_file(SOURCE).expect("the sample parses");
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
            matches!(&result, Err(CliError::Io { path, .. }) if path.ends_with("events/hello.rs")),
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
