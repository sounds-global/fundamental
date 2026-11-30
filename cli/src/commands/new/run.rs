//! Entry point for `fun new`: resolve every choice, confirm the plan, and generate the workspace.

use std::path::PathBuf;

use tracing::instrument;

use super::NewArgs;
use super::generate::generate;
use crate::commands::scaffold::{DEFAULT_SOCKET_PORT, PlanResolver, ProjectPlan, ScaffoldPrompts};
use crate::engine::Engine;
use crate::helpers::{AppDomains, DomainCrate};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// Resolve every choice, confirm the plan, and scaffold the project.
///
/// # Errors
/// A [`CliError`] for an invalid or missing name, an invalid `--domain`, an existing directory,
/// an unknown `--with` or `--db`, a failed prompt, or unwritable files.
#[instrument(
    skip(args, ctx),
    fields(name = ?args.name, domain = ?args.domain, with = ?args.with, app = ?args.app, yes = args.yes),
    err(Debug)
)]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn run(args: NewArgs, ctx: CommandContext) -> CliResult<()> {
    let prompts = ScaffoldPrompts::new(ctx);
    prompts.intro();

    // Prompt only when attended, so a scripted run never blocks.
    let resolver = PlanResolver::for_run(&prompts, args.yes);

    let name = resolver.name(args.name.as_deref())?;
    let path = args.path.clone().unwrap_or_else(|| PathBuf::from(&name));
    if path.exists() {
        return Err(CliError::DirectoryExists {
            path: path.display().to_string(),
        });
    }

    let domain = resolver.domain(args.domain.as_deref(), &name)?;
    let contents = resolver.domain_contents(args.with.as_deref())?;
    let surfaces = resolver.surfaces(args.surfaces.as_deref())?;
    let app = resolver.app(args.app.as_deref(), &surfaces)?;
    let port = resolver.port(args.port, &surfaces, DEFAULT_SOCKET_PORT);
    let mut databases = resolver.databases(args.db.as_deref(), &surfaces)?;
    let sync_store = resolver.sync_store(args.sync_store.as_deref())?;
    // The slice-store backend must be among the wired databases.
    if let Some(engine) = &sync_store
        && !databases.contains(engine)
    {
        databases.push(engine.clone());
    }
    let tailwind = resolver.tailwind(args.tailwind, &surfaces)?;

    let domains = AppDomains::one(DomainCrate::scaffolded(&domain));
    let plan = ProjectPlan::new(&name, path, &surfaces, domains)
        .with_contents(contents)
        .with_app(&app)
        .with_socket_port(port)
        .with_databases(databases)
        .with_sync_store(sync_store)
        .with_tailwind(tailwind);

    if !confirm(&prompts, &plan, resolver.interactive())? {
        prompts.ui().status("cancelled — nothing was written");
        return Ok(());
    }

    generate(&plan)?;
    print_success(prompts.ui(), &plan);
    Ok(())
}

/// Interactive runs ask; non-interactive runs print the plan and proceed.
fn confirm(prompts: &ScaffoldPrompts, plan: &ProjectPlan, interactive: bool) -> CliResult<bool> {
    print_plan(prompts.ui(), plan);
    if interactive {
        return prompts.confirm("project");
    }
    prompts
        .ui()
        .note("non-interactive: creating without confirmation");
    Ok(true)
}

fn print_plan(ui: &Ui, plan: &ProjectPlan) {
    ui.blank();
    ui.section("Review");
    ui.detail(format!("project   {}", plan.name));
    ui.detail(format!("path      {}", plan.path.display()));
    ui.detail(format!(
        "domain    {}/ ({})",
        plan.scaffolded_domain().dir(),
        plan.scaffolded_domain().package()
    ));
    ui.detail(format!("holds     {}", contents_label(plan)));
    if plan.has_app() {
        ui.detail(format!(
            "app       {} · {}",
            plan.app_name,
            surfaces_label(plan)
        ));
        if plan.socket {
            ui.detail(format!("socket    :{}", plan.socket_port));
        }
        if plan.web {
            ui.detail(format!(
                "tailwind  {}",
                if plan.tailwind { "yes" } else { "no" }
            ));
        }
        if !plan.databases.is_empty() {
            ui.detail(format!("database  {}", databases_label(plan)));
        }
    } else {
        ui.detail("library   no runtime surfaces");
    }
    ui.blank();
}

/// What the domain holds, as the review lists it: the chosen contents, or that it is bare.
fn contents_label(plan: &ProjectPlan) -> String {
    if plan.contents.as_slice().is_empty() {
        return "nothing yet (a bare crate; generators add what they need)".to_owned();
    }
    plan.contents
        .as_slice()
        .iter()
        .map(|content| content.name())
        .collect::<Vec<_>>()
        .join(", ")
}

fn surfaces_label(plan: &ProjectPlan) -> String {
    let mut names = Vec::new();
    if plan.worker {
        names.push("worker");
    }
    if plan.socket {
        names.push("socket");
    }
    if plan.api {
        names.push("api");
    }
    if plan.web {
        names.push("web");
    }
    if plan.sync {
        names.push("sync");
    }
    names.join(", ")
}

fn databases_label(plan: &ProjectPlan) -> String {
    plan.databases
        .iter()
        .map(Engine::dir_name)
        .collect::<Vec<_>>()
        .join(", ")
}

fn print_success(ui: &Ui, plan: &ProjectPlan) {
    ui.blank();
    ui.section(format!("Created {}", plan.name));
    ui.detail(plan.path.display());
    ui.detail(format!(
        "{} ({}, the domain crate)",
        plan.scaffolded_domain().dir(),
        plan.scaffolded_domain().package()
    ));
    if plan.has_app() {
        ui.detail(format!("app {} · {}", plan.app_name, surfaces_label(plan)));
    } else {
        ui.detail("library only — no runtime surfaces");
    }

    ui.blank();
    ui.section("Next steps");
    ui.command(format!("cd {}", plan.path.display()));
    ui.command("cargo run");
    ui.note(
        "`fundamental` is pulled from git over SSH — ensure your key has repo access (or patch a local path)",
    );
    if plan.worker {
        ui.note(format!(
            "configure NATS under [apps.{}] in fun.toml",
            plan.app_name
        ));
    }
    if !plan.databases.is_empty() {
        ui.note(format!(
            "set your database connection under [apps.{}.database] in fun.toml",
            plan.app_name
        ));
    }
    ui.blank();
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::helpers::logged;

    fn args_for(path: PathBuf) -> NewArgs {
        NewArgs {
            name: Some("shop".to_owned()),
            path: Some(path),
            domain: None,
            with: None,
            surfaces: None,
            app: None,
            port: None,
            db: None,
            sync_store: None,
            tailwind: false,
            yes: true,
        }
    }

    /// The error is logged once, by `run`'s span, as the error leaves it, by which time the
    /// failing helper's span has closed. So the event carries `run`'s context, and the helper's
    /// span is shown to be the write that failed by the path it names: the one write attempted,
    /// of a file inside the directory the error's cause could not create.
    #[test]
    fn a_failed_write_is_logged_once_by_the_command_with_its_cause_after_the_failing_helpers_span()
    {
        let tmp = TempDir::new().expect("tempdir");
        let blocker = tmp.path().join("blocker");
        fs::write(&blocker, b"a file, not a directory").expect("writes the blocker");
        let root = blocker.join("shop");

        let (result, logs) = logged(|| run(args_for(root.clone()), CommandContext::new(true)));

        let err = result.expect_err("the project directory cannot be created under a file");
        assert!(
            matches!(&err, CliError::FileIo { path, .. } if *path == root.display().to_string()),
            "{err:?}"
        );
        let lines: Vec<&str> = logs.lines().collect();
        let errors: Vec<usize> = (0..lines.len())
            .filter(|at| lines[*at].contains(" ERROR "))
            .collect();
        assert_eq!(errors.len(), 1, "{logs}");
        let error = lines[errors[0]];
        assert!(error.contains(" run{"), "{logs}");
        assert!(
            error.contains(&format!("path: \"{}\"", root.display())),
            "{logs}"
        );
        assert!(error.contains("kind: NotADirectory"), "{logs}");
        assert!(!error.contains(":write_file{"), "{logs}");

        let writes: Vec<usize> = (0..lines.len())
            .filter(|at| lines[*at].contains(" run{"))
            .filter(|at| lines[*at].ends_with("fun::helpers::write_file: new"))
            .collect();
        assert_eq!(writes.len(), 1, "one write is attempted: {logs}");
        let failing = format!("write_file{{path={}}}", root.join("fun.toml").display());
        assert!(lines[writes[0]].contains(&failing), "{logs}");
        assert!(writes[0] < errors[0], "{logs}");
    }
}
