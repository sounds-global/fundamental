//! `fun generate action <NAME>`: a domain action and its request/response types.

use tracing::{info, instrument};

use super::action_template::action_source;
use super::{GenerateActionArgs, ModelName, pascalize, target_domain};
use crate::commands::scaffold::ScaffoldPrompts;
use crate::helpers::{
    DomainContent, DomainCrate, DomainProvision, Project, ensure_module_decl, write_new_file,
};
use crate::ui::Ui;
use crate::{CliResult, CommandContext};

/// Write the action into the domain crate's `src/actions/` and wire its re-exports, adding the
/// `actions` module and its dependencies to a domain that lacks them, each reported.
///
/// # Errors
/// A [`CliError`](crate::CliError) for an invalid name, no project, a project with no domain crate
/// (`CLI_052`), a `--domain` that names no domain (`CLI_087`), several domains and no `--domain`
/// in an unattended run (`CLI_053`), a select that cannot run, a domain crate whose `Cargo.toml`
/// cannot be read, an action file that already exists, or an unwritable file.
#[instrument(skip(args, ctx), fields(name = %args.name, domain = args.domain), err(Debug))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn run(args: GenerateActionArgs, ctx: CommandContext) -> CliResult<()> {
    let name = ModelName::parse(&args.name)?;
    let snake = name.snake().to_string();
    let pascal = pascalize(&snake);

    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    let domain = target_domain(&prompts, &project, args.domain.as_deref())?;
    let dir = domain.dir_under(project.root());
    let src = dir.join("src");

    let action_path = src.join("actions").join(format!("{snake}.rs"));
    // Planned first, so a domain whose manifest cannot be read gets no action file.
    let provision = DomainProvision::plan(project.root(), &domain, &[DomainContent::Actions], &[])?;
    write_new_file(&action_path, &action_source(&snake, &pascal))?;
    provision.apply()?;
    provision.report(prompts.ui());

    // The glob re-export lets a browser stub name the DTOs as `<domain>::{Pascal}Request`.
    let actions_mod = src.join("actions").join("mod.rs");
    ensure_module_decl(&actions_mod, &format!("mod {snake};"))?;
    ensure_module_decl(&actions_mod, &format!("pub use {snake}::*;"))?;
    ensure_module_decl(&src.join("lib.rs"), "pub use actions::*;")?;

    info!(action = %snake, path = %format!("/api/{snake}"), "generated action");
    print_success(prompts.ui(), &snake, &pascal, &domain);
    Ok(())
}

fn print_success(ui: &Ui, snake: &str, pascal: &str, domain: &DomainCrate) {
    ui.blank();
    ui.section(format!("Generated action {snake} ({})", domain.package()));
    ui.detail(format!("{}/src/actions/{snake}.rs", domain.dir()));
    ui.blank();
    ui.section("Next steps");
    ui.note(
        "serve it — list its marker type in a surface's `mount_actions!` (`main.rs`/`lib.rs`):",
    );
    ui.code(format!(
        "mount_actions! {{ {}::{pascal} }}",
        domain.crate_name()
    ));
    ui.note("call it from an island — `mount_actions!` generates the typed stub:");
    ui.code(format!("actions::{snake}(req).await"));
    ui.blank();
    ui.command("cargo build");
    ui.blank();
}
