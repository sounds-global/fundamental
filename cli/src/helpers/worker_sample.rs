//! [`WorkerSample`]: the message the worker template subscribes to, kept in a domain's `events`.

use std::path::Path;

use tracing::{debug, info, instrument};

use crate::CliError;
#[cfg(doc)]
use crate::helpers::DomainProvision;
use crate::helpers::{
    DomainContent, DomainCrate, DomainModule, ensure_module_decl, write_new_file,
};
use crate::ui::Ui;

/// The sample message's type.
const NAME: &str = "Hello";

/// The sample message's file stem, and the module its `mod.rs` declares.
const SNAKE: &str = "hello";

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

    /// The name of the sample's file in the `events` module: `hello.rs`.
    pub(crate) fn file_name() -> String {
        format!("{SNAKE}.rs")
    }

    /// The sample's source file, as `fun new` writes it.
    pub(crate) const fn source() -> &'static str {
        SOURCE
    }

    /// The `events/mod.rs` of a domain that holds only the sample, as `fun new` writes it.
    pub(crate) fn module_source() -> String {
        format!(
            "{}\nmod {SNAKE};\npub use {SNAKE}::*;\n",
            DomainModule::Events.stub()
        )
    }

    /// Writes the sample into the `events` module of `domain`, a crate of the workspace at
    /// `root`, and declares it in the module's `mod.rs`, reporting it on `ui`; a domain that
    /// already has the file keeps it, which is logged. The module itself is the caller's
    /// provision's to add.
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
        let file = events.join(Self::file_name());
        if file.exists() {
            debug!(path = %file.display(), "the domain already has the sample message; kept");
            return Ok(());
        }
        write_new_file(&file, SOURCE)?;
        let module = events.join("mod.rs");
        ensure_module_decl(&module, &format!("mod {SNAKE};"))?;
        ensure_module_decl(&module, &format!("pub use {SNAKE}::*;"))?;
        info!(path = %file.display(), "wrote the worker's sample message into the domain");
        ui.status(format!(
            "added the sample message `{NAME}` to {} (`events::{NAME}`)",
            domain.package()
        ));
        Ok(())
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

    #[test]
    fn a_sample_the_domain_already_has_is_kept_and_logged() {
        let project = ShopProject::new();
        project.put("domain/shop/src/events/hello.rs", "// mine\n");
        let (sample, logs) = logged(|| sampled(&project));
        assert_eq!(sample, "// mine\n");
        assert!(
            logs.contains("the domain already has the sample message; kept"),
            "{logs}"
        );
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
