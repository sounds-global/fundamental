//! `fun generate projection <NAME>`: a domain projection model and its recompute handler.

use tracing::{info, instrument};

use super::projection_template::projection_source;
use super::{
    GenerateProjectionArgs, ModelName, MountKind, MountWiring, MountedItem, ProjectionSource,
    pascalize, target_domain,
};
use crate::commands::scaffold::ScaffoldPrompts;
use crate::helpers::{
    DomainAddition, DomainContent, DomainCrate, DomainModule, DomainProvision, Project,
    ensure_module_decl, refuse_existing_file, write_new_file,
};
use crate::ui::Ui;
use crate::{CliResult, CommandContext};

/// The domain module a projection is written into.
const PROJECTIONS: DomainModule = DomainModule::Projections;

/// Write the projection into the domain crate's `src/projections/`, naming each `--source` model
/// it is recomputed from, and add the `projections` module gated on the `sync-server` feature
/// and the sync features to a domain that lacks them, each reported. Then add it to the
/// `mount_projections!` list of each sync app `--app` names that runs a server; at a terminal
/// without the flag, the apps are chosen from those that depend on the domain and serve
/// projections. Each edit is reported, and a list that cannot be edited is left with a warning
/// and the line to paste.
///
/// # Errors
/// A [`CliError`](crate::CliError) for an invalid name, a `--source` that is no path
/// (`CLI_095`), no project, a project with no domain crate (`CLI_052`), a `--domain` that names
/// no domain (`CLI_087`), several domains and no `--domain` in an unattended run (`CLI_053`), a
/// projection file that already exists (`CLI_085`), an `--app` that names no app (`CLI_009`) or
/// one that does not depend on the domain (`CLI_094`), a select that cannot run, a domain crate
/// or named app whose `Cargo.toml` cannot be read, a sync feature the domain defines differently
/// (`CLI_091`), an app's `src/lib.rs` that cannot be read, or an unwritable file. Each is
/// refused before anything is written.
#[instrument(
    skip(args, ctx),
    fields(name = %args.name, source = ?args.source, domain = args.domain, app = ?args.app),
    err(Debug)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn run(args: GenerateProjectionArgs, ctx: CommandContext) -> CliResult<()> {
    let name = ModelName::parse(&args.name)?;
    let snake = name.snake().to_string();
    let pascal = pascalize(&snake);
    let sources = args
        .source
        .iter()
        .map(|value| ProjectionSource::parse(value))
        .collect::<CliResult<Vec<_>>>()?;

    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    let domain = target_domain(&prompts, &project, args.domain.as_deref())?;
    let src = domain.dir_under(project.root()).join("src");

    let projection_path = src.join(PROJECTIONS.name()).join(format!("{snake}.rs"));
    refuse_existing_file(&projection_path)?;

    // Resolved before anything is written, so a refused `--app` leaves the project as it was.
    let wiring = MountWiring::resolve(
        &prompts,
        &project,
        &domain,
        MountedItem::new(MountKind::Projection, &domain, &pascal),
        args.app.as_deref(),
    )?;
    // Planned before the projection is written, so a conflicting feature leaves the domain untouched.
    let provision =
        DomainProvision::plan(project.root(), &domain, &[DomainContent::Projections], &[])?;
    write_new_file(
        &projection_path,
        &projection_source(&snake, &pascal, &sources),
    )?;
    provision.apply(prompts.ui())?;

    let projections_mod = src.join(PROJECTIONS.name()).join("mod.rs");
    ensure_module_decl(&projections_mod, &format!("mod {snake};"))?;
    ensure_module_decl(&projections_mod, &format!("pub use {snake}::*;"))?;
    let projections_declared = provision
        .additions()
        .contains(&DomainAddition::Module(PROJECTIONS));

    wiring.apply(&project, prompts.ui())?;

    info!(
        projection = %snake,
        sources = sources.len(),
        projections_declared,
        "generated projection"
    );
    print_success(prompts.ui(), &snake, &sources, &domain, &wiring);
    Ok(())
}

/// The summary; when `wiring` wires no app, the line to keep the projection fresh is printed.
fn print_success(
    ui: &Ui,
    snake: &str,
    sources: &[ProjectionSource],
    domain: &DomainCrate,
    wiring: &MountWiring,
) {
    let from = sources
        .iter()
        .map(ProjectionSource::path)
        .collect::<Vec<_>>()
        .join(", ");
    ui.blank();
    ui.section(format!(
        "Generated projection {snake} (from {from}, {})",
        domain.package()
    ));
    ui.detail(format!(
        "{}/src/{}/{snake}.rs",
        domain.dir(),
        PROJECTIONS.name()
    ));
    ui.blank();
    ui.section("Next steps");
    if wiring.wires_nothing() {
        ui.note(
            "keep it fresh — list its marker type in a sync surface's `mount_projections!`, or pass `--app`:",
        );
        ui.code(format!("mount_projections! {{ {} }}", wiring.item().path()));
    }
    ui.note("fill in the handler: read the sources the change touched, return the rows to write");
    ui.blank();
    ui.command("cargo build");
    ui.blank();
}
