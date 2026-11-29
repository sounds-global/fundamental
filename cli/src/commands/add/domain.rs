//! `fun add domain <name>`: add a domain crate at `domain/<name>/` to an existing project.

use std::path::Path;

use tracing::{debug, info, instrument, warn};

use super::AddDomainArgs;
use crate::commands::new::generate_domain_crate;
use crate::commands::scaffold::{PlanResolver, ProjectPlan, ScaffoldPrompts};
use crate::helpers::{
    AppDomains, CrateManifest, DomainCargoFeature, DomainContent, DomainCrate, DomainName,
    DomainProvision, Manifest, Project, add_workspace_member,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// Scaffold `domain/<name>/` as `fun new` scaffolds its domain for the same `--with`, register it
/// as a workspace member and a workspace dependency, make it depend on each `--on` domain, and
/// add it to each `--app` app, asking it for the features the app asks of its other domains.
///
/// Every refusal comes before anything is written.
///
/// # Errors
/// A [`CliError`] for an invalid name, no project, a project whose `domain/` is itself the one
/// domain crate ([`CliError::SingleDomainLayout`]), a domain that already exists
/// ([`CliError::DomainExists`]), an unknown `--with`, an `--on` naming no domain
/// ([`CliError::UnknownDomain`]) or one the workspace does not declare
/// ([`CliError::UndeclaredDomain`]), an `--app` naming no app ([`CliError::AppNotFound`]), a
/// failed prompt, or a file that cannot be read or written.
#[instrument(
    skip(args, ctx),
    fields(name = %args.name, with = ?args.with, app = ?args.app, on = ?args.on, yes = args.yes),
    err(Debug)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn run(args: AddDomainArgs, ctx: CommandContext) -> CliResult<()> {
    let name = DomainName::parse(&args.name)?;
    let project = Project::discover()?;
    refuse_single_layout(&project)?;
    let domain = DomainCrate::scaffolded(&name);
    refuse_existing(&project, &name, &domain)?;
    let manifest = Manifest::load(&project.manifest_path())?;

    let interactive = !args.yes && console::user_attended();
    let prompts = ScaffoldPrompts::new(ctx);
    let resolver = PlanResolver::new(&prompts, interactive);
    let contents = resolver.domain_contents(args.with.as_deref())?;
    let bases = resolver.domain_bases(args.on.as_deref(), &project)?;
    let apps = resolver.domain_apps(args.app.as_deref(), &manifest.app_names())?;
    // Staged in memory, so an unreadable app manifest is refused before anything is written.
    let wired = apps
        .iter()
        .map(|app| stage_app(&project, app, &domain))
        .collect::<CliResult<Vec<_>>>()?;

    let plan = ProjectPlan::new(
        &project_name(&manifest, project.root()),
        project.root().to_path_buf(),
        &[],
        AppDomains::one(domain.clone()),
    )
    .with_contents(contents);
    let ui = prompts.ui();
    print_plan(ui, &plan, &bases, &apps);
    if interactive && !prompts.confirm("domain")? {
        ui.status("cancelled — nothing was written");
        return Ok(());
    }
    if !interactive {
        ui.note("non-interactive: creating without confirmation");
    }

    generate_domain_crate(&plan, project.root())?;
    depend_on_bases(&project, &domain, &bases)?;
    register_in_workspace(&project, &domain)?;
    let asked = features_asked(&wired);
    DomainProvision::plan(project.root(), &domain, &[], &asked)?.apply(ui)?;
    for (app, app_manifest, _) in &wired {
        app_manifest.save()?;
        info!(
            app,
            package = domain.package(),
            "the app now depends on the domain"
        );
    }

    print_success(ui, &plan, &bases, &apps);
    Ok(())
}

/// Refuses a project whose `domain/` is itself the one domain crate: a second domain cannot sit
/// beside it until it is moved to `domain/<name>/` by hand.
///
/// # Errors
/// [`CliError::SingleDomainLayout`] naming its package, which is read when it can be.
fn refuse_single_layout(project: &Project) -> CliResult<()> {
    let single = project.domain_dir();
    if !single.join("Cargo.toml").is_file() {
        return Ok(());
    }
    let package = DomainCrate::read(project.root(), &single).map_or_else(
        |error| {
            warn!(
                ?error,
                "the single domain crate cannot be read; named `domain`"
            );
            DomainCrate::single().package().to_owned()
        },
        |domain| domain.package().to_owned(),
    );
    debug!(
        package,
        "refused: the project's domain/ is its one domain crate"
    );
    Err(CliError::SingleDomainLayout { package })
}

/// Refuses a domain the project already has: anything at `domain/<name>/`, or its package
/// already declared in the root `[workspace.dependencies]`.
///
/// # Errors
/// [`CliError::DomainExists`] saying which was found, or [`CliError::Io`] or
/// [`CliError::TomlParse`] when the root `Cargo.toml` cannot be read.
fn refuse_existing(project: &Project, name: &DomainName, domain: &DomainCrate) -> CliResult<()> {
    let dir = domain.dir_under(project.root());
    let found = if dir.exists() {
        Some(format!("{}/ is there", domain.dir()))
    } else {
        let workspace = CrateManifest::load(&project.workspace_manifest_path())?;
        workspace
            .declares_workspace_dependency(domain.package())
            .then(|| {
                format!(
                    "the root [workspace.dependencies] declares `{}`",
                    domain.package()
                )
            })
    };
    match found {
        None => Ok(()),
        Some(found) => {
            debug!(domain = name.as_str(), found, "refused: the domain exists");
            Err(CliError::DomainExists {
                name: name.as_str().to_owned(),
                found,
            })
        }
    }
}

/// The app `app`'s manifest, staged to depend on `domain` as it depends on its first domain,
/// with the features that asks of `domain`; nothing is written.
///
/// An app that depends on none of the project's domains gets a plain workspace dependency,
/// which is logged.
///
/// # Errors
/// [`CliError::Io`] or [`CliError::TomlParse`] when its `Cargo.toml` cannot be read, or an entry
/// to gain the dependency is not a table.
#[instrument(skip(project, domain), fields(package = domain.package()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn stage_app(
    project: &Project,
    app: &str,
    domain: &DomainCrate,
) -> CliResult<(String, CrateManifest, Vec<DomainCargoFeature>)> {
    let mut manifest = CrateManifest::load(&project.app_dir(app).join("Cargo.toml"))?;
    let domains = project.app_domains(app);
    let beside = domains.first().dependency_key();
    let known = |feature: &str| DomainCargoFeature::named(feature).is_some();
    let asked = match manifest.depend_as_on(beside, domain.dependency_key(), known)? {
        Some(asked) => asked,
        None => {
            warn!(
                app,
                beside, "the app takes no dependency on a domain; the new one is asked for nothing"
            );
            manifest.ensure_workspace_dependency(domain.dependency_key())?;
            Vec::new()
        }
    };
    let asked = asked
        .iter()
        .filter_map(|feature| DomainCargoFeature::named(feature))
        .collect();
    debug!(
        app,
        beside,
        ?asked,
        "staged the app's dependency on the domain"
    );
    Ok((app.to_owned(), manifest, asked))
}

/// Every feature the staged apps ask of the new domain, each once, in manifest order.
fn features_asked(
    wired: &[(String, CrateManifest, Vec<DomainCargoFeature>)],
) -> Vec<DomainCargoFeature> {
    DomainCargoFeature::closure(wired.iter().flat_map(|(_, _, asked)| asked.iter().copied()))
}

/// Makes `domain` depend on each of `bases` through the workspace.
///
/// # Errors
/// [`CliError::Io`] or [`CliError::TomlParse`] when its `Cargo.toml` cannot be read or written.
#[instrument(skip_all, fields(package = domain.package(), bases = bases.len()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn depend_on_bases(
    project: &Project,
    domain: &DomainCrate,
    bases: &[DomainCrate],
) -> CliResult<()> {
    if bases.is_empty() {
        return Ok(());
    }
    let path = domain.dir_under(project.root()).join("Cargo.toml");
    let mut manifest = CrateManifest::load(&path)?;
    for base in bases {
        manifest.ensure_workspace_dependency(base.dependency_key())?;
        info!(on = base.package(), "the domain now depends on another");
    }
    manifest.save()
}

/// Lists `domain` in the root `[workspace] members` and declares it in `[workspace.dependencies]`.
///
/// # Errors
/// [`CliError::Io`] or [`CliError::TomlParse`] when the root `Cargo.toml` cannot be read,
/// edited or written.
#[instrument(skip_all, fields(package = domain.package()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn register_in_workspace(project: &Project, domain: &DomainCrate) -> CliResult<()> {
    let path = project.workspace_manifest_path();
    add_workspace_member(&path, domain.dir())?;
    let mut workspace = CrateManifest::load(&path)?;
    workspace.declare_workspace_path_dependency(domain.package(), domain.dir())?;
    workspace.save()?;
    info!(dir = domain.dir(), "registered the domain in the workspace");
    Ok(())
}

/// The project's name from `fun.toml`, or the name of its directory when it names none.
fn project_name(manifest: &Manifest, root: &Path) -> String {
    manifest.project_name().unwrap_or_else(|| {
        let dir = root.file_name().map_or_else(
            || "project".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        warn!(
            dir,
            "fun.toml names no [project] name; the domain's docs name its directory"
        );
        dir
    })
}

fn print_plan(ui: &Ui, plan: &ProjectPlan, bases: &[DomainCrate], apps: &[String]) {
    let domain = plan.scaffolded_domain();
    ui.blank();
    ui.section("Review");
    ui.detail(format!(
        "domain    {}/ ({})",
        domain.dir(),
        domain.package()
    ));
    ui.detail(format!("holds     {}", contents_label(&plan.contents)));
    ui.detail(format!("on        {}", bases_label(bases)));
    ui.detail(format!("apps      {}", apps_label(apps)));
    ui.blank();
}

fn print_success(ui: &Ui, plan: &ProjectPlan, bases: &[DomainCrate], apps: &[String]) {
    let domain = plan.scaffolded_domain();
    ui.blank();
    ui.section(format!("Added domain {}", domain.package()));
    ui.detail(format!("{}/", domain.dir()));
    if !bases.is_empty() {
        ui.detail(format!("depends on {}", bases_label(bases)));
    }
    if !apps.is_empty() {
        ui.detail(format!("used by {}", apps_label(apps)));
    }
    ui.blank();
    ui.section("Next steps");
    let name = domain.dir().trim_start_matches("domain/");
    ui.command(format!("fun generate model <Name> --domain {name}"));
    ui.command("cargo build");
    ui.blank();
}

/// What the domain holds, as the review lists it: the chosen contents, or that it is bare.
fn contents_label(contents: &[DomainContent]) -> String {
    if contents.is_empty() {
        return "nothing yet (a bare crate; generators add what they need)".to_owned();
    }
    contents
        .iter()
        .map(|content| content.name())
        .collect::<Vec<_>>()
        .join(", ")
}

fn bases_label(bases: &[DomainCrate]) -> String {
    if bases.is_empty() {
        return "no other domain".to_owned();
    }
    bases
        .iter()
        .map(DomainCrate::package)
        .collect::<Vec<_>>()
        .join(", ")
}

fn apps_label(apps: &[String]) -> String {
    if apps.is_empty() {
        return "none (add it to an app's Cargo.toml later)".to_owned();
    }
    apps.join(", ")
}
