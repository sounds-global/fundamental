//! `fun generate projection <NAME>`: a domain projection model and its recompute handler.

use tracing::{info, instrument};

use super::projection_template::projection_template;
use super::{
    DomainModuleFile, GenerateProjectionArgs, ItemName, MountKind, MountWiring, MountedItem,
    ProjectionSource,
};
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::helpers::{DomainContent, DomainCrate, DomainModule, DomainProvision, Project};
use crate::ui::Ui;
use crate::{CliResult, CommandContext};

/// The domain module a projection is written into.
const PROJECTIONS: DomainModule = DomainModule::Projections;

/// Write the projection into the domain crate's `src/projections/`, naming each `--source` model
/// it is recomputed from, and add the `projections` module gated on the `sync-server` feature
/// and the sync features to a domain that lacks them, each reported; adding `sync-server`, which
/// pulls sqlx, adds the `sqlx-sqlite` patch to a workspace that lacks it, and reports it. Then
/// add it to the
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
    fields(name = %args.name, source = ?args.source, domain = args.domain, app = ?args.app)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
pub(crate) fn run(args: GenerateProjectionArgs, ctx: CommandContext) -> CliResult<()> {
    let name = ItemName::parse(&args.name)?;
    let sources = args
        .source
        .iter()
        .map(|value| ProjectionSource::parse(value))
        .collect::<CliResult<Vec<_>>>()?;

    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    let resolver = PlanResolver::for_run_without_yes(&prompts);
    let domain = resolver.domain_crate(args.domain.as_deref(), &project)?;
    let src = domain.dir_under(project.root()).join("src");

    let file = DomainModuleFile::claim(&src, PROJECTIONS, &name)?;

    // Resolved before anything is written, so a refused `--app` leaves the project as it was.
    let wiring = MountWiring::resolve(
        &resolver,
        &project,
        &domain,
        MountedItem::new(MountKind::Projection, &domain, name.pascal()),
        args.app.as_deref(),
    )?;
    // Planned before the projection is written, so a conflicting feature leaves the domain untouched.
    let mut provision =
        DomainProvision::plan(project.root(), &domain, &[DomainContent::Projections], &[])?;
    provision.plan_sqlx_sqlite_patch()?;
    let projections_declared = file.write(
        &projection_template(&name, &sources),
        &provision,
        prompts.ui(),
    )?;

    wiring.apply(&project, prompts.ui())?;

    info!(
        projection = name.snake(),
        sources = sources.len(),
        projections_declared,
        "generated projection"
    );
    print_success(prompts.ui(), &sources, &file, &domain, &wiring);
    Ok(())
}

/// The summary; when `wiring` wires no app, the line to keep the projection fresh is printed.
fn print_success(
    ui: &Ui,
    sources: &[ProjectionSource],
    file: &DomainModuleFile,
    domain: &DomainCrate,
    wiring: &MountWiring,
) {
    let snake = file.snake();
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
    ui.detail(file.shown_path(domain));
    ui.blank();
    ui.section("Next steps");
    wiring.print_unwired(
        ui,
        "keep it fresh — list its marker type in a sync surface's `mount_projections!`, or pass `--app`:",
    );
    ui.note("fill in the handler: read the sources the change touched, return the rows to write");
    ui.blank();
    ui.command("cargo build");
    ui.blank();
}
