//! [`DomainModuleFile`]: the new file a generator writes into one module of a domain crate.

use std::path::{Path, PathBuf};

use tracing::{debug, instrument};

use super::ItemName;
use crate::CliError;
use crate::helpers::{
    DomainAddition, DomainCrate, DomainModule, DomainProvision, ExistingFileRefusal,
    ensure_re_exported_module, refuse_existing_file, write_new_file,
};
use crate::ui::Ui;

/// The file `src/<module>/<snake>.rs` of a domain crate that a generator writes one item into,
/// claimed before anything is written and then written with its module wiring.
#[derive(Debug)]
pub(crate) struct DomainModuleFile {
    module: DomainModule,
    module_dir: PathBuf,
    path: PathBuf,
    snake: String,
}

impl DomainModuleFile {
    /// The file for `name` in `module` of the domain crate whose `src/` is `src`, refused when it
    /// already exists, so the generator stops before it asks or writes anything.
    ///
    /// # Errors
    /// [`CliError::GeneratedFileExists`] when the file exists, or [`CliError::FileIo`] when that
    /// cannot be told.
    #[instrument(skip(src, name), fields(module = module.name(), name = name.snake()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn claim(
        src: &Path,
        module: DomainModule,
        name: &ItemName,
    ) -> Result<Self, CliError> {
        let module_dir = src.join(module.name());
        let path = module_dir.join(format!("{}.rs", name.snake()));
        refuse_existing_file(&path, ExistingFileRefusal::Generated)?;
        Ok(Self {
            module,
            module_dir,
            path,
            snake: name.snake().to_owned(),
        })
    }

    /// Writes `source` to the file, applies `provision` so the domain holds the module and its
    /// features, and declares and re-exports the item in the module's `mod.rs`. Returns whether
    /// `provision` added the module itself.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when a file cannot be read or written, or any error of
    /// [`DomainProvision::apply`].
    #[instrument(skip_all, fields(path = %self.path.display()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn write(
        &self,
        source: &str,
        provision: &DomainProvision,
        ui: &Ui,
    ) -> Result<bool, CliError> {
        write_new_file(&self.path, source, ExistingFileRefusal::Generated)?;
        provision.apply(ui)?;
        let module_mod = self.module_dir.join("mod.rs");
        ensure_re_exported_module(&module_mod, &self.snake)?;
        let declared = provision
            .additions()
            .contains(&DomainAddition::Module(self.module));
        debug!(declared, "wrote the item and declared it in its module");
        Ok(declared)
    }

    /// The snake-case name of the item the file holds, which is also the file's stem.
    pub(crate) fn snake(&self) -> &str {
        &self.snake
    }

    /// The file's path from the project root, `<domain dir>/src/<module>/<snake>.rs`, as a
    /// generator's summary shows it, with `/` separators on every platform.
    pub(crate) fn shown_path(&self, domain: &DomainCrate) -> String {
        format!(
            "{}/src/{}/{}.rs",
            domain.dir(),
            self.module.name(),
            self.snake
        )
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::super::namespace_template::namespace_source;
    use super::*;
    use crate::helpers::{DomainContent, ShopProject, domain_namespaces};

    fn summary() -> ItemName {
        ItemName::parse("summary").unwrap()
    }

    fn claim_in(shop: &ShopProject) -> Result<DomainModuleFile, CliError> {
        DomainModuleFile::claim(
            &shop.path("domain/shop/src"),
            DomainModule::Projections,
            &summary(),
        )
    }

    fn plan_projections(shop: &ShopProject) -> DomainProvision {
        DomainProvision::plan(
            shop.project().root(),
            &DomainCrate::scaffolded_as("shop"),
            &[DomainContent::Projections],
            &[],
        )
        .unwrap()
    }

    #[test]
    fn an_existing_file_is_refused_when_it_is_claimed() {
        let shop = ShopProject::new();
        shop.put("domain/shop/src/projections/summary.rs", "// mine\n");
        let error = claim_in(&shop).expect_err("the file exists");
        assert!(
            matches!(&error, CliError::GeneratedFileExists { path } if path.ends_with("summary.rs")),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_085");
    }

    #[test]
    fn the_shown_path_is_the_domain_relative_path_with_forward_slashes() {
        let shop = ShopProject::new();
        let file = claim_in(&shop).unwrap();
        assert_eq!(
            file.shown_path(&DomainCrate::scaffolded_as("shop")),
            "domain/shop/src/projections/summary.rs"
        );
    }

    #[test]
    fn claiming_writes_nothing() {
        let shop = ShopProject::new();
        claim_in(&shop).unwrap();
        assert!(!shop.path("domain/shop/src/projections").exists());
    }

    #[test]
    fn writing_a_file_into_a_domain_without_the_module_adds_and_declares_it() {
        let shop = ShopProject::new();
        let file = claim_in(&shop).unwrap();
        let provision = plan_projections(&shop);
        let declared = file
            .write("// the projection\n", &provision, &Ui::new(true))
            .unwrap();
        assert!(declared);
        assert_eq!(
            shop.read("domain/shop/src/projections/summary.rs"),
            "// the projection\n"
        );
        let module = shop.read("domain/shop/src/projections/mod.rs");
        assert!(
            module.contains("mod summary;") && module.contains("pub use summary::*;"),
            "{module}"
        );
    }

    #[test]
    fn writing_a_file_into_a_module_the_domain_holds_reports_it_was_not_added() {
        let shop = ShopProject::new();
        plan_projections(&shop).apply(&Ui::new(true)).unwrap();
        let file = claim_in(&shop).unwrap();
        let declared = file
            .write(
                "// the projection\n",
                &plan_projections(&shop),
                &Ui::new(true),
            )
            .unwrap();
        assert!(!declared);
    }

    #[test]
    fn a_glob_re_export_already_written_in_another_form_gets_no_second_one() {
        let shop = ShopProject::new();
        plan_projections(&shop).apply(&Ui::new(true)).unwrap();
        let module = "mod summary;\npub use summary :: *; // the summary\n";
        shop.put("domain/shop/src/projections/mod.rs", module);
        let file = claim_in(&shop).unwrap();
        file.write(
            "// the projection\n",
            &plan_projections(&shop),
            &Ui::new(true),
        )
        .unwrap();
        assert_eq!(shop.read("domain/shop/src/projections/mod.rs"), module);
    }

    #[test]
    fn a_namespace_written_into_the_authz_module_is_found_among_the_domains_namespaces() {
        let shop = ShopProject::new();
        let document = ItemName::parse("document").unwrap();
        let file = DomainModuleFile::claim(
            &shop.path("domain/shop/src"),
            DomainModule::Authz,
            &document,
        )
        .unwrap();
        let provision = DomainProvision::plan(
            shop.project().root(),
            &DomainCrate::scaffolded_as("shop"),
            &[DomainContent::Authz],
            &[],
        )
        .unwrap();
        file.write(&namespace_source(&document), &provision, &Ui::new(true))
            .unwrap();
        let found =
            domain_namespaces(shop.project().root(), &DomainCrate::scaffolded_as("shop")).unwrap();
        assert_eq!(found, ["domain_shop::authz::Document"]);
    }
}
