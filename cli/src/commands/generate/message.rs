//! `fun generate message <ID>`: a localized message of a domain.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use tracing::{debug, info, instrument};

use super::{GenerateMessageArgs, MessageId, MessageSource, target_domain};
use crate::commands::scaffold::ScaffoldPrompts;
use crate::helpers::{
    DomainContent, DomainCrate, DomainMessages, DomainProvision, Project, write_file,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// Add the message to the domain crate's source-language file, `locales/en/messages.mf2`, so the
/// next build turns it into a typed function of the messages module `m`. A domain without its
/// messages is first given the messages directory, the `build.rs` that builds it, the
/// `messages!()` line and the dependencies they need, each reported. Nothing is mounted in an
/// app: an app says a domain's message by calling its function.
///
/// # Errors
/// A [`CliError`] for an invalid id (`CLI_099`), no project, a project with no domain crate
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
    let domain = target_domain(&prompts, &project, args.domain.as_deref())?;
    let dir = domain.dir_under(project.root());

    // Planned and checked before anything is written, so a refusal leaves the domain as it was.
    let provision =
        DomainProvision::plan(project.root(), &domain, &[DomainContent::Messages], &[])?;
    let source = undeclared_source(&dir, &id, domain.package())?;
    let text = args.text.unwrap_or_else(|| id.default_text());
    let added = source.adding(&id, &text)?;

    provision.apply(prompts.ui())?;
    write_file(source.path(), &added)?;

    info!(
        id = id.as_str(),
        package = domain.package(),
        set_up = !provision.additions().is_empty(),
        "generated message"
    );
    print_success(prompts.ui(), &id, &domain, source.path(), project.root());
    Ok(())
}

/// The source-language file of the crate at `dir` that `id` is added to, read once, after
/// refusing `id` when any source-language file of the crate already declares it.
///
/// # Errors
/// [`CliError::MessageExists`] naming the first file that declares it; [`CliError::Io`] or
/// [`CliError::MessagesUnreadable`] when a file cannot be listed, read or parsed.
#[instrument(skip(dir, id), fields(dir = %dir.display(), id = id.as_str()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn undeclared_source(dir: &Path, id: &MessageId, package: &str) -> Result<MessageSource, CliError> {
    let target = DomainMessages::source_file(dir);
    let mut kept = None;
    for file in source_files(&DomainMessages::source_dir(dir))? {
        let source = MessageSource::read(&file, package)?;
        if source.declares(id) {
            return Err(CliError::MessageExists {
                id: id.as_str().to_owned(),
                path: file.display().to_string(),
            });
        }
        if file == target {
            kept = Some(source);
        }
    }
    match kept {
        Some(source) => Ok(source),
        None => MessageSource::read(&target, package),
    }
}

/// The `.mf2` files of the source language's directory `dir`, in name order; none when it does
/// not exist yet, which is logged.
///
/// # Errors
/// [`CliError::Io`] when the directory exists but cannot be listed.
#[instrument(fields(dir = %dir.display()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn source_files(dir: &Path) -> Result<Vec<PathBuf>, CliError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            debug!(dir = %dir.display(), "no source-language directory yet; no message declared");
            return Ok(Vec::new());
        }
        Err(e) => {
            return Err(CliError::Io {
                path: dir.display().to_string(),
                reason: e.to_string(),
            });
        }
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|e| CliError::Io {
                path: dir.display().to_string(),
                reason: e.to_string(),
            })?
            .path();
        if path.extension().is_some_and(|extension| extension == "mf2") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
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

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;

    fn crate_with(files: &[(&str, &str)]) -> TempDir {
        let dir = TempDir::new().unwrap();
        for (name, text) in files {
            write_file(&DomainMessages::source_dir(dir.path()).join(name), text).unwrap();
        }
        dir
    }

    fn id(value: &str) -> MessageId {
        MessageId::parse(value).unwrap()
    }

    #[test]
    fn a_message_another_file_declares_is_refused_naming_that_file() {
        let dir = crate_with(&[
            ("messages.mf2", DomainMessages::STARTING_SOURCE),
            ("panel.mf2", "@locale en\n---\n[panel]\nsave = Save\n"),
        ]);
        let error = undeclared_source(dir.path(), &id("panel.save"), "domain_shop")
            .expect_err("declared in panel.mf2");
        assert!(
            matches!(&error, CliError::MessageExists { id, path }
                if id == "panel.save" && path.ends_with("panel.mf2")),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_098");
        assert_eq!(error.http_status_code(), 409);
    }

    #[test]
    fn a_new_message_is_added_to_the_source_language_file() {
        let dir = crate_with(&[("messages.mf2", "@locale en\n---\ntitle = Title\n")]);
        let source = undeclared_source(dir.path(), &id("panel.save"), "domain_shop").unwrap();
        assert_eq!(source.path(), DomainMessages::source_file(dir.path()));
        assert!(source.declares(&id("title")));
    }

    #[test]
    fn a_crate_without_a_source_language_directory_starts_from_an_empty_file() {
        let dir = TempDir::new().unwrap();
        let source = undeclared_source(dir.path(), &id("panel.save"), "domain_shop").unwrap();
        assert!(!source.declares(&id("panel.save")));
    }
}
