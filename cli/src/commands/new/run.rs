//! Entry point for `fun new`: resolve every choice, confirm the plan, and generate the workspace.

use std::path::PathBuf;

use tracing::instrument;

use super::NewArgs;
use super::generate::ProjectFiles;
use crate::commands::scaffold::{DEFAULT_SOCKET_PORT, PlanResolver, ProjectPlan, ScaffoldPrompts};
use crate::engine::Engine;
use crate::helpers::{AppDomains, DomainCrate, FUNDAMENTAL_GIT};
use crate::ui::Ui;
use crate::{CliResult, CommandContext};

/// Resolve every choice, confirm the plan, and scaffold the project.
///
/// # Errors
/// A [`CliError`](crate::CliError) for an invalid or missing name, an invalid `--domain`, a
/// scaffold file that already exists in the target directory, an unknown `--with` or `--db`, a
/// failed prompt, or unwritable files.
#[instrument(
    skip(args, ctx),
    fields(name = ?args.name, domain = ?args.domain, with = ?args.with, app = ?args.app, yes = args.yes)
)]
pub(crate) fn run(args: NewArgs, ctx: CommandContext) -> CliResult<()> {
    let prompts = ScaffoldPrompts::new(ctx);
    prompts.intro();

    // Prompt only when attended, so a scripted run never blocks.
    let resolver = PlanResolver::for_run(&prompts, args.yes);

    let name = resolver.name(args.name.as_deref())?;
    let path = args.path.clone().unwrap_or_else(|| PathBuf::from(&name));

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
    // Checked before the review, so a scaffold that would overwrite a file is refused before
    // anything is written.
    let files = ProjectFiles::of(&plan).refuse_existing()?;

    if !confirm(&prompts, &plan, resolver.interactive())? {
        prompts.ui().status("cancelled — nothing was written");
        return Ok(());
    }

    files.write()?;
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
    ui.note(format!(
        "`fundamental` is fetched from {FUNDAMENTAL_GIT} (to use a local checkout, change its `git` line to a `path`)"
    ));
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
    if plan.typedb_app().is_some() {
        ui.note("TypeDB: `fun generate model <Name> --db typeql` adds a model, `fun migrate generate <name>` writes its migration, the app opens the pool itself when it serves (`served.typeql_pool(\"default\")`), and with `[local]` apexes declared `fun local up` starts a local server");
    }
    ui.blank();
}
