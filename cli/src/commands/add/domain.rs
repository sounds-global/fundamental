//! `fun add domain <name>`: add a domain crate at `domain/<name>/` to an existing project.

use std::path::Path;

use console::user_attended;
use tracing::{debug, info, instrument, warn};

use super::AddDomainArgs;
use crate::commands::new::generate_domain_crate;
use crate::commands::scaffold::{PlanResolver, ProjectPlan, ScaffoldPrompts};
use crate::helpers::{
    AppDomains, CrateManifest, DomainAddition, DomainCargoFeature, DomainContent, DomainCrate,
    DomainName, ExistingDomain, Manifest, Project, add_workspace_member,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// Scaffold `domain/<name>/` as `fun new` scaffolds its domain for the same `--with`, register it
/// as a workspace member and a workspace dependency, make it depend on each `--on` domain, and
/// add it to each `--app` app, asking it for the features the app asks of its first domain.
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

    let attended = user_attended();
    let interactive = !args.yes && attended;
    debug!(
        interactive,
        attended,
        yes = args.yes,
        "resolved whether to prompt and confirm"
    );
    let prompts = ScaffoldPrompts::new(ctx);
    let resolver = PlanResolver::new(&prompts, interactive);
    let contents = resolver.domain_contents(args.with.as_deref())?;
    let bases = resolver.domain_bases(args.on.as_deref(), &project)?;
    let apps = resolver.domain_apps(args.app.as_deref(), &manifest.app_names())?;
    // Staged in memory, so an unreadable app manifest is refused before anything is written.
    let wired = apps
        .iter()
        .map(|app| AppWiring::staged(&project, app, &domain))
        .collect::<CliResult<Vec<_>>>()?;

    let plan = ProjectPlan::new(
        &project_name(&manifest, project.root()),
        project.root().to_path_buf(),
        &[],
        AppDomains::one(domain.clone()),
    )
    .with_contents(contents)
    .with_asked_features(features_asked(&wired));
    let ui = prompts.ui();
    print_plan(ui, &plan, &bases, &apps);
    if interactive && !prompts.confirm("domain")? {
        info!("cancelled at the review; nothing was written");
        ui.status("cancelled — nothing was written");
        return Ok(());
    }
    if !interactive {
        debug!("not interactive: creating without confirmation");
        ui.note("non-interactive: creating without confirmation");
    }

    generate_domain_crate(&plan, project.root())?;
    report_given_for_apps(ui, &plan);
    depend_on_bases(&project, &domain, &bases)?;
    register_in_workspace(&project, &domain)?;
    for wiring in &wired {
        wiring.save(&domain)?;
    }

    print_success(ui, &name, &plan, &bases, &apps);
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
        Some(ExistingDomain::Directory {
            dir: domain.dir().to_owned(),
        })
    } else {
        let workspace = CrateManifest::load(&project.workspace_manifest_path())?;
        workspace
            .declares_workspace_dependency(domain.package())
            .then(|| ExistingDomain::WorkspaceDependency {
                package: domain.package().to_owned(),
            })
    };
    match found {
        None => Ok(()),
        Some(found) => {
            debug!(domain = name.as_str(), %found, "refused: the domain exists");
            Err(CliError::DomainExists {
                name: name.as_str().to_owned(),
                found,
            })
        }
    }
}

/// Makes `domain` depend on each of `bases` through the workspace.
///
/// # Errors
/// [`CliError::Io`] or [`CliError::TomlParse`] when its `Cargo.toml` cannot be read or written.
#[instrument(skip_all, fields(package = domain.package(), bases = bases.len()))]
#[expect(
    clippy::cognitive_complexity,
    reason = "each tracing event's expansion is counted"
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
#[instrument(skip_all, fields(package = domain.package()))]
#[expect(
    clippy::cognitive_complexity,
    reason = "each tracing event's expansion is counted"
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

/// Tells the developer, and logs, what the domain was given only because an app asks it of it:
/// each feature, and each dependency those features need, that the same crate holding the same
/// contents for no app would lack.
fn report_given_for_apps(ui: &Ui, plan: &ProjectPlan) {
    let package = plan.scaffolded_domain().package();
    for addition in given_for_apps(&plan.contents, &plan.asked_features) {
        info!(package, %addition, "added to the domain crate");
        ui.status(format!("added {addition} to {package}"));
    }
}

/// What a domain crate holding `contents` takes only because `asked` is asked of it: the
/// dependencies, then the features, each in manifest order.
fn given_for_apps(contents: &[DomainContent], asked: &[DomainCargoFeature]) -> Vec<DomainAddition> {
    let bare = DomainContent::features_of(contents, []);
    let given = DomainContent::features_of(contents, asked.iter().copied());
    let bare_dependencies = DomainContent::dependencies_of(contents, !bare.is_empty());
    let dependencies = DomainContent::dependencies_of(contents, !given.is_empty())
        .into_iter()
        .filter(|dependency| !bare_dependencies.contains(dependency))
        .map(DomainAddition::Dependency);
    let features = given
        .into_iter()
        .filter(|feature| !bare.contains(feature))
        .map(DomainAddition::Feature);
    dependencies.chain(features).collect()
}

/// One app's manifest, staged in memory to depend on the new domain, with the features it asks
/// of it.
struct AppWiring {
    app: String,
    manifest: CrateManifest,
    asked: Vec<DomainCargoFeature>,
}

impl AppWiring {
    /// The app `app`'s manifest, staged to depend on `domain` as it depends on its first domain,
    /// with the features that asks of `domain`; nothing is written.
    ///
    /// An app that depends on none of the project's domains gets a plain workspace dependency,
    /// which is logged. Only a domain feature is asked of `domain`; any other is logged as left
    /// out.
    ///
    /// # Errors
    /// [`CliError::Io`] or [`CliError::TomlParse`] when its `Cargo.toml` cannot be read, or an
    /// entry to gain the dependency is not a table.
    #[instrument(skip(project, domain), fields(package = domain.package()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    fn staged(project: &Project, app: &str, domain: &DomainCrate) -> CliResult<Self> {
        let mut manifest = CrateManifest::load(&project.app_dir(app).join("Cargo.toml"))?;
        let domains = project.app_domains(app);
        let beside = domains.first().dependency_key();
        let asked = match manifest.depend_as_on(
            beside,
            domain.dependency_key(),
            DomainCargoFeature::named,
        )? {
            Some(asked) => asked,
            None => {
                warn!(
                    app,
                    beside,
                    "the app takes no dependency on a domain; the new one is asked for nothing"
                );
                manifest.ensure_workspace_dependency(domain.dependency_key())?;
                Vec::new()
            }
        };
        debug!(
            app,
            beside,
            ?asked,
            "staged the app's dependency on the domain"
        );
        Ok(Self {
            app: app.to_owned(),
            manifest,
            asked,
        })
    }

    /// Writes the staged manifest, so the app depends on `domain`.
    ///
    /// # Errors
    /// [`CliError::Io`] when the manifest cannot be written.
    fn save(&self, domain: &DomainCrate) -> CliResult<()> {
        self.manifest.save()?;
        info!(
            app = self.app,
            package = domain.package(),
            "the app now depends on the domain"
        );
        Ok(())
    }
}

/// Every feature the staged apps ask of the new domain, each once, in manifest order.
fn features_asked(wired: &[AppWiring]) -> Vec<DomainCargoFeature> {
    DomainCargoFeature::closure(wired.iter().flat_map(|wiring| wiring.asked.iter().copied()))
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

fn print_success(
    ui: &Ui,
    name: &DomainName,
    plan: &ProjectPlan,
    bases: &[DomainCrate],
    apps: &[String],
) {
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
    ui.command(format!(
        "fun generate model <Name> --domain {}",
        name.as_str()
    ));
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

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::helpers::{ShopProject, logged};
    use fundamental_manifest::Manifest as ProjectManifest;

    #[test]
    fn a_single_domain_crate_that_cannot_be_read_is_refused_as_the_package_domain() {
        let root = TempDir::new().expect("a temporary directory");
        fs::write(root.path().join(ProjectManifest::FILE), "[project]\n").expect("the marker");
        fs::create_dir_all(root.path().join("domain")).expect("domain/");
        fs::write(root.path().join("domain/Cargo.toml"), "not = [toml").expect("its manifest");
        let project = Project::discover_from(root.path()).expect("the project");

        let (refused, logs) = logged(|| refuse_single_layout(&project));
        let err = refused.unwrap_err();
        assert!(
            matches!(&err, CliError::SingleDomainLayout { package } if package == "domain"),
            "{err:?}"
        );
        assert!(logs.contains("cannot be read"), "{logs}");
    }

    #[test]
    fn a_domain_asked_for_server_takes_fundamental_and_the_feature() {
        assert_eq!(
            given_for_apps(&[], &[DomainCargoFeature::Server]),
            [
                DomainAddition::Dependency(crate::helpers::DomainDependency::Fundamental),
                DomainAddition::Feature(DomainCargoFeature::Server),
            ]
        );
    }

    fn billing() -> DomainCrate {
        DomainCrate::scaffolded(&DomainName::parse("billing").expect("a valid name"))
    }

    #[test]
    fn an_app_is_wired_to_ask_the_new_domain_what_it_asks_its_first_domain() {
        let shop = ShopProject::new();
        let wiring = AppWiring::staged(shop.project(), "www", &billing()).unwrap();
        assert_eq!(wiring.app, "www");
        assert_eq!(wiring.asked, [DomainCargoFeature::Server]);
    }

    #[test]
    fn an_app_wiring_writes_nothing_until_it_is_saved() {
        let shop = ShopProject::new();
        let before = shop.read("apps/www/Cargo.toml");
        let wiring = AppWiring::staged(shop.project(), "www", &billing()).unwrap();
        assert_eq!(shop.read("apps/www/Cargo.toml"), before);

        wiring.save(&billing()).unwrap();
        let after = shop.read("apps/www/Cargo.toml");
        assert!(
            after.contains("domain_billing = { workspace = true, features = [\"server\"] }"),
            "{after}"
        );
    }

    #[test]
    fn an_app_on_no_domain_is_wired_plainly_and_asks_nothing() {
        let shop = ShopProject::new();
        shop.put("apps/www/Cargo.toml", "[package]\nname = \"www\"\n");
        let (wiring, logs) = logged(|| AppWiring::staged(shop.project(), "www", &billing()));
        let wiring = wiring.unwrap();
        assert!(wiring.asked.is_empty(), "{:?}", wiring.asked);
        assert!(logs.contains("takes no dependency on a domain"), "{logs}");
        wiring.save(&billing()).unwrap();
        let after = shop.read("apps/www/Cargo.toml");
        assert!(
            after.contains("domain_billing = { workspace = true }"),
            "{after}"
        );
    }

    #[test]
    fn an_app_whose_manifest_cannot_be_read_is_refused() {
        let shop = ShopProject::new();
        shop.remove("apps/www/Cargo.toml");
        let err = AppWiring::staged(shop.project(), "www", &billing())
            .err()
            .expect("no manifest");
        assert!(matches!(err, CliError::Io { .. }), "{err:?}");
    }

    #[test]
    fn the_features_asked_are_those_of_every_app_each_once() {
        let shop = ShopProject::new();
        let mut first = AppWiring::staged(shop.project(), "www", &billing()).unwrap();
        first.asked = vec![DomainCargoFeature::Server];
        let mut second = AppWiring::staged(shop.project(), "www", &billing()).unwrap();
        second.asked = vec![DomainCargoFeature::Server, DomainCargoFeature::Device];
        assert_eq!(
            features_asked(&[first, second]),
            DomainCargoFeature::closure([DomainCargoFeature::Server, DomainCargoFeature::Device])
        );
    }

    #[test]
    fn a_domain_asked_for_nothing_is_given_nothing() {
        assert!(given_for_apps(&[DomainContent::Models], &[]).is_empty());
    }
}
