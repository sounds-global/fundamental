//! `fun generate namespace <NAME>`: a domain authorization object type.

use tracing::{info, instrument};

use super::namespace_template::namespace_source;
use super::{
    DomainModuleFile, GenerateNamespaceArgs, ItemName, MountKind, MountList, MountWiring,
    MountedItem, target_domain,
};
use crate::commands::scaffold::ScaffoldPrompts;
use crate::helpers::{
    AppDomainFeatureEdit, DomainCargoFeature, DomainContent, DomainCrate, DomainModule,
    DomainProvision, Project,
};
use crate::ui::Ui;
use crate::{CliResult, CommandContext};

/// The domain module a namespace is written into.
const AUTHZ: DomainModule = DomainModule::Authz;

/// Write the namespace into the domain crate's `src/authz/`, and add the `authz` module gated on
/// the `authz` feature, and that feature, to a domain that lacks them, each reported. Then add
/// it to the `assemble_schema!` list of each app `--app` names; at a terminal without the flag,
/// the apps are chosen from those that depend on the domain. Each edit is reported. An app with
/// no `src/authz.rs` is left to `fun add authz`, which is said with the line it will hold; a list
/// that cannot be edited is left with a warning and the line to paste. Each app whose schema is
/// edited is made to ask its dependency on the domain for `authz` when it does not yet.
///
/// # Errors
/// A [`CliError`](crate::CliError) for an invalid name, no project, a project with no domain
/// crate (`CLI_052`), a `--domain` that names no domain (`CLI_087`), several domains and no
/// `--domain` in an unattended run (`CLI_053`), a namespace file that already exists (`CLI_085`),
/// an `--app` that names no app (`CLI_009`) or one that does not depend on the domain
/// (`CLI_094`), a select that cannot run, a domain crate or app whose `Cargo.toml` cannot be
/// read, an `authz` feature the domain defines differently (`CLI_091`), or an unwritable file.
/// Each is refused before anything is written.
#[instrument(
    skip(args, ctx),
    fields(name = %args.name, domain = args.domain, app = ?args.app),
    err(Debug)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn run(args: GenerateNamespaceArgs, ctx: CommandContext) -> CliResult<()> {
    let name = ItemName::parse(&args.name)?;

    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    let domain = target_domain(&prompts, &project, args.domain.as_deref())?;
    let src = domain.dir_under(project.root()).join("src");

    let file = DomainModuleFile::claim(&src, AUTHZ, &name)?;

    // Resolved before anything is written, so a refused `--app` leaves the project as it was.
    let wiring = MountWiring::resolve(
        &prompts,
        &project,
        &domain,
        MountedItem::new(MountKind::Namespace, &domain, name.pascal()),
        args.app.as_deref(),
    )?;
    // Planned before the namespace is written, so a conflicting feature leaves the domain
    // untouched.
    let provision = DomainProvision::plan(project.root(), &domain, &[DomainContent::Authz], &[])?;
    // Only an app that assembles a schema names the namespace; `fun add authz` asks for the
    // feature of one that does not yet.
    let assembling = wiring.serving_apps().filter(|app| {
        project
            .app_dir(app)
            .join(MountList::Namespaces.file())
            .is_file()
    });
    let asks =
        AppDomainFeatureEdit::plan(&project, &domain, assembling, DomainCargoFeature::Authz)?;
    let authz_declared = file.write(&namespace_source(&name), &provision, prompts.ui())?;

    wiring.apply(&project, prompts.ui())?;
    for ask in &asks {
        ask.apply(&domain, prompts.ui())?;
    }

    info!(
        namespace = name.snake(),
        authz_declared, "generated namespace"
    );
    print_success(prompts.ui(), &name, &domain, &wiring);
    Ok(())
}

/// The summary; when `wiring` wires no app, the line that assembles the namespace is printed.
fn print_success(ui: &Ui, name: &ItemName, domain: &DomainCrate, wiring: &MountWiring) {
    let snake = name.snake();
    ui.blank();
    ui.section(format!(
        "Generated namespace {snake} ({})",
        domain.package()
    ));
    ui.detail(format!("{}/src/{}/{snake}.rs", domain.dir(), AUTHZ.name()));
    ui.blank();
    ui.section("Next steps");
    wiring.print_unwired(
        ui,
        "check permissions on it — list it in an app's `assemble_schema!` (in its src/authz.rs, which `fun add authz` writes), or pass `--app`:",
    );
    ui.note("add its relations, each a variant with its `#[relation(...)]` rule");
    ui.blank();
    ui.command("cargo build");
    ui.blank();
}
