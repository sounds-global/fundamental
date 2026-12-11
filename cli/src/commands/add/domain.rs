//! `fun add domain <name>`: add a domain crate at `domain/<name>/` to an existing project.

use std::path::Path;

use tracing::{debug, info, instrument, warn};

use super::AddDomainArgs;
use crate::commands::new::domain_crate_scaffold;
use crate::commands::scaffold::{PlanResolver, ProjectPlan, ScaffoldPrompts};
use crate::helpers::{
    AppDomains, CrateManifest, DomainAddition, DomainCargoFeature, DomainContent, DomainCrate,
    DomainName, ExistingDomain, Manifest, Project, SqlxSqlitePatch, WorkspaceManifest,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// Scaffold `domain/<name>/` as `fun new` scaffolds its domain for the same `--with`, register it
/// as a workspace member and a workspace dependency, make it depend on each `--on` domain, and
/// add it to each `--app` app, asking it for the features the app asks of its first domain. A
/// domain that declares a feature pulling sqlx (`events`, `sync-server`) adds the `sqlx-sqlite`
/// patch to a workspace that lacks it, and reports it.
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
    fields(name = %args.name, with = ?args.with, app = ?args.app, on = ?args.on, yes = args.yes)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "each refusal's `?` is counted, with the span's expansion and each tracing event's"
)]
pub(crate) fn run(args: AddDomainArgs, ctx: CommandContext) -> CliResult<()> {
    let name = DomainName::parse(&args.name)?;
    let project = Project::discover()?;
    refuse_single_layout(&project)?;
    let domain = DomainCrate::scaffolded(&name);
    refuse_existing(&project, &name, &domain)?;
    let manifest = Manifest::load(&project.manifest_path())?;

    let prompts = ScaffoldPrompts::new(ctx);
    let resolver = PlanResolver::for_run(&prompts, args.yes);
    let contents = resolver.domain_contents(args.with.as_deref())?;
    let bases = resolver.domain_bases(args.on.as_deref(), &project)?;
    let apps = resolver.domain_apps(args.app.as_deref(), &manifest.app_names())?;
    // Staged in memory, so an unreadable app manifest is refused before anything is written.
    let wired = apps
        .iter()
        .map(|app| AppWiring::staged(&project, app, &domain, &contents))
        .collect::<CliResult<Vec<_>>>()?;

    let addition = DomainAdditionPlan {
        plan: ProjectPlan::new(
            &project_name(&manifest, project.root()),
            project.root().to_path_buf(),
            &[],
            AppDomains::one(domain.clone()),
        )
        .with_contents(contents)
        .with_asked_features(features_asked(&wired))
        .with_bases(bases),
        apps,
    };
    // Checked before the review, as `fun new` checks its scaffold, since only checked files can
    // be written. With `domain/<name>/` refused above, none of its files is there yet.
    let files = domain_crate_scaffold(&addition.plan, project.root()).refuse_existing()?;
    let ui = prompts.ui();
    addition.print_review(ui);
    if resolver.interactive() && !prompts.confirm("domain")? {
        info!("cancelled at the review; nothing was written");
        ui.status("cancelled — nothing was written");
        return Ok(());
    }
    if !resolver.interactive() {
        debug!("not interactive: creating without confirmation");
        ui.note("non-interactive: creating without confirmation");
    }

    files.write_new()?;
    report_given_for_apps(ui, &addition.plan);
    for base in &addition.plan.bases {
        info!(on = base.package(), "the domain now depends on another");
    }
    register_in_workspace(&project, &domain, addition.sqlx_sqlite_patch(), ui)?;
    for wiring in &wired {
        wiring.save(&domain)?;
    }

    addition.print_success(ui, &name);
    Ok(())
}

/// Refuses a project whose `domain/` is itself the one domain crate: a second domain cannot sit
/// beside it until it is moved to `domain/<name>/` by hand.
///
/// # Errors
/// [`CliError::SingleDomainLayout`] naming its package, which is read when it can be.
#[instrument(
    skip(project),
    fields(root = %project.root().display(), dir = %project.domain_dir().display())
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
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
/// [`CliError::DomainExists`] saying which was found, or [`CliError::FileIo`] or
/// [`CliError::TomlSyntax`] when the root `Cargo.toml` cannot be read or is not valid TOML.
#[instrument(
    skip(project, name, domain),
    fields(
        root = %project.root().display(),
        domain = name.as_str(),
        dir = domain.dir(),
        package = domain.package(),
    )
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn refuse_existing(project: &Project, name: &DomainName, domain: &DomainCrate) -> CliResult<()> {
    let dir = domain.dir_under(project.root());
    let found = if dir.exists() {
        Some(ExistingDomain::Directory {
            dir: domain.dir().to_owned(),
        })
    } else {
        let workspace = WorkspaceManifest::load(project.root())?;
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

/// Lists `domain` in the root `[workspace] members` and declares it in `[workspace.dependencies]`,
/// and makes the `sqlx-sqlite` patch as `sqlx_sqlite` says, reporting on `ui` a patch it added.
///
/// The root `Cargo.toml` is read once, takes every edit and is written once, so a failed edit
/// leaves it as it was.
///
/// # Errors
/// [`CliError::FileIo`] when the root `Cargo.toml` cannot be read or written,
/// [`CliError::TomlSyntax`] when it is not valid TOML, or [`CliError::TomlParse`] when its
/// `workspace` or `dependencies` entry is not a table or its `members` not an array.
#[instrument(skip(project, domain, ui), fields(package = domain.package()))]
#[expect(
    clippy::cognitive_complexity,
    reason = "each tracing event's expansion is counted"
)]
fn register_in_workspace(
    project: &Project,
    domain: &DomainCrate,
    sqlx_sqlite: SqlxSqlitePatch,
    ui: &Ui,
) -> CliResult<()> {
    let mut workspace = WorkspaceManifest::load(project.root())?;
    workspace.ensure_workspace_member(domain.dir())?;
    workspace.declare_workspace_path_dependency(domain.package(), domain.dir())?;
    let patched = workspace.make_sqlx_sqlite_patch(sqlx_sqlite)?;
    workspace.save()?;
    info!(dir = domain.dir(), "registered the domain in the workspace");
    if patched {
        WorkspaceManifest::report_sqlx_sqlite_patch_added(ui);
    }
    Ok(())
}

/// Tells the developer, and logs, what the domain was given only because an app asks it of it:
/// each feature, and each dependency those features need, that the same crate holding the same
/// contents for no app would lack.
fn report_given_for_apps(ui: &Ui, plan: &ProjectPlan) {
    let package = plan.scaffolded_domain().package();
    for addition in given_for_apps(plan.contents.as_slice(), &plan.asked_features) {
        addition.report(ui, package);
    }
}

/// What a domain crate holding `contents` takes only because `asked` is asked of it: the
/// dependencies, then the features, each in manifest order.
fn given_for_apps(contents: &[DomainContent], asked: &[DomainCargoFeature]) -> Vec<DomainAddition> {
    let (bare_dependencies, bare_features) = DomainContent::takes(contents, []);
    let (dependencies, features) = DomainContent::takes(contents, asked.iter().copied());
    let dependencies = dependencies
        .into_iter()
        .filter(|dependency| !bare_dependencies.contains(dependency))
        .map(DomainAddition::Dependency);
    let features = features
        .into_iter()
        .filter(|feature| !bare_features.contains(feature))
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
    /// The app `app`'s manifest, staged to depend on `domain`, which holds `contents`, as it
    /// depends on its first domain, with the features that asks of `domain`; nothing is written.
    ///
    /// An app that depends on none of the project's domains gets a plain workspace dependency,
    /// which is logged. Only a domain feature is asked of `domain`, and one that only a module
    /// builds under (`events`, `authz`) only when `domain` holds that module; any other is logged
    /// as left out.
    ///
    /// # Errors
    /// [`CliError::FileIo`] or [`CliError::TomlSyntax`] when its `Cargo.toml` cannot be read or
    /// is not valid TOML, or [`CliError::TomlParse`] when an entry to gain the dependency is not
    /// a table.
    #[instrument(skip(project, domain), fields(package = domain.package()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    fn staged(
        project: &Project,
        app: &str,
        domain: &DomainCrate,
        contents: &[DomainContent],
    ) -> CliResult<Self> {
        let mut manifest = CrateManifest::load(&project.app_dir(app).join("Cargo.toml"))?;
        let domains = project.app_domains(app);
        let beside = domains.first().dependency_key();
        let asked = match manifest.depend_as_on(beside, domain.dependency_key(), |name| {
            DomainCargoFeature::named(name).filter(|feature| is_asked_of(*feature, contents))
        })? {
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
    /// [`CliError::FileIo`] when the manifest cannot be written; the dispatch in `Cli::run`
    /// logs it.
    #[instrument(
        level = "debug",
        skip_all,
        fields(
            app = %self.app,
            package = domain.package(),
            path = %self.manifest.path().display(),
        )
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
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

/// Whether an app that asks `feature` of its first domain asks it of a new domain holding
/// `contents`: always, but for a feature only a module builds under, `events` and `authz`,
/// which a domain without that module has no use for. Which way it went is logged.
fn is_asked_of(feature: DomainCargoFeature, contents: &[DomainContent]) -> bool {
    let module = match feature {
        DomainCargoFeature::Events => DomainContent::Events,
        DomainCargoFeature::Authz => DomainContent::Authz,
        DomainCargoFeature::Server
        | DomainCargoFeature::Sync
        | DomainCargoFeature::Device
        | DomainCargoFeature::SyncServer => return true,
    };
    let holds = contents.contains(&module);
    debug!(
        feature = feature.name(),
        module = module.name(),
        holds,
        "a feature only a module builds under is asked of the new domain only when it holds it"
    );
    holds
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

/// What `fun add domain` writes, as its review and its summary show it: the new domain crate's
/// plan, which names the domains it depends on, and the apps it is added to.
struct DomainAdditionPlan {
    plan: ProjectPlan,
    apps: Vec<String>,
}

impl DomainAdditionPlan {
    /// The `sqlx-sqlite` patch the new domain asks of the workspace: ensured when it declares a
    /// feature that [brings sqlx](DomainCargoFeature::brings_sqlx), for its contents or for the
    /// apps it is added to; when it declares none, that is logged with the features it declares.
    fn sqlx_sqlite_patch(&self) -> SqlxSqlitePatch {
        let features = DomainContent::features_of(
            self.plan.contents.as_slice(),
            self.plan.asked_features.iter().copied(),
        );
        let patch = SqlxSqlitePatch::when(
            features
                .iter()
                .copied()
                .any(DomainCargoFeature::brings_sqlx),
        );
        if patch == SqlxSqlitePatch::Leave {
            debug!(
                ?features,
                "the domain declares no feature that brings sqlx; the sqlx-sqlite patch is not checked"
            );
        }
        patch
    }

    /// The review shown before anything is written.
    fn print_review(&self, ui: &Ui) {
        let domain = self.plan.scaffolded_domain();
        ui.blank();
        ui.section("Review");
        ui.detail(format!(
            "domain    {}/ ({})",
            domain.dir(),
            domain.package()
        ));
        ui.detail(format!(
            "holds     {}",
            contents_label(self.plan.contents.as_slice())
        ));
        ui.detail(format!("on        {}", bases_label(&self.plan.bases)));
        ui.detail(format!("apps      {}", apps_label(&self.apps)));
        ui.blank();
    }

    /// The summary once the domain `name` is written, with the next steps.
    fn print_success(&self, ui: &Ui, name: &DomainName) {
        let domain = self.plan.scaffolded_domain();
        ui.blank();
        ui.section(format!("Added domain {}", domain.package()));
        ui.detail(format!("{}/", domain.dir()));
        if !self.plan.bases.is_empty() {
            ui.detail(format!("depends on {}", bases_label(&self.plan.bases)));
        }
        if !self.apps.is_empty() {
            ui.detail(format!("used by {}", apps_label(&self.apps)));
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
    use crate::helpers::{DomainDependency, ShopProject, assert_span, logged};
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
                DomainAddition::Dependency(DomainDependency::Fundamental),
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
        let wiring = AppWiring::staged(shop.project(), "www", &billing(), &[]).unwrap();
        assert_eq!(wiring.app, "www");
        assert_eq!(wiring.asked, [DomainCargoFeature::Server]);
    }

    #[test]
    fn an_app_wiring_writes_nothing_until_it_is_saved() {
        let shop = ShopProject::new();
        let before = shop.read("apps/www/Cargo.toml");
        let wiring = AppWiring::staged(shop.project(), "www", &billing(), &[]).unwrap();
        assert_eq!(shop.read("apps/www/Cargo.toml"), before);

        wiring.save(&billing()).unwrap();
        let after = shop.read("apps/www/Cargo.toml");
        assert!(
            after.contains("domain_billing = { workspace = true, features = [\"server\"] }"),
            "{after}"
        );
    }

    #[test]
    fn saving_an_app_wiring_opens_a_span_naming_the_app_the_package_and_the_manifest() {
        let shop = ShopProject::new();
        let wiring = AppWiring::staged(shop.project(), "www", &billing(), &[]).unwrap();
        let manifest = shop.project().app_dir("www").join("Cargo.toml");
        let (saved, logs) = logged(|| wiring.save(&billing()));
        saved.unwrap();
        let opened = logs
            .lines()
            .find(|line| line.contains("save{"))
            .unwrap_or_else(|| panic!("no save span: {logs}"));
        assert!(opened.contains("DEBUG"), "{logs}");
        assert_span(
            opened,
            "save",
            &[
                ("app", "www"),
                ("package", "\"domain_billing\""),
                ("path", &manifest.display().to_string()),
            ],
        );
    }

    #[test]
    fn an_app_wiring_that_cannot_be_saved_is_a_file_io_error_logged_by_no_one_but_the_command() {
        let shop = ShopProject::new();
        let wiring = AppWiring::staged(shop.project(), "www", &billing(), &[]).unwrap();
        shop.remove("apps/www/Cargo.toml");
        fs::create_dir(shop.project().app_dir("www").join("Cargo.toml")).unwrap();
        let (saved, logs) = logged(|| wiring.save(&billing()));
        let err = saved.expect_err("a directory stands where the manifest goes");
        assert!(matches!(err, CliError::FileIo { .. }), "{err:?}");
        assert!(!logs.contains("ERROR"), "{logs}");
        assert!(!logs.contains("now depends on the domain"), "{logs}");
    }

    #[test]
    fn an_app_on_no_domain_is_wired_plainly_and_asks_nothing() {
        let shop = ShopProject::new();
        shop.put("apps/www/Cargo.toml", "[package]\nname = \"www\"\n");
        let (wiring, logs) = logged(|| AppWiring::staged(shop.project(), "www", &billing(), &[]));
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
        let err = AppWiring::staged(shop.project(), "www", &billing(), &[])
            .err()
            .expect("no manifest");
        assert!(matches!(err, CliError::FileIo { .. }), "{err:?}");
    }

    #[test]
    fn the_features_asked_are_those_of_every_app_each_once() {
        let shop = ShopProject::new();
        let mut first = AppWiring::staged(shop.project(), "www", &billing(), &[]).unwrap();
        first.asked = vec![DomainCargoFeature::Server];
        let mut second = AppWiring::staged(shop.project(), "www", &billing(), &[]).unwrap();
        second.asked = vec![DomainCargoFeature::Server, DomainCargoFeature::Device];
        assert_eq!(
            features_asked(&[first, second]),
            DomainCargoFeature::closure([DomainCargoFeature::Server, DomainCargoFeature::Device])
        );
    }

    /// `www` as a worker: it asks its first domain for `server` and `events`.
    fn worker_shop() -> ShopProject {
        let shop = ShopProject::new();
        shop.put(
            "apps/www/Cargo.toml",
            "[package]\nname = \"www\"\n\n[dependencies]\n\
             domain_shop = { workspace = true, features = [\"server\", \"events\"] }\n",
        );
        shop
    }

    /// The plan of adding `billing` holding `contents`, asked `asked` by the apps it is added to.
    fn addition_of(
        contents: Vec<DomainContent>,
        asked: Vec<DomainCargoFeature>,
    ) -> DomainAdditionPlan {
        DomainAdditionPlan {
            plan: ProjectPlan::new(
                "shop",
                std::path::PathBuf::from("shop"),
                &[],
                AppDomains::one(billing()),
            )
            .with_contents(contents)
            .with_asked_features(asked),
            apps: Vec::new(),
        }
    }

    #[test]
    fn a_domain_declaring_nothing_that_brings_sqlx_leaves_the_patch_and_says_why() {
        let addition = addition_of(
            vec![DomainContent::Actions],
            vec![DomainCargoFeature::Server],
        );
        let (patch, logs) = logged(|| addition.sqlx_sqlite_patch());
        assert_eq!(patch, SqlxSqlitePatch::Leave);
        assert!(
            logs.contains(
                "the domain declares no feature that brings sqlx; the sqlx-sqlite patch is not checked"
            ),
            "{logs}"
        );
        assert!(logs.contains("features=[Server]"), "{logs}");
    }

    #[test]
    fn a_domain_declaring_events_or_the_sync_server_ensures_the_patch() {
        for addition in [
            addition_of(vec![DomainContent::Events], vec![]),
            addition_of(vec![DomainContent::Slices], vec![]),
            addition_of(vec![], vec![DomainCargoFeature::SyncServer]),
        ] {
            assert_eq!(addition.sqlx_sqlite_patch(), SqlxSqlitePatch::Ensure);
        }
    }

    #[test]
    fn a_worker_does_not_ask_a_new_domain_without_events_for_them() {
        let shop = worker_shop();
        let (wiring, logs) = logged(|| {
            AppWiring::staged(shop.project(), "www", &billing(), &[DomainContent::Actions])
        });
        let wiring = wiring.unwrap();
        assert_eq!(wiring.asked, [DomainCargoFeature::Server]);
        assert!(
            logs.contains("only when it holds it") && logs.contains("holds=false"),
            "{logs}"
        );
        wiring.save(&billing()).unwrap();
        let after = shop.read("apps/www/Cargo.toml");
        assert!(
            after.contains("domain_billing = { workspace = true, features = [\"server\"] }"),
            "{after}"
        );
    }

    #[test]
    fn a_worker_asks_a_new_domain_holding_events_for_them() {
        let shop = worker_shop();
        let wiring =
            AppWiring::staged(shop.project(), "www", &billing(), &[DomainContent::Events]).unwrap();
        assert_eq!(
            wiring.asked,
            [DomainCargoFeature::Server, DomainCargoFeature::Events]
        );
    }

    #[test]
    fn authz_is_asked_only_of_a_domain_holding_the_authz_module() {
        assert!(!is_asked_of(
            DomainCargoFeature::Authz,
            &[DomainContent::Models]
        ));
        assert!(is_asked_of(
            DomainCargoFeature::Authz,
            &[DomainContent::Authz]
        ));
    }

    #[test]
    fn server_is_asked_of_a_new_domain_whatever_it_holds() {
        assert!(is_asked_of(DomainCargoFeature::Server, &[]));
    }

    #[test]
    fn a_domain_asked_for_nothing_is_given_nothing() {
        assert!(given_for_apps(&[DomainContent::Models], &[]).is_empty());
    }
}
