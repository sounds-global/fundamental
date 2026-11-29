//! `fun generate action <NAME>`: a domain action and its request/response types.

use tracing::{info, instrument};

use super::action_template::action_source;
use super::{GenerateActionArgs, ItemName, MountKind, MountWiring, MountedItem, target_domain};
use crate::commands::scaffold::ScaffoldPrompts;
use crate::helpers::{
    DomainContent, DomainCrate, DomainProvision, ExistingFileRefusal, Project, ensure_module_decl,
    write_new_file,
};
use crate::ui::Ui;
use crate::{CliResult, CommandContext};

/// Write the action into the domain crate's `src/actions/` and wire its re-exports, adding the
/// `actions` module and its dependencies to a domain that lacks them, each reported. Then add it
/// to the `mount_actions!` list of each app `--app` names, or, at a terminal without the flag,
/// of each app chosen from those that depend on the domain and serve actions; each edit is
/// reported, and a list that cannot be edited is left with a warning and the line to paste.
///
/// # Errors
/// A [`CliError`](crate::CliError) for an invalid name, no project, a project with no domain crate
/// (`CLI_052`), a `--domain` that names no domain (`CLI_087`), several domains and no `--domain`
/// in an unattended run (`CLI_053`), an `--app` that names no app (`CLI_009`) or one that does
/// not depend on the domain (`CLI_094`), a select that cannot run, a `fun.toml` that cannot be
/// read, a domain crate or named app whose `Cargo.toml` cannot be read, an action file that
/// already exists, an app's `src/lib.rs` that cannot be read, or an unwritable file. An `--app`
/// is refused before anything is written.
#[instrument(skip(args, ctx), fields(name = %args.name, domain = args.domain, app = ?args.app), err(Debug))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn run(args: GenerateActionArgs, ctx: CommandContext) -> CliResult<()> {
    let name = ItemName::parse(&args.name)?;
    let snake = name.snake();

    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    let domain = target_domain(&prompts, &project, args.domain.as_deref())?;
    let dir = domain.dir_under(project.root());
    let src = dir.join("src");

    let action_path = src.join("actions").join(format!("{snake}.rs"));
    // Resolved before anything is written, so a refused `--app` leaves the project as it was.
    let wiring = MountWiring::resolve(
        &prompts,
        &project,
        &domain,
        MountedItem::new(MountKind::Action, &domain, name.pascal()),
        args.app.as_deref(),
    )?;
    // Planned first, so a domain whose manifest cannot be read gets no action file.
    let provision = DomainProvision::plan(project.root(), &domain, &[DomainContent::Actions], &[])?;
    write_new_file(
        &action_path,
        &action_source(&name),
        ExistingFileRefusal::Generated,
    )?;
    provision.apply(prompts.ui())?;

    // The glob re-export lets a browser stub name the DTOs as `<domain>::{Pascal}Request`.
    let actions_mod = src.join("actions").join("mod.rs");
    ensure_module_decl(&actions_mod, None, &format!("mod {snake};"))?;
    ensure_module_decl(&actions_mod, None, &format!("pub use {snake}::*;"))?;
    ensure_module_decl(&src.join("lib.rs"), None, "pub use actions::*;")?;

    wiring.apply(&project, prompts.ui())?;

    info!(action = %snake, path = %format!("/api/{snake}"), "generated action");
    print_success(prompts.ui(), snake, &domain, &wiring);
    Ok(())
}

/// The summary; when `wiring` wires no app, the line to serve the action is printed.
fn print_success(ui: &Ui, snake: &str, domain: &DomainCrate, wiring: &MountWiring) {
    ui.blank();
    ui.section(format!("Generated action {snake} ({})", domain.package()));
    ui.detail(format!("{}/src/actions/{snake}.rs", domain.dir()));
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
