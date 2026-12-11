//! `fun add app <name>`: add a new app crate to an existing project.

use super::AddAppArgs;
use crate::commands::new::{CheckedScaffoldFiles, app_crate_scaffold};
use crate::commands::scaffold::{PlanResolver, ProjectName, ProjectPlan, ScaffoldPrompts};
use crate::engine::Engine;
use crate::helpers::{Manifest, Project, StagedDomains, WorkerSample, WorkspaceManifest};
use crate::ui::Ui;
use crate::{CliResult, CommandContext};
use fundamental::Validate;
use std::path::Path;
use tracing::{debug, instrument};

/// Scaffold `apps/<name>/`, register it in `fun.toml` and the workspace, as a `fun new` app.
///
/// # Errors
/// A [`CliError`](crate::CliError) for an invalid name, no project, an existing app, an unknown
/// `--db`, a `--domain` naming no domain, several domains and no `--domain` in an unattended
/// run, a domain that defines a feature the app needs differently, a file already where the app
/// crate writes one ([`CliError::ScaffoldFilesExist`](crate::CliError::ScaffoldFilesExist)), a
/// failed prompt, or an unwritable file. No file of the app crate is ever replaced. A feature a
/// domain lacks is added to it, and reported. A worker's sample message is written into the
/// `events` module of the app's first domain, with the module and its feature when the domain
/// lacks them; one the domain already has is kept. An app that pulls sqlx, through a server
/// surface or a SQL database, adds the `sqlx-sqlite` patch to a workspace that lacks it, and
/// reports it.
#[instrument(
    skip(args, ctx),
    fields(name = %args.name, domain = ?args.domain, yes = args.yes)
)]
pub(crate) fn run(args: AddAppArgs, ctx: CommandContext) -> CliResult<()> {
    ProjectName::new(&args.name).validate()?;

    let project = Project::discover()?;
    let mut manifest = Manifest::load(&project.manifest_path())?;

    if manifest.has_app(&args.name) {
        return Err(crate::CliError::AlreadyExists {
            what: "app".to_string(),
            name: args.name.clone(),
        });
    }

    let prompts = ScaffoldPrompts::new(ctx);
    let resolver = PlanResolver::for_run(&prompts, args.yes);

    let surfaces = resolver.surfaces(args.surfaces.as_deref())?;
    let port = resolver.port(args.port, &surfaces, socket_port_for(&args.name));
    let mut databases = resolver.databases(args.db.as_deref(), &surfaces)?;
    let sync_store = resolver.sync_store(args.sync_store.as_deref())?;
    if let Some(engine) = &sync_store
        && !databases.contains(engine)
    {
        databases.push(engine.clone());
    }
    let tailwind = resolver.tailwind(args.tailwind, &surfaces)?;

    let app_dir = project.app_dir(&args.name);
    let domains = resolver.app_domains(args.domain.as_deref(), &project)?;
    let plan = ProjectPlan::new(&args.name, app_dir.clone(), &surfaces, domains)
        .with_app(&args.name)
        .with_socket_port(port)
        .with_databases(databases)
        .with_sync_store(sync_store)
        .with_tailwind(tailwind);
    // Checked before the review, so a file in the crate's way is refused before anything is
    // written, as `fun new` refuses one.
    let files = planned_app_crate(&plan)?;
    // Staged before the review, so a conflicting definition is refused before anything is written.
    let staged = stage_domains(&project, &plan)?;

    if !confirm(&prompts, &plan, resolver.interactive())? {
        prompts.ui().status("cancelled — nothing was written");
        return Ok(());
    }

    staged.apply(prompts.ui())?;
    files.write_new()?;

    manifest.add_app(&args.name, &surfaces, port)?;
    for engine in &plan.databases {
        manifest.add_database(&args.name, &plan.app_crate_name, engine)?;
    }
    manifest.save()?;

    WorkspaceManifest::list_workspace_members(project.root(), &plan.workspace_members())?;
    patch_sqlx_when_brought(project.root(), &plan, prompts.ui())?;

    print_success(prompts.ui(), &plan);
    Ok(())
}

/// Adds the `sqlx-sqlite` patch to the workspace rooted at `root` when the app `plan` describes
/// [brings sqlx](ProjectPlan::brings_sqlx), reporting it on `ui`; when it does not, that is
/// logged with the surfaces and engines that chose it.
///
/// # Errors
/// What [`WorkspaceManifest::add_sqlx_sqlite_patch`] refuses.
#[instrument(
    skip_all,
    fields(root = %root.display(), surfaces = ?plan.surfaces(), engines = ?plan.databases)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `tracing` span and event expand past the threshold whatever the body holds"
)]
fn patch_sqlx_when_brought(root: &Path, plan: &ProjectPlan, ui: &Ui) -> CliResult<()> {
    if plan.brings_sqlx() {
        WorkspaceManifest::add_sqlx_sqlite_patch(root, ui)?;
    } else {
        debug!(
            surfaces = ?plan.surfaces(),
            engines = ?plan.databases,
            "neither a surface nor a database brings sqlx; the sqlx-sqlite patch is not checked"
        );
    }
    Ok(())
}

/// The files of the app crate `plan` describes, under its path, once none of them is found there
/// yet.
///
/// # Errors
/// [`CliError::ScaffoldFilesExist`](crate::CliError::ScaffoldFilesExist) naming each file already
/// in their way, or [`CliError::FileIo`](crate::CliError::FileIo) when whether one exists cannot
/// be told.
#[instrument(skip_all, fields(app = %plan.app_name, path = %plan.path.display()))]
fn planned_app_crate(plan: &ProjectPlan) -> CliResult<CheckedScaffoldFiles> {
    app_crate_scaffold(plan, &plan.path).refuse_existing()
}

/// What the domains of `plan`'s app, crates of `project`, lack for it, staged: through
/// [`WorkerSample::stage`] for an app with a worker, which adds the worker's needs and its
/// sample; through [`AppDomains::provision`](crate::helpers::AppDomains::provision) otherwise.
/// Which way was taken is logged.
///
/// # Errors
/// What [`DomainProvision::plan`](crate::helpers::DomainProvision::plan) refuses for the first
/// domain it refuses, which it logs.
#[instrument(
    skip_all,
    fields(
        root = %project.root().display(),
        domains = %plan.domains.packages(),
        worker = plan.worker,
    )
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `tracing` span and event expand past the threshold whatever the body holds"
)]
fn stage_domains(project: &Project, plan: &ProjectPlan) -> CliResult<StagedDomains> {
    let root = project.root();
    let features = plan.domain_features();
    debug!(
        worker = plan.worker,
        "staging the app's domains, with the worker's sample when the app has a worker"
    );
    if plan.worker {
        WorkerSample::stage(root, &plan.domains, &features)
    } else {
        Ok(plan.domains.provision(root, &features)?.into())
    }
}

/// Interactive runs ask; non-interactive runs print the plan and proceed.
fn confirm(prompts: &ScaffoldPrompts, plan: &ProjectPlan, interactive: bool) -> CliResult<bool> {
    print_plan(prompts.ui(), plan);
    if interactive {
        return prompts.confirm("app");
    }
    prompts
        .ui()
        .note("non-interactive: creating without confirmation");
    Ok(true)
}

/// `9000` plus a stable offset from the name, so two added apps don't both default to `9000`.
fn socket_port_for(name: &str) -> u16 {
    let offset = name
        .bytes()
        .fold(0u16, |acc, b| acc.wrapping_add(u16::from(b)))
        % 1000;
    9000 + offset
}

fn print_plan(ui: &Ui, plan: &ProjectPlan) {
    ui.blank();
    ui.section("Review");
    ui.detail(format!("app       {}", plan.app_name));
    ui.detail(format!("path      {}", plan.path.display()));
    ui.detail(format!("domains   {}", plan.domains.packages()));
    if plan.has_app() {
        ui.detail(format!("surfaces  {}", surfaces_label(plan)));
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
        ui.detail("no surfaces (edit main.rs to wire one up)");
    }
    ui.blank();
}

fn print_success(ui: &Ui, plan: &ProjectPlan) {
    ui.blank();
    ui.section(format!("Added app {}", plan.app_name));
    if plan.has_app() {
        ui.detail(format!("surfaces: {}", surfaces_label(plan)));
    } else {
        ui.detail("no surfaces (edit main.rs to wire one up)");
    }
    if !plan.databases.is_empty() {
        ui.detail(format!("database: {}", databases_label(plan)));
    }
    ui.blank();
    ui.section("Next steps");
    ui.note(format!("review apps/{}/src/main.rs", plan.app_name));
    if !plan.databases.is_empty() {
        ui.note(format!(
            "set your database connection under [apps.{}.database] in fun.toml",
            plan.app_name
        ));
    }
    ui.command("cargo build");
    ui.blank();
}

fn surfaces_label(plan: &ProjectPlan) -> String {
    plan.surfaces()
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn databases_label(plan: &ProjectPlan) -> String {
    plan.databases
        .iter()
        .map(Engine::dir_name)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use tempfile::TempDir;

    use super::*;
    use crate::helpers::{DomainAddition, DomainModule, ShopProject, logged};
    use crate::{CliError, Surface};

    /// The plan of the app `admin` with `surfaces`, beside the shop's domains.
    fn plan_of(shop: &ShopProject, surfaces: &[Surface]) -> ProjectPlan {
        let domains = shop.project().app_domains("www");
        ProjectPlan::new("admin", PathBuf::from("apps/admin"), surfaces, domains).with_app("admin")
    }

    #[test]
    fn an_app_crate_over_a_file_of_its_crate_is_refused_naming_it() {
        use fundamental::core::Error as _;

        let shop = ShopProject::new();
        shop.put("apps/admin/Cargo.toml", "# mine\n");
        let app_dir = shop.project().app_dir("admin");
        let domains = shop.project().app_domains("www");
        let plan =
            ProjectPlan::new("admin", app_dir.clone(), &[Surface::Api], domains).with_app("admin");

        let error = planned_app_crate(&plan).expect_err("a file is in the way");

        let in_the_way = app_dir.join("Cargo.toml");
        assert!(
            matches!(&error, CliError::ScaffoldFilesExist { files } if *files == [in_the_way.clone()]),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_105");
        assert_eq!(error.http_status_code(), 409);
    }

    #[test]
    fn an_app_crate_with_nothing_in_its_way_is_planned() {
        let shop = ShopProject::new();
        let app_dir = shop.project().app_dir("admin");
        let domains = shop.project().app_domains("www");
        let plan = ProjectPlan::new("admin", app_dir, &[Surface::Api], domains).with_app("admin");

        assert!(planned_app_crate(&plan).is_ok());
    }

    #[test]
    fn an_app_with_a_worker_samples_its_first_domain() {
        let shop = ShopProject::new();
        let staged =
            stage_domains(shop.project(), &plan_of(&shop, &[Surface::Worker])).expect("staged");
        assert_eq!(
            staged.sampled_domain().map(|domain| domain.package()),
            Some("domain_shop")
        );
    }

    #[test]
    fn an_app_without_a_worker_samples_no_domain() {
        let shop = ShopProject::new();
        let staged =
            stage_domains(shop.project(), &plan_of(&shop, &[Surface::Api])).expect("staged");
        assert_eq!(staged.sampled_domain(), None);
    }

    #[test]
    fn a_native_app_whose_databases_bring_no_sqlx_leaves_the_manifest_alone_and_says_why() {
        let shop = ShopProject::new();
        for databases in [vec![Engine::CqlDb], vec![]] {
            let tmp = TempDir::new().unwrap();
            let manifest = tmp.path().join("Cargo.toml");
            fs::write(&manifest, "[workspace]\n").unwrap();
            let plan = plan_of(&shop, &[Surface::Native]).with_databases(databases.clone());
            let (patched, logs) =
                logged(|| patch_sqlx_when_brought(tmp.path(), &plan, &Ui::new(true)));
            patched.unwrap();
            assert_eq!(fs::read_to_string(&manifest).unwrap(), "[workspace]\n");
            assert!(
                logs.contains("neither a surface nor a database brings sqlx"),
                "{databases:?}: {logs}"
            );
            assert!(
                logs.contains(&format!("engines={databases:?}")),
                "{databases:?}: {logs}"
            );
            assert!(logs.contains("surfaces=[Native]"), "{databases:?}: {logs}");
        }
    }

    #[test]
    fn a_sql_database_or_a_server_surface_patches_sqlx_sqlite_into_the_manifest() {
        let shop = ShopProject::new();
        for plan in [
            plan_of(&shop, &[Surface::Native]).with_databases(vec![Engine::SqlDb]),
            plan_of(&shop, &[Surface::Api]),
        ] {
            let tmp = TempDir::new().unwrap();
            let manifest = tmp.path().join("Cargo.toml");
            fs::write(&manifest, "[workspace]\n").unwrap();
            patch_sqlx_when_brought(tmp.path(), &plan, &Ui::new(true)).unwrap();
            assert!(
                fs::read_to_string(&manifest)
                    .unwrap()
                    .contains("sqlx-sqlite")
            );
        }
    }

    #[test]
    fn an_app_without_a_worker_stages_no_events_module() {
        let shop = ShopProject::new();
        let staged =
            stage_domains(shop.project(), &plan_of(&shop, &[Surface::Api])).expect("staged");
        assert!(
            staged.provisions().iter().all(|provision| !provision
                .additions()
                .contains(&DomainAddition::Module(DomainModule::Events))),
            "{staged:?}"
        );
    }
}
