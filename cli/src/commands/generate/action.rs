//! `fun generate action <NAME>`: a domain action and its request/response types.

use std::path::Path;

use tracing::{info, instrument};

use super::action_template::action_source;
use super::{DomainModuleFile, GenerateActionArgs, ItemName, MountKind, MountWiring, MountedItem};
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::helpers::{
    DomainContent, DomainCrate, DomainModule, DomainProvision, Project, ensure_module_decl,
};
use crate::ui::Ui;
use crate::{CliResult, CommandContext};

/// The domain module an action is written into.
const ACTIONS: DomainModule = DomainModule::Actions;

/// Write the action into the domain crate's `src/actions/` and wire its re-exports, adding the
/// `actions` module and its dependencies to a domain that lacks them, each reported. Then add it
/// to the `mount_actions!` list of each app `--app` names, or, at a terminal without the flag,
/// of each app chosen from those that depend on the domain and serve actions; each edit is
/// reported, and a list that cannot be edited is left with a warning and the line to paste.
///
/// # Errors
/// A [`CliError`](crate::CliError) for an invalid name, no project, a project with no domain crate
/// (`CLI_052`), a `--domain` that names no domain (`CLI_087`), several domains and no `--domain`
/// in an unattended run (`CLI_053`), an action file that already exists (`CLI_085`), an `--app`
/// that names no app (`CLI_009`) or one that does not depend on the domain (`CLI_094`), a select
/// that cannot run, a `fun.toml` that cannot be read, a domain crate or named app whose
/// `Cargo.toml` cannot be read, an app's `src/lib.rs` that cannot be read, or an unwritable file.
/// An existing action file is refused before the apps are asked for, and an `--app` before
/// anything is written.
#[instrument(skip(args, ctx), fields(name = %args.name, domain = args.domain, app = ?args.app), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn run(args: GenerateActionArgs, ctx: CommandContext) -> CliResult<()> {
    let name = ItemName::parse(&args.name)?;
    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    generate(
        &name,
        &args,
        &project,
        &prompts,
        &PlanResolver::for_run_without_yes(&prompts),
    )
}

/// What [`run`] does once the name is parsed and the project found: claim the action file,
/// resolve the apps, write the action and wire it.
///
/// It is `run`'s body, split out so the tests can pass a [`Project`] of their own and a
/// `resolver` that fixes whether the run may ask, rather than reading it from the terminal. It
/// runs inside `run`'s span, which carries the name, the domain and the apps and records the
/// error; a span of its own would repeat those fields and log the error twice.
///
/// # Errors
/// What [`run`] refuses after those two steps.
fn generate(
    name: &ItemName,
    args: &GenerateActionArgs,
    project: &Project,
    prompts: &ScaffoldPrompts,
    resolver: &PlanResolver<'_>,
) -> CliResult<()> {
    let domain = resolver.domain_crate(args.domain.as_deref(), project)?;
    let src = domain.dir_under(project.root()).join("src");

    let file = DomainModuleFile::claim(&src, ACTIONS, name)?;

    // Resolved before anything is written, so a refused `--app` leaves the project as it was.
    let wiring = MountWiring::resolve(
        resolver,
        project,
        &domain,
        MountedItem::new(MountKind::Action, &domain, name.pascal()),
        args.app.as_deref(),
    )?;
    // Planned first, so a domain whose manifest cannot be read gets no action file.
    let provision = DomainProvision::plan(project.root(), &domain, &[DomainContent::Actions], &[])?;
    let actions_declared = write_action(&file, &src, name, &provision, prompts.ui())?;

    wiring.apply(project, prompts.ui())?;

    let snake = name.snake();
    info!(action = %snake, path = %format!("/api/{snake}"), actions_declared, "generated action");
    print_success(prompts.ui(), &file, &domain, &wiring);
    Ok(())
}

/// Writes the claimed action `file` with `provision`, and re-exports the `actions` module from
/// the crate root `src/lib.rs` under `src`. Returns whether `provision` added the module.
///
/// The glob re-export in `actions/mod.rs` and this one at the root let a browser stub name the
/// DTOs as `<domain>::{Pascal}Request`.
///
/// It is the one step in which an action differs from the other items a generator writes into a
/// domain module: the root re-export. Writing that and the file together keeps every write of the
/// action under one span.
///
/// # Errors
/// What [`DomainModuleFile::write`] refuses, or [`CliError::FileIo`](crate::CliError::FileIo)
/// when `src/lib.rs` cannot be read or written.
#[instrument(skip_all, fields(name = name.snake(), src = %src.display()))]
fn write_action(
    file: &DomainModuleFile,
    src: &Path,
    name: &ItemName,
    provision: &DomainProvision,
    ui: &Ui,
) -> CliResult<bool> {
    let declared = file.write(&action_source(name), provision, ui)?;
    ensure_module_decl(
        &src.join("lib.rs"),
        None,
        &format!("pub use {}::*;", ACTIONS.name()),
    )?;
    Ok(declared)
}

/// The summary, naming the action's `file`; when `wiring` wires no app, the line to serve the
/// action is printed.
fn print_success(ui: &Ui, file: &DomainModuleFile, domain: &DomainCrate, wiring: &MountWiring) {
    let snake = file.snake();
    ui.blank();
    ui.section(format!("Generated action {snake} ({})", domain.package()));
    ui.detail(file.shown_path(domain));
    ui.blank();
    ui.section("Next steps");
    wiring.print_unwired(
        ui,
        "serve it — list its marker type in a surface's `mount_actions!` (`main.rs`/`lib.rs`), or pass `--app`:",
    );
    ui.note("call it from an island — `mount_actions!` generates the typed stub:");
    ui.code(format!("actions::{snake}(req).await"));
    ui.blank();
    ui.command("cargo build");
    ui.blank();
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;
    use crate::CliError;
    use crate::helpers::ShopProject;

    const MINE: &str = "// edited by hand\n";

    /// The project with the action `greet` already in its domain, edited by hand.
    fn shop_with_greet() -> ShopProject {
        let shop = ShopProject::new();
        shop.put("domain/shop/src/actions/greet.rs", MINE);
        shop
    }

    fn generate_greet(shop: &ShopProject, app: Option<&[&str]>) -> CliResult<()> {
        generate_named(shop, "greet", app)
    }

    /// Generates the action `action` into the shop, naming `app` with `--app` when given.
    fn generate_named(shop: &ShopProject, action: &str, app: Option<&[&str]>) -> CliResult<()> {
        let args = GenerateActionArgs {
            name: action.to_owned(),
            domain: None,
            app: app.map(|apps| apps.iter().map(|&app| app.to_owned()).collect()),
        };
        let name = ItemName::parse(&args.name)?;
        let prompts = ScaffoldPrompts::new(CommandContext::new(true));
        generate(
            &name,
            &args,
            shop.project(),
            &prompts,
            &PlanResolver::new(&prompts, false),
        )
    }

    fn assert_refused_as_existing(result: CliResult<()>) {
        let error = result.expect_err("the action exists");
        assert!(
            matches!(&error, CliError::GeneratedFileExists { path } if path.ends_with("greet.rs")),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_085");
    }

    #[test]
    fn an_existing_action_is_refused_and_left_as_it_is() {
        let shop = shop_with_greet();
        assert_refused_as_existing(generate_greet(&shop, None));
        assert_eq!(shop.read("domain/shop/src/actions/greet.rs"), MINE);
        assert!(!shop.path("domain/shop/src/actions/mod.rs").exists());
        assert!(!shop.path("domain/shop/src/lib.rs").exists());
    }

    #[test]
    fn an_existing_action_is_refused_before_the_apps_are_resolved() {
        // An app `fun.toml` does not declare would be refused (`CLI_009`) by the resolution that
        // also holds the app select; the existing file is refused first.
        let shop = shop_with_greet();
        assert_refused_as_existing(generate_greet(&shop, Some(&["nosuch"])));
    }

    #[test]
    fn a_second_action_adds_no_second_re_export_to_the_crate_root() {
        let shop = ShopProject::new();
        generate_named(&shop, "greet", None).unwrap();
        generate_named(&shop, "farewell", None).unwrap();
        let root = shop.read("domain/shop/src/lib.rs");
        assert_eq!(root.matches("pub use actions::*;").count(), 1, "{root}");
    }

    #[test]
    fn a_second_action_keeps_a_re_export_spaced_otherwise_as_the_only_one() {
        let shop = ShopProject::new();
        generate_named(&shop, "greet", None).unwrap();
        let root = shop
            .read("domain/shop/src/lib.rs")
            .replace("pub use actions::*;", "pub use actions :: *; // actions");
        shop.put("domain/shop/src/lib.rs", &root);
        generate_named(&shop, "farewell", None).unwrap();
        assert_eq!(shop.read("domain/shop/src/lib.rs"), root);
    }
}
