//! `fun generate event <NAME>`: a domain message type bound to its subject.

use tracing::{info, instrument};

use super::event_template::event_source;
use super::{
    DomainModuleFile, EventSubject, GenerateEventArgs, ItemName, MountKind, MountWiring,
    MountedItem, target_domain,
};
use crate::commands::scaffold::ScaffoldPrompts;
use crate::helpers::{
    AppDomainFeatureEdit, DomainCargoFeature, DomainContent, DomainCrate, DomainModule,
    DomainProvision, Project,
};
use crate::ui::Ui;
use crate::{CliResult, CommandContext};

/// The domain module an event is written into.
const EVENTS: DomainModule = DomainModule::Events;

/// Write the event into the domain crate's `src/events/`, bound to `--subject` (by default
/// `events.<name>`), and add the `events` module gated on the `events` feature, and that
/// feature, to a domain that lacks them, each reported. Then add it to the `mount_messages!`
/// list of each worker app `--app` names; at a terminal without the flag, the apps are chosen
/// from those that depend on the domain and run a worker. Each edit is reported, and a list that
/// cannot be edited is left with a warning and the line to paste. Each such app's dependency on
/// the domain is made to ask for `events`, which the module is built under, when it does not
/// yet; a manifest with no list to ask it in is left with a warning. The handlers that subscribe
/// to the event stay in the app.
///
/// # Errors
/// A [`CliError`](crate::CliError) for an invalid name, a `--subject` no message can be bound to
/// (`CLI_096`), no project, a project with no domain crate (`CLI_052`), a `--domain` that names
/// no domain (`CLI_087`), several domains and no `--domain` in an unattended run (`CLI_053`), an
/// event file that already exists (`CLI_085`), an `--app` that names no app (`CLI_009`) or one
/// that does not depend on the domain (`CLI_094`), a select that cannot run, a domain crate or
/// app it is wired into whose `Cargo.toml` cannot be read, an `events` feature the domain defines
/// differently (`CLI_091`), an app's `src/lib.rs` that cannot be read, or an unwritable file.
/// Each is refused before anything is written.
#[instrument(
    skip(args, ctx),
    fields(name = %args.name, subject = args.subject, domain = args.domain, app = ?args.app),
    err(Debug)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn run(args: GenerateEventArgs, ctx: CommandContext) -> CliResult<()> {
    let name = ItemName::parse(&args.name)?;
    let subject = EventSubject::resolve(args.subject.as_deref(), &name)?;

    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    let domain = target_domain(&prompts, &project, args.domain.as_deref())?;
    let src = domain.dir_under(project.root()).join("src");

    let file = DomainModuleFile::claim(&src, EVENTS, &name)?;

    // Resolved before anything is written, so a refused `--app` leaves the project as it was.
    let wiring = MountWiring::resolve(
        &prompts,
        &project,
        &domain,
        MountedItem::new(MountKind::Event, &domain, name.pascal()),
        args.app.as_deref(),
    )?;
    // Planned before the event is written, so a conflicting feature leaves the domain untouched.
    let provision = DomainProvision::plan(project.root(), &domain, &[DomainContent::Events], &[])?;
    let asks = AppDomainFeatureEdit::plan(
        &project,
        &domain,
        wiring.serving_apps(),
        DomainCargoFeature::Events,
    )?;
    let events_declared = file.write(&event_source(&name, &subject), &provision, prompts.ui())?;

    wiring.apply(&project, prompts.ui())?;
    for ask in &asks {
        ask.apply(&domain, prompts.ui())?;
    }

    info!(
        event = name.snake(),
        subject = subject.as_str(),
        events_declared,
        "generated event"
    );
    print_success(prompts.ui(), &name, &subject, &domain, &wiring);
    Ok(())
}

/// The summary; when `wiring` wires no app, the line to subscribe to the event is printed.
fn print_success(
    ui: &Ui,
    name: &ItemName,
    subject: &EventSubject,
    domain: &DomainCrate,
    wiring: &MountWiring,
) {
    let snake = name.snake();
    ui.blank();
    ui.section(format!(
        "Generated event {snake} (on {}, {})",
        subject.as_str(),
        domain.package()
    ));
    ui.detail(format!("{}/src/{}/{snake}.rs", domain.dir(), EVENTS.name()));
    ui.blank();
    ui.section("Next steps");
    wiring.print_unwired(
        ui,
        "subscribe to it — list it in a worker's `mount_messages!`, or pass `--app`:",
    );
    ui.note("add its fields, then handle it in the app with a `#[subscribe]` handler listed in `mount_workers!`");
    ui.blank();
    ui.command("cargo build");
    ui.blank();
}
