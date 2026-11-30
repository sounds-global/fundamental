//! `fun generate message <ID>`: a localized message of a domain.

use std::path::Path;

use tracing::{debug, info, instrument};

use super::{GenerateMessageArgs, MessageId, SourceLanguage};
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::helpers::{DomainContent, DomainCrate, DomainProvision, Project, write_file};
use crate::ui::Ui;
use crate::{CliResult, CommandContext};

/// Add the message to the domain crate's source-language file, `locales/en/messages.mf2`, so the
/// next build turns it into a typed function of the messages module `m`. A domain without its
/// messages is first given the messages directory, the `build.rs` that builds it, the
/// `messages!()` line and the dependencies they need, each reported. Nothing is mounted in an
/// app: an app says a domain's message by calling its function.
///
/// # Errors
/// A [`CliError`](crate::CliError) for an invalid id (`CLI_099`), no project, a project with no domain crate
/// (`CLI_052`), a `--domain` that names no domain (`CLI_087`), several domains and no `--domain`
/// in an unattended run (`CLI_053`), a select that cannot run, a domain crate whose `Cargo.toml`
/// cannot be read, a `build.rs` that builds something else (`CLI_101`), a source-language file
/// that cannot be read or is not MessageFormat 2 (`CLI_076`), a message that already exists
/// (`CLI_098`), a `--text` that is no one-line message (`CLI_100`), or an unwritable file. Each
/// is refused before anything is written.
#[instrument(
    skip(args, ctx),
    fields(name = %args.name, domain = args.domain, text = args.text),
    err(Debug)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn run(args: GenerateMessageArgs, ctx: CommandContext) -> CliResult<()> {
    let id = MessageId::parse(&args.name)?;

    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    let domain = PlanResolver::for_run_without_yes(&prompts)
        .domain_crate(args.domain.as_deref(), &project)?;
    let dir = domain.dir_under(project.root());

    // Planned and checked before anything is written, so a refusal leaves the domain as it was.
    let provision =
        DomainProvision::plan(project.root(), &domain, &[DomainContent::Messages], &[])?;
    let source = SourceLanguage::read(&dir, domain.package())?;
    let text = args.text.unwrap_or_else(|| id.default_text());
    let (file, added) = source.adding(&id, &text)?;

    provision.apply(prompts.ui())?;
    write_file(file, &added)?;

    info!(
        id = id.as_str(),
        package = domain.package(),
        set_up = !provision.additions().is_empty(),
        "generated message"
    );
    print_success(prompts.ui(), &id, &domain, file, project.root());
    Ok(())
}

/// The summary: the file, the function the build makes of the message, and what comes next.
fn print_success(ui: &Ui, id: &MessageId, domain: &DomainCrate, file: &Path, root: &Path) {
    let shown = file.strip_prefix(root).unwrap_or_else(|_| {
        debug!(
            file = %file.display(),
            root = %root.display(),
            "the message file lies outside the project root; its whole path is shown"
        );
        file
    });
    ui.blank();
    ui.section(format!(
        "Generated message {} ({})",
        id.as_str(),
        domain.package()
    ));
    ui.detail(shown.display().to_string());
    ui.blank();
    ui.section("Next steps");
    ui.note("after the next build, say it by calling its function:");
    ui.code(format!("{}::m::{}", domain.crate_name(), id.path()));
    ui.note(format!(
        "translate it into each other language under {}/locales/; `fun messages check` passes once code says it",
        domain.dir()
    ));
    ui.blank();
    ui.command("cargo build");
    ui.blank();
}
