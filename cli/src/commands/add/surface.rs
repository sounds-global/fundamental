//! `fun add surface <kind>`: add a runtime surface to an existing app.

use std::fs;
use std::path::Path;

use tracing::field::{Empty, display};
use tracing::{Span, debug, instrument, warn};

use super::app_lib;
use super::{AddSurfaceArgs, SurfaceAddition};
use crate::commands::generate::{MountKind, MountedItem};
use crate::commands::new::CheckedScaffoldFiles;
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::helpers::{
    AppDomains, CrateManifest, DomainCargoFeature, DomainFeature, FeatureListEdit, Manifest,
    Project, SqlxSqlitePatch, StagedDomains, WorkerSample, WorkspaceManifest, write_file,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext, Surface};

const TAILWIND_CSS_COMMAND: &str = "tailwindcss -i styles/input.css -o dist/app.css";

/// Register the surface in `fun.toml` and add its builder line, handlers and feature to the app.
///
/// The domains of a web surface are resolved, and checked for their `server` feature, and the
/// native surface's files are checked for one already in their way, before anything is written:
/// a refusal leaves `fun.toml` and the app as they were. No file of the native crate is ever
/// replaced. A domain that lacks the feature (`sync-server` for the sync surface, `events` for a
/// worker) has it added, and the output says so. A worker's sample message is written into the
/// `events` module of the app's first domain, which is added when the domain lacks it. A
/// `--domain` given to any other surface than web is ignored, and the output says so. A server
/// surface, which pulls sqlx, adds the `sqlx-sqlite` patch to a workspace that lacks it, and
/// reports it; the native surface never does.
///
/// # Errors
/// A [`CliError`] if the project or app cannot be found, the surface is already declared, a
/// prompt fails, or a file cannot be read or written. For the native surface also: a file already
/// where the native crate writes one ([`CliError::ScaffoldFilesExist`]). For the web surface
/// also: a `--domain` naming no domain ([`CliError::UnknownDomain`]), several domains and no
/// `--domain` in an unattended run ([`CliError::AmbiguousDomainCrate`]), a multi-select confirmed
/// with none ticked ([`CliError::NoDomainChosen`]), a domain at `domain/<name>/` the workspace
/// does not declare ([`CliError::UndeclaredDomain`]). For the web and sync surfaces, a domain
/// that defines the feature differently ([`CliError::DomainFeatureConflict`]).
#[instrument(skip(args, ctx), fields(app = %args.app, kind = args.kind.as_str()))]
pub(crate) fn run(args: AddSurfaceArgs, ctx: CommandContext) -> CliResult<()> {
    let project = Project::discover()?;
    let mut manifest = Manifest::load(&project.manifest_path())?;

    if !manifest.has_app(&args.app) {
        return Err(CliError::AppNotFound {
            app: args.app.clone(),
        });
    }
    if manifest.has_surface(&args.app, args.kind) {
        return Err(CliError::AlreadyExists {
            what: "surface".to_string(),
            name: format!("{}.{}", args.app, args.kind.as_str()),
        });
    }

    let prompts = ScaffoldPrompts::new(ctx);
    let resolver = PlanResolver::for_run_without_yes(&prompts);
    let tailwind = resolver.tailwind(args.tailwind, &[args.kind])?;
    let ui = prompts.ui();
    let (route, staged) = surface_route(&resolver, &args, &project, &manifest, ui)?;

    // Matches the `fun new` defaults (worker ignores it).
    manifest.add_surface(&args.app, args.kind, args.kind.default_port())?;
    if tailwind {
        manifest.set_web_css_command(&args.app, TAILWIND_CSS_COMMAND)?;
    }
    manifest.save()?;
    staged.apply(ui)?;

    match route {
        SurfaceRoute::Web(domains) => {
            add_web(&project, &manifest, &args, &domains, ui)?;
            print_web_guidance(ui, &args.app, tailwind, &domains);
        }
        SurfaceRoute::Native(files) => add_native(&project, &args, &files, ui)?,
        SurfaceRoute::BuilderLine => {
            add_builder_line(&project, &manifest, &args, ui)?;
            WorkspaceManifest::list_workspace_members(
                project.root(),
                &[] as &[&str],
                sqlx_sqlite_patch(args.kind),
                ui,
            )?;
        }
    }
    ui.blank();
    Ok(())
}

/// The `sqlx-sqlite` patch adding the surface `kind` asks of the workspace: ensured when it
/// [brings sqlx](Surface::brings_sqlx); when it does not, that is logged with the kind.
fn sqlx_sqlite_patch(kind: Surface) -> SqlxSqlitePatch {
    let patch = SqlxSqlitePatch::when(kind.brings_sqlx());
    if patch == SqlxSqlitePatch::Leave {
        debug!(
            kind = kind.as_str(),
            "the surface brings no sqlx; the sqlx-sqlite patch is not checked"
        );
    }
    patch
}

/// The way a surface is added to its app, with what that way needs resolved before `fun.toml` or
/// any file is written.
#[derive(Debug)]
enum SurfaceRoute {
    /// The web surface: its islands crate, depending on these domains, each with its `server`
    /// feature.
    Web(AppDomains),
    /// The native surface: a sibling crate of all-new files, none of which is there yet.
    Native(CheckedScaffoldFiles),
    /// A surface that is one builder line on the app's `App`.
    BuilderLine,
}

/// The way the surface of `args` is added, with what its domains lack for it, staged before
/// anything is written.
///
/// The web surface resolves its domains and stages the `server` feature each lacks. The native
/// surface gathers its crate's files and refuses any already in their way. The sync
/// surface stages the `sync-server` feature each of the app's domains lacks, and a worker what
/// [`WorkerSample::stage`] stages: the `events` feature, the `events` module of the first domain
/// and its sample message. A domain with no manifest is skipped by
/// [`AppDomains::provision_holding`], with a warning. Every
/// other surface reads the app's domains from its manifest once it is added; a `--domain` given
/// to a surface other than web is reported as ignored, in the output and as a warning.
///
/// # Errors
/// For the web surface, what [`PlanResolver::app_domains`] refuses; for the web, sync and worker
/// surfaces, [`CliError::DomainFeatureConflict`] for a domain that defines the feature
/// differently, or a manifest that cannot be read; for the native surface, what
/// [`planned_native_crate`] refuses.
#[instrument(skip_all, fields(app = %args.app, kind = args.kind.as_str(), domains = ?args.domain))]
fn surface_route(
    resolver: &PlanResolver<'_>,
    args: &AddSurfaceArgs,
    project: &Project,
    manifest: &Manifest,
    ui: &Ui,
) -> CliResult<(SurfaceRoute, StagedDomains)> {
    let root = project.root();
    match args.kind {
        Surface::Web => {
            let domains = resolver.app_domains(args.domain.as_deref(), project)?;
            let provisions = domains.provision(root, &[DomainCargoFeature::Server])?;
            Ok((SurfaceRoute::Web(domains), provisions.into()))
        }
        Surface::Native => {
            let files = planned_native_crate(project, manifest, &args.app)?;
            let route = reading_the_apps_domains(SurfaceRoute::Native(files), args, ui);
            Ok((route, Vec::new().into()))
        }
        Surface::Sync => {
            let route = reading_the_apps_domains(SurfaceRoute::BuilderLine, args, ui);
            let domains = project.app_domains(&args.app);
            let provisions = domains.provision(root, &[DomainCargoFeature::SyncServer])?;
            Ok((route, provisions.into()))
        }
        Surface::Worker => {
            let route = reading_the_apps_domains(SurfaceRoute::BuilderLine, args, ui);
            let domains = project.app_domains(&args.app);
            let staged = WorkerSample::stage(root, &domains, &[])?;
            Ok((route, staged))
        }
        Surface::Socket | Surface::Api => Ok((
            reading_the_apps_domains(SurfaceRoute::BuilderLine, args, ui),
            Vec::new().into(),
        )),
    }
}

/// `route`, a way that reads the app's domains from its manifest and so resolves none here; a
/// `--domain` the surface was given is reported as ignored.
fn reading_the_apps_domains(route: SurfaceRoute, args: &AddSurfaceArgs, ui: &Ui) -> SurfaceRoute {
    let flagged = args.domain.is_some();
    debug!(
        flagged,
        "not the web surface: the app's domains are read from its manifest"
    );
    if flagged {
        report_domain_flag_ignored(args.kind, ui);
    }
    route
}

/// Tells the developer, and the log, that `--domain` was given to a surface that does not take it.
fn report_domain_flag_ignored(kind: Surface, ui: &Ui) {
    warn!(
        kind = kind.as_str(),
        "`--domain` chooses the domains of the web surface only; ignored for this one"
    );
    ui.note(domain_flag_ignored_note(kind));
}

/// The line that tells the developer `--domain` was ignored for the `kind` surface.
fn domain_flag_ignored_note(kind: Surface) -> String {
    format!(
        "`--domain` is ignored: it chooses the domains of the web surface only, and the {} surface uses the domains the app already depends on",
        kind.as_str()
    )
}

/// The native surface: its sibling crate of all-new `files`, written outright.
#[instrument(skip_all, fields(app = %args.app))]
fn add_native(
    project: &Project,
    args: &AddSurfaceArgs,
    files: &CheckedScaffoldFiles,
    ui: &Ui,
) -> CliResult<()> {
    write_native_tree(project, &args.app, files, sqlx_sqlite_patch(args.kind), ui)?;
    print_added(ui, args);
    print_native_guidance(ui, &args.app);
    Ok(())
}

/// The web surface: its islands crate; the caller prints the setup to wire by hand.
///
/// It alone asks which domains (`--domain`), so the other surfaces need no such flag; the caller
/// has already given each of `domains` the `server` feature.
#[instrument(skip_all, fields(app = %args.app, domains = %domains.packages()))]
fn add_web(
    project: &Project,
    manifest: &Manifest,
    args: &AddSurfaceArgs,
    domains: &AppDomains,
    ui: &Ui,
) -> CliResult<()> {
    let app_crate_bundle = manifest.has_surface(&args.app, Surface::Sync)
        || manifest.has_surface(&args.app, Surface::Native);
    let islands = if app_crate_bundle {
        None
    } else {
        write_islands_crate(project.root(), &args.app, domains)?
    };
    WorkspaceManifest::list_workspace_members(
        project.root(),
        islands.as_slice(),
        sqlx_sqlite_patch(args.kind),
        ui,
    )?;
    if let Some(islands) = islands {
        ui.status(format!(
            "wrote {islands}: the browser bundle is built from it; keep each `#[island]` in a crate it uses, never in pages/"
        ));
    }
    print_added(ui, args);
    Ok(())
}

/// A surface that is one builder line on the app's `App`, with its handlers and features.
#[instrument(skip_all, fields(app = %args.app, kind = args.kind.as_str()))]
fn add_builder_line(
    project: &Project,
    manifest: &Manifest,
    args: &AddSurfaceArgs,
    ui: &Ui,
) -> CliResult<()> {
    let domains = project.app_domains(&args.app);
    let addition = SurfaceAddition {
        app: &args.app,
        kind: args.kind,
        web: manifest.has_surface(&args.app, Surface::Web),
        domains: &domains,
    };
    let edit = add_to_app(project, &addition)?;
    print_added(ui, args);
    print_app_guidance(ui, &addition, edit)
}

/// What [`add_to_app`] did to the app's library and manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppEdit {
    /// Neither file was touched: the surface is left to add by hand.
    LeftAlone,
    /// The surface is in the library, with every feature it needs in the manifest.
    Added,
    /// The surface is in the library, but the manifest had no list to ask the domain's feature in.
    AddedWithoutDomainFeature,
}

impl AppEdit {
    /// Whether the feature `kind` needs of the domain is still to be enabled by hand.
    fn leaves_domain_feature(self, kind: Surface) -> bool {
        match self {
            Self::LeftAlone => kind.domain_feature().is_some(),
            Self::Added => false,
            Self::AddedWithoutDomainFeature => true,
        }
    }
}

fn print_added(ui: &Ui, args: &AddSurfaceArgs) {
    ui.blank();
    ui.section(format!(
        "Added {} surface to {}",
        args.kind.as_str(),
        args.app
    ));
    ui.blank();
}

/// Adds the surface to the app's `App` and its features to the manifest, answering what it did.
///
/// [`AppEdit::LeftAlone`] leaves the app untouched: its library cannot be read, or has no `app()`
/// built by `fundamental::app!()`. Both files are read before either is written, and every edit
/// of the manifest is staged on it before it is written once. A manifest with no list to ask a
/// domain's feature in is a warning and [`AppEdit::AddedWithoutDomainFeature`].
///
/// # Errors
/// [`CliError::FileIo`] if the manifest cannot be read, or either file cannot be written, or
/// [`CliError::TomlSyntax`] if the manifest is not valid TOML.
#[instrument(
    skip_all,
    fields(
        app = addition.app,
        kind = addition.kind.as_str(),
        web = addition.web,
        domains = %addition.domains.packages()
    )
)]
fn add_to_app(project: &Project, addition: &SurfaceAddition<'_>) -> CliResult<AppEdit> {
    let dir = project.app_dir(addition.app);
    let lib_path = dir.join("src").join("lib.rs");
    let Some(added) = with_surface(&lib_path, addition) else {
        return Ok(AppEdit::LeftAlone);
    };
    let manifest_path = dir.join("Cargo.toml");
    let mut manifest = CrateManifest::load(&manifest_path)?;
    let fundamental_feature = app_lib::add_feature(&mut manifest, addition.kind, addition.web)?;
    let domain_feature = app_lib::add_domain_feature(&mut manifest, addition)?;
    write_file(&lib_path, &added)?;
    let (edited, edit) = settle_domain_feature(
        &manifest_path,
        addition,
        fundamental_feature,
        domain_feature,
    );
    if edited {
        manifest.save()?;
    }
    Ok(edit)
}

/// Whether the manifest is to be written, and what the edit amounts to, given what became of
/// the `fundamental_feature` the surface asked and of the domain's.
///
/// A manifest with no list to ask the domain's feature in is a warning naming it.
fn settle_domain_feature(
    manifest_path: &Path,
    addition: &SurfaceAddition<'_>,
    fundamental_feature: Option<FeatureListEdit>,
    domain_feature: DomainFeature,
) -> (bool, AppEdit) {
    let fundamental_added =
        settle_fundamental_feature(manifest_path, addition, fundamental_feature);
    match domain_feature {
        DomainFeature::Added => (true, AppEdit::Added),
        DomainFeature::NotNeeded | DomainFeature::AlreadyAsked => {
            (fundamental_added, AppEdit::Added)
        }
        DomainFeature::NoListToEdit => {
            warn!(
                manifest = %manifest_path.display(),
                "the app manifest has no feature list under the name of each domain; their feature is left to enable by hand"
            );
            (fundamental_added, AppEdit::AddedWithoutDomainFeature)
        }
    }
}

/// Whether the surface's feature of `fundamental` was added to the manifest at `manifest_path`,
/// given what became of the `fundamental_feature` it asked. A manifest with no list to ask it in
/// is a warning naming the manifest, the feature and the list looked for: the `ssr` crate
/// feature of a web app, the `fundamental` dependency's `features` otherwise.
fn settle_fundamental_feature(
    manifest_path: &Path,
    addition: &SurfaceAddition<'_>,
    fundamental_feature: Option<FeatureListEdit>,
) -> bool {
    match fundamental_feature {
        Some(FeatureListEdit::Added) => true,
        Some(FeatureListEdit::NoList) => {
            let list = if addition.web {
                "the `ssr` crate feature"
            } else {
                "the `fundamental` dependency's `features`"
            };
            warn!(
                manifest = %manifest_path.display(),
                feature = addition.kind.fundamental_feature(),
                web = addition.web,
                list,
                "the app manifest has no feature list to ask `fundamental` for the surface's feature in; left to enable by hand"
            );
            false
        }
        Some(FeatureListEdit::AlreadyListed) | None => false,
    }
}

/// The library at `path` with the surface added to its `App`.
///
/// `None`, with a warning, when it cannot be read or has no `app()` built by `fundamental::app!()`:
/// the surface is then left for the developer to add by hand.
#[instrument(skip_all, fields(path = %path.display(), kind = addition.kind.as_str()))]
fn with_surface(path: &Path, addition: &SurfaceAddition<'_>) -> Option<String> {
    let lib = fs::read_to_string(path)
        .inspect_err(|error| {
            warn!(path = %path.display(), ?error, "app library unreadable; the surface is left to add by hand");
        })
        .ok()?;
    app_lib::add_surface(&lib, addition).or_else(|| {
        warn!(path = %path.display(), "no `app()` built by `fundamental::app!()`; the surface is left to add by hand");
        None
    })
}

/// Write `apps/<app>/islands`, returning the workspace member the caller lists; one already
/// there is left alone (`Ok(None)`).
///
/// # Errors
/// [`CliError::FileIo`] if a file cannot be written.
#[instrument(skip(domains), fields(root = %root.display(), domains = %domains.packages()))]
fn write_islands_crate(root: &Path, app: &str, domains: &AppDomains) -> CliResult<Option<String>> {
    use crate::commands::new::{islands_cargo_toml, islands_lib_rs};
    use crate::helpers::sanitize_crate_name;

    let islands = root.join("apps").join(app).join("islands");
    if islands.join("Cargo.toml").exists() {
        return Ok(None);
    }
    let app_crate = sanitize_crate_name(app);
    write_file(
        &islands.join("Cargo.toml"),
        &islands_cargo_toml(&app_crate, domains),
    )?;
    write_file(
        &islands.join("src").join("lib.rs"),
        &islands_lib_rs(app, &app_crate, domains),
    )?;
    Ok(Some(format!("apps/{app}/islands")))
}

/// The files of `apps/<app>/native`, generated against the app's domains, once none of them is
/// found there yet. The span records the domains once they are read.
///
/// # Errors
/// [`CliError::ScaffoldFilesExist`] naming each file already in their way, or [`CliError::FileIo`]
/// when whether one exists cannot be told.
#[instrument(skip_all, fields(app = %app, domains = Empty))]
fn planned_native_crate(
    project: &Project,
    manifest: &Manifest,
    app: &str,
) -> CliResult<CheckedScaffoldFiles> {
    use crate::commands::new::native_crate_scaffold;
    use crate::commands::scaffold::ProjectPlan;

    // The native templates read the project's name, which the bundle identifier and the
    // Android package derive from, besides the app's, so they still take a plan.
    let root = project.root().to_path_buf();
    let name = manifest
        .project_name()
        .unwrap_or_else(|| fallback_project_name(&root));
    let domains = project.app_domains(app);
    Span::current().record("domains", display(domains.packages()));
    let plan = ProjectPlan::new(&name, root.clone(), &[Surface::Native], domains).with_app(app);
    let native_dir = root.join("apps").join(app).join("native");
    native_crate_scaffold(&plan, &native_dir).refuse_existing()
}

/// Write `apps/<app>/native` from `files`, never replacing a file, and register it and its hooks
/// crate in the workspace.
///
/// # Errors
/// [`CliError::ScaffoldFilesExist`] if a file exists by the time it is written,
/// [`CliError::FileIo`] if a file or the workspace manifest cannot be read or written,
/// [`CliError::TomlSyntax`] if the workspace manifest is not TOML, or [`CliError::TomlParse`] if
/// its `workspace` is not a table or its `members` not an array.
#[instrument(skip_all, fields(app = %app))]
fn write_native_tree(
    project: &Project,
    app: &str,
    files: &CheckedScaffoldFiles,
    sqlx_sqlite: SqlxSqlitePatch,
    ui: &Ui,
) -> CliResult<()> {
    files.write_new()?;
    WorkspaceManifest::list_workspace_members(
        project.root(),
        &[
            format!("apps/{app}/native"),
            format!("apps/{app}/native/hooks"),
        ],
        sqlx_sqlite,
        ui,
    )?;
    Ok(())
}

/// The project name a `fun.toml` that names none falls back to: its root directory's name, else
/// `app`. Either fallback is a warning naming the root, the source and the name chosen.
fn fallback_project_name(root: &Path) -> String {
    let (name, fallback) = root.file_name().map_or_else(
        || ("app".to_owned(), "default name"),
        |dir| (dir.to_string_lossy().into_owned(), "root directory name"),
    );
    warn!(
        root = %root.display(),
        name,
        fallback,
        "fun.toml names no project; the native app takes a fallback project name"
    );
    name
}

/// What is left for an added surface, or the exact line to add when the library has no `app()`.
///
/// The feature to enable by hand is named after each domain, as the app's manifest names it.
///
/// # Errors
/// [`CliError::Internal`] for a surface that is not one builder line (web, native).
fn print_app_guidance(ui: &Ui, addition: &SurfaceAddition<'_>, edit: AppEdit) -> CliResult<()> {
    let SurfaceAddition {
        app, kind, domains, ..
    } = *addition;
    let line =
        crate::commands::new::surface_line(kind, false).ok_or_else(|| CliError::Internal {
            detail: format!("{} surface has no builder line", kind.as_str()),
        })?;
    let first = line.lines().next().unwrap_or_default().trim();
    match edit {
        AppEdit::Added => ui.status(format!(
            "added `{first}` to app() in apps/{app}/src/lib.rs, with its handlers and its features"
        )),
        AppEdit::AddedWithoutDomainFeature => ui.status(format!(
            "added `{first}` to app() in apps/{app}/src/lib.rs, with its handlers; the domain's feature is left to enable"
        )),
        AppEdit::LeftAlone => {
            ui.section(format!(
                "Add it to the `App` in apps/{app}/src/lib.rs, after `fundamental::app!()`"
            ));
            for code in line.lines() {
                ui.code(code.trim());
            }
        }
    }
    if let Some(feature) = kind.domain_feature()
        && edit.leaves_domain_feature(kind)
    {
        for domain in domains.iter() {
            ui.note(format!(
                "enable `{}/{}` on the app's domain dependency",
                domain.dependency_key(),
                feature.name()
            ));
        }
    }
    print_surface_notes(ui, kind);
    Ok(())
}

fn print_surface_notes(ui: &Ui, kind: Surface) {
    match kind {
        Surface::Worker => {
            ui.note("it connects to NATS from `[messaging.nats]` when it starts; list each `#[subscribe]` handler in `mount_workers!`");
        }
        Surface::Socket => {
            ui.note("the runtime drains it on SIGTERM: every connection is told 1001 and a running handler finishes first");
            ui.note("`.socket_config(WsConfig::public)` serves every connection without authenticating; without it, a connection that binds no principal (`WsContext::bind_principal`) within ten seconds is closed");
        }
        Surface::Api => {
            ui.note("its routes are served over the app's state, at `[apps.<app>.api]`; a test answers them with `app().api_router()`");
        }
        Surface::Sync => {
            ui.note("list each slice in `mount_slices!`");
            ui.note("it serves the app's default SQL pool, or its default CQL keyspace when it declares no SQL database");
        }
        Surface::Web | Surface::Native => {}
    }
}

/// What the app crate itself must provide; it is user code, so it is not edited.
fn print_native_guidance(ui: &Ui, app: &str) {
    ui.section(format!(
        "Generated apps/{app}/native (host crate, hooks plugin, platforms/)"
    ));
    ui.detail("The native crate hosts the app crate's pages and actions, so the app crate must be web-shaped:");
    ui.code("# apps/<app>/Cargo.toml");
    ui.code("[lib]");
    ui.code("crate-type = [\"cdylib\", \"rlib\"]");
    ui.code("[features]");
    ui.code("ssr = [\"fundamental/web\", ...]                # native host build");
    ui.code("hydrate = [\"fundamental/web-hydrate\", \"leptos/hydrate\", ...]");
    ui.code("tauri = [\"hydrate\", \"fundamental/web-hydrate-tauri\"]  # webview bundle");
    ui.detail("plus a pages/ directory, a build.rs pages scan, and `fundamental::mount_actions! {}` in lib.rs — mirror an app from `fun new --surfaces web,native`.");
    ui.note("run it with: fun dev <app> native (desktop) or --platform ios|android");
    ui.note("hand-written platform code goes under apps/<app>/native/platforms/ (see its README)");
}

/// The web setup to wire by hand: wasm library target, Leptos dependencies, `pages/`, build script.
#[expect(clippy::too_many_lines, reason = "readability baseline")]
fn print_web_guidance(ui: &Ui, app: &str, tailwind: bool, domains: &AppDomains) {
    ui.detail(format!(
        "In apps/{app}/Cargo.toml, build a wasm library alongside the binary:"
    ));
    ui.code("[lib]");
    ui.code("crate-type = [\"cdylib\", \"rlib\"]");
    ui.code("[features]");
    let server = domains.feature_entries("server");
    ui.code(server_capability_comment(domains));
    ui.code("# handlers and the engines they query). The browser build enables neither, and");
    ui.code("# links neither — while using the very same model types.");
    ui.code(format!(
        "ssr = [\"fundamental/web\", {}]  # the server build (default)",
        server.join(", ")
    ));
    ui.code("hydrate = [\"fundamental/web-hydrate\"]       # the browser build");
    ui.code("[dependencies]");
    for domain in domains.iter() {
        ui.code(format!(
            "{}  # non-optional: compiled into both builds",
            domain.dependency(2, &[])
        ));
    }
    ui.code("leptos = { version = \"0.8\", default-features = false, features = [\"islands\"] }");
    ui.code("serde = { version = \"1\", features = [\"derive\"] }");
    ui.code("wasm-bindgen = \"0.2\"");
    ui.code("[build-dependencies]");
    ui.code("fundamental_build = { workspace = true }");
    ui.blank();
    ui.detail("Add a build.rs that checks the pages and generates their routes and browser entry:");
    ui.code("fn main() -> std::process::ExitCode {");
    ui.code(
        "    fundamental_build::PagesBuild::run_build_script(fundamental_build::Hydration::Plain)",
    );
    ui.code("}");
    ui.blank();
    ui.detail("Declare the domain actions this app mounts — `mount_actions!` generates the");
    ui.detail("browser stubs, so no build-time source scan is involved:");
    ui.code(mount_actions_example(domains));
    ui.blank();
    ui.detail(format!(
        "Write pages under apps/{app}/pages/ (a `page` fn per file):"
    ));
    ui.code("// pages/index.rs");
    ui.code("use fundamental::web::prelude::*;");
    ui.code("pub fn page() -> impl IntoView { view! { <h1>\"Hello\"</h1> } }");
    ui.blank();
    ui.detail(format!(
        "Then serve them from the `App` in apps/{app}/src/lib.rs (behind `#[cfg(feature = \"ssr\")]`):"
    ));
    ui.code("include!(concat!(env!(\"OUT_DIR\"), \"/pages.rs\")); // generated register_pages");
    ui.code("    fundamental::app!()");
    ui.code("        .pages(|router| register_actions(register_pages(router)?))");
    ui.code("        .actions(describe_actions)");
    ui.code("        .state(|_| Ok(()))");
    ui.note("the app serves the bundle (from disk and live-reloaded in development), the dev tools and its document shell");

    if tailwind {
        ui.blank();
        ui.section("Tailwind CSS");
        ui.detail(format!(
            "The `css_command` was added to fun.toml. Finish the setup in apps/{app}:"
        ));
        ui.code("// styles/input.css");
        ui.code("@import \"tailwindcss\";");
        ui.code("@source \"../pages\";");
        ui.blank();
        ui.detail("Link the built stylesheet from every page's head, through the app's document:");
        ui.code(".document(fundamental::web::Document::new().head(style_links))");
        ui.detail("Then `fun build`/`fun dev` runs Tailwind into dist/app.css before the bundle.");
    }
}

/// The first line of the comment over the `ssr` feature, naming the `server` feature of each domain.
fn server_capability_comment(domains: &AppDomains) -> String {
    let features: Vec<String> = domains
        .iter()
        .map(|domain| format!("`{}/server`", domain.dependency_key()))
        .collect();
    format!(
        "# {} is a domain crate's server capability (its `#[action]`",
        features.join(" or ")
    )
}

/// The `mount_actions!` example, with one action of each domain under the domain's own name.
///
/// Each entry is built by [`MountedItem`] as an action, so it is the path `fun generate action`
/// writes into a mount list: the marker type re-exported at the domain crate's root
/// (`domain_shop::CreateThing`).
fn mount_actions_example(domains: &AppDomains) -> String {
    let actions: Vec<String> = domains
        .iter()
        .map(|domain| {
            MountedItem::new(MountKind::Action, domain, "CreateThing")
                .path()
                .to_owned()
        })
        .collect();
    format!("fundamental::mount_actions! {{ {} }}", actions.join(", "))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::{
        DomainAddition, DomainCrate, DomainDependency, DomainProvision, ShopProject, assert_span,
        logged,
    };

    fn workspace() -> TempDir {
        let root = TempDir::new().expect("a project");
        fs::write(
            root.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"domain\", \"apps/www\"]\n",
        )
        .expect("the workspace");
        root
    }

    /// The sync surface being added to `www`, which depends on `domains`.
    fn sync(domains: &AppDomains) -> SurfaceAddition<'_> {
        SurfaceAddition {
            app: "www",
            kind: Surface::Sync,
            web: false,
            domains,
        }
    }

    /// The shop project with its domain's manifest gone: the app's domain is then the single
    /// `domain`, which has no manifest to edit.
    fn with_no_domain_manifest() -> ShopProject {
        let shop = ShopProject::new();
        shop.remove("domain/shop/Cargo.toml");
        shop
    }

    /// What [`surface_route`] stages for adding the surface `kind` to `www`, with what it logged.
    fn staged_of(shop: &ShopProject, kind: Surface) -> (StagedDomains, String) {
        let prompts = ScaffoldPrompts::new(CommandContext::new(true));
        let resolver = PlanResolver::new(&prompts, false);
        let manifest = manifest_of(shop);
        let (staged, logs) = logged(|| {
            surface_route(
                &resolver,
                &args_of(kind),
                shop.project(),
                &manifest,
                prompts.ui(),
            )
        });
        (staged.expect("staged").1, logs)
    }

    #[test]
    fn a_domain_with_no_manifest_is_given_no_feature_by_the_sync_surface() {
        let shop = with_no_domain_manifest();
        let (staged, _logs) = staged_of(&shop, Surface::Sync);
        assert!(staged.provisions().is_empty(), "{staged:?}");
    }

    #[test]
    fn a_domain_with_no_manifest_is_given_no_feature_by_the_worker_surface() {
        let shop = with_no_domain_manifest();
        let (staged, _logs) = staged_of(&shop, Surface::Worker);
        assert!(staged.provisions().is_empty(), "{staged:?}");
    }

    #[test]
    fn a_domain_with_no_manifest_is_given_no_sample_by_the_worker_surface() {
        let shop = with_no_domain_manifest();
        let (staged, _logs) = staged_of(&shop, Surface::Worker);
        assert_eq!(staged.sampled_domain(), None);
    }

    #[test]
    fn a_domain_with_no_manifest_is_a_warning_naming_it_for_the_sync_surface() {
        let shop = with_no_domain_manifest();
        let (_staged, logs) = staged_of(&shop, Surface::Sync);
        assert!(
            logs.contains("WARN")
                && logs.contains("no manifest for the domain; skipped")
                && logs.contains("package=\"domain\""),
            "{logs}"
        );
    }

    #[test]
    fn a_domain_with_no_manifest_is_a_warning_naming_it_for_the_worker_surface() {
        let shop = with_no_domain_manifest();
        let (_staged, logs) = staged_of(&shop, Surface::Worker);
        assert!(
            logs.contains("WARN")
                && logs.contains("no manifest for the domain; skipped")
                && logs.contains("package=\"domain\""),
            "{logs}"
        );
    }

    #[test]
    fn a_worker_surface_writes_no_sample_into_a_domain_with_no_manifest() {
        let shop = with_no_domain_manifest();
        let (staged, _logs) = staged_of(&shop, Surface::Worker);
        staged.apply(&Ui::new(true)).expect("left alone");
        assert!(!shop.path("domain/src/events/hello.rs").exists());
    }

    #[test]
    fn a_worker_surface_samples_the_apps_first_domain() {
        let shop = ShopProject::new();
        let (staged, _logs) = staged_of(&shop, Surface::Worker);
        assert_eq!(
            staged.sampled_domain().map(DomainCrate::package),
            Some("domain_shop")
        );
    }

    #[test]
    fn a_sync_surface_is_added_with_every_feature_it_needs() {
        let shop = ShopProject::new();
        let domain = shop.project().app_domains("www");
        let edit = add_to_app(shop.project(), &sync(&domain)).expect("added");
        assert_eq!(edit, AppEdit::Added);
    }

    #[test]
    fn a_sync_surface_asks_the_apps_domain_for_its_slices() {
        let shop = ShopProject::new();
        let domain = shop.project().app_domains("www");
        add_to_app(shop.project(), &sync(&domain)).expect("added");
        let manifest = shop.read("apps/www/Cargo.toml");
        assert!(
            manifest.contains("features = [\"sync-server\", \"server\"]"),
            "{manifest}"
        );
    }

    #[test]
    fn a_manifest_that_does_not_name_the_domain_leaves_its_feature_to_enable_by_hand() {
        let shop = ShopProject::new();
        let edit = add_to_app(shop.project(), &sync(&AppDomains::single())).expect("added");
        assert_eq!(edit, AppEdit::AddedWithoutDomainFeature);
    }

    #[test]
    fn a_domain_feature_left_to_enable_by_hand_is_a_warning_naming_the_manifest_and_the_domain() {
        let shop = ShopProject::new();
        let single = AppDomains::single();
        let (_edit, logs) = logged(|| add_to_app(shop.project(), &sync(&single)));
        let manifest = shop.path("apps/www/Cargo.toml");
        assert!(
            logs.contains("WARN")
                && logs.contains("no feature list under the name of each domain")
                && logs.contains(&format!("manifest={}", manifest.display()))
                && logs.contains("domains=domain"),
            "{logs}"
        );
    }

    /// `www`'s manifest with a `fundamental` that has no `features` list to ask.
    const NO_FUNDAMENTAL_LIST: &str = "[package]\nname = \"www\"\n\n[dependencies]\n\
        fundamental = { workspace = true }\n\
        domain_shop = { workspace = true, features = [\"server\"] }\n";

    /// A socket, which asks `fundamental` for `ws` and its domain for nothing, being added to
    /// `www`.
    fn socket(domains: &AppDomains) -> SurfaceAddition<'_> {
        SurfaceAddition {
            kind: Surface::Socket,
            ..sync(domains)
        }
    }

    #[test]
    fn a_fundamental_with_no_list_to_ask_leaves_the_manifest_as_it_was() {
        let shop = ShopProject::new();
        shop.put("apps/www/Cargo.toml", NO_FUNDAMENTAL_LIST);
        let domain = shop.project().app_domains("www");
        let edit = add_to_app(shop.project(), &socket(&domain)).expect("added");
        assert_eq!(edit, AppEdit::Added);
        assert_eq!(shop.read("apps/www/Cargo.toml"), NO_FUNDAMENTAL_LIST);
    }

    #[test]
    fn a_fundamental_with_no_list_to_ask_is_a_warning_naming_the_feature_and_the_list() {
        let shop = ShopProject::new();
        shop.put("apps/www/Cargo.toml", NO_FUNDAMENTAL_LIST);
        let domain = shop.project().app_domains("www");
        let (_edit, logs) = logged(|| add_to_app(shop.project(), &socket(&domain)));
        let manifest = shop.path("apps/www/Cargo.toml");
        assert!(
            logs.contains("WARN")
                && logs
                    .contains("no feature list to ask `fundamental` for the surface's feature in")
                && logs.contains(&format!("manifest={}", manifest.display()))
                && logs.contains("feature=\"ws\"")
                && logs.contains("web=false")
                && logs.contains("list=\"the `fundamental` dependency's `features`\""),
            "{logs}"
        );
    }

    #[test]
    fn a_manifest_that_does_not_name_the_domain_still_gets_the_surface_and_its_feature() {
        let shop = ShopProject::new();
        add_to_app(shop.project(), &sync(&AppDomains::single())).expect("added");
        let manifest = shop.read("apps/www/Cargo.toml");
        assert!(
            manifest.contains("features = [\"sync_server\", \"app\"]"),
            "{manifest}"
        );
    }

    #[test]
    fn a_feature_left_by_an_added_surface_is_still_to_enable_by_hand() {
        assert!(AppEdit::AddedWithoutDomainFeature.leaves_domain_feature(Surface::Sync));
    }

    #[test]
    fn a_surface_added_with_its_features_leaves_none_to_enable() {
        assert!(!AppEdit::Added.leaves_domain_feature(Surface::Sync));
    }

    #[test]
    fn a_sync_surface_left_to_add_by_hand_leaves_its_domain_feature_too() {
        assert!(AppEdit::LeftAlone.leaves_domain_feature(Surface::Sync));
    }

    #[test]
    fn a_worker_left_to_add_by_hand_leaves_its_domain_feature_too() {
        assert!(AppEdit::LeftAlone.leaves_domain_feature(Surface::Worker));
    }

    #[test]
    fn a_surface_that_serves_no_domain_code_leaves_no_domain_feature_when_added_by_hand() {
        assert!(!AppEdit::LeftAlone.leaves_domain_feature(Surface::Socket));
    }

    #[test]
    fn a_library_that_cannot_be_read_is_left_alone() {
        let shop = ShopProject::new();
        shop.remove("apps/www/src/lib.rs");
        let edit = add_to_app(shop.project(), &sync(&AppDomains::single()));
        assert_eq!(edit.expect("left alone"), AppEdit::LeftAlone);
    }

    #[test]
    fn a_library_that_cannot_be_read_is_a_warning() {
        let shop = ShopProject::new();
        shop.remove("apps/www/src/lib.rs");
        let single = AppDomains::single();
        let (_edit, logs) = logged(|| add_to_app(shop.project(), &sync(&single)));
        assert!(
            logs.contains("WARN") && logs.contains("app library unreadable"),
            "{logs}"
        );
    }

    #[test]
    fn a_library_with_no_app_is_left_alone() {
        let shop = ShopProject::new();
        shop.put("apps/www/src/lib.rs", "pub fn nothing() {}\n");
        let edit = add_to_app(shop.project(), &sync(&AppDomains::single()));
        assert_eq!(edit.expect("left alone"), AppEdit::LeftAlone);
    }

    #[test]
    fn a_library_with_no_app_is_a_warning() {
        let shop = ShopProject::new();
        shop.put("apps/www/src/lib.rs", "pub fn nothing() {}\n");
        let single = AppDomains::single();
        let (_edit, logs) = logged(|| add_to_app(shop.project(), &sync(&single)));
        assert!(
            logs.contains("WARN") && logs.contains("no `app()` built by"),
            "{logs}"
        );
    }

    #[test]
    fn an_unreadable_manifest_is_an_io_failure() {
        use fundamental::core::Error as _;

        let shop = ShopProject::new();
        shop.remove("apps/www/Cargo.toml");
        let error = add_to_app(shop.project(), &sync(&AppDomains::single()))
            .expect_err("no manifest to edit");
        assert!(matches!(error, CliError::FileIo { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_102");
    }

    #[test]
    fn an_unreadable_manifest_fails_before_the_library_is_written() {
        let shop = ShopProject::new();
        shop.remove("apps/www/Cargo.toml");
        let _error = add_to_app(shop.project(), &sync(&AppDomains::single()));
        assert_eq!(shop.read("apps/www/src/lib.rs"), ShopProject::LIB);
    }

    #[test]
    fn adding_to_the_library_is_a_span_naming_its_path_and_the_surface() {
        let shop = ShopProject::new();
        let single = AppDomains::single();
        let (_edit, logs) = logged(|| add_to_app(shop.project(), &sync(&single)));
        let lib = shop.path("apps/www/src/lib.rs");
        assert_span(
            &logs,
            "with_surface",
            &[("path", &lib.display().to_string()), ("kind", "\"sync\"")],
        );
    }

    /// The project's `fun.toml`, declaring `www` with the surface about to be added.
    fn manifest_of(shop: &ShopProject) -> Manifest {
        shop.put(
            "fun.toml",
            "[project]\nname = \"shop\"\n\n[apps.www.sync]\n",
        );
        Manifest::load(&shop.project().manifest_path()).expect("the manifest")
    }

    fn sync_args() -> AddSurfaceArgs {
        AddSurfaceArgs {
            app: "www".to_owned(),
            kind: Surface::Sync,
            tailwind: false,
            domain: None,
        }
    }

    #[test]
    fn adding_a_builder_line_is_a_span_naming_the_app_and_the_surface() {
        let shop = ShopProject::new();
        let manifest = manifest_of(&shop);
        let ctx = CommandContext::new(true);
        let (added, logs) =
            logged(|| add_builder_line(shop.project(), &manifest, &sync_args(), ctx.ui()));
        added.expect("added");
        assert_span(
            &logs,
            "add_builder_line",
            &[("app", "www"), ("kind", "\"sync\"")],
        );
    }

    #[test]
    fn adding_a_web_surface_is_a_span_naming_the_app_and_its_domains() {
        let shop = ShopProject::new();
        let manifest = manifest_of(&shop);
        let ctx = CommandContext::new(true);
        let args = AddSurfaceArgs {
            kind: Surface::Web,
            domain: Some(vec!["shop".to_owned()]),
            ..sync_args()
        };
        let domains = AppDomains::scaffolded_as(&["shop", "billing"]);
        let (added, logs) =
            logged(|| add_web(shop.project(), &manifest, &args, &domains, ctx.ui()));
        added.expect("added");
        assert_span(
            &logs,
            "add_web",
            &[("app", "www"), ("domains", "domain_shop, domain_billing")],
        );
    }

    fn web_args(domain: Option<&[&str]>) -> AddSurfaceArgs {
        AddSurfaceArgs {
            kind: Surface::Web,
            domain: domain.map(|names| names.iter().map(|name| (*name).to_owned()).collect()),
            ..sync_args()
        }
    }

    /// The way [`surface_route`] answers for `args` in an unattended, quiet run.
    fn route_of(shop: &ShopProject, args: &AddSurfaceArgs) -> CliResult<SurfaceRoute> {
        let prompts = ScaffoldPrompts::new(CommandContext::new(true));
        let resolver = PlanResolver::new(&prompts, false);
        let manifest = manifest_of(shop);
        surface_route(&resolver, args, shop.project(), &manifest, prompts.ui())
            .map(|(route, _)| route)
    }

    /// The arguments that add the surface `kind` to `www`, with no flag.
    fn args_of(kind: Surface) -> AddSurfaceArgs {
        AddSurfaceArgs {
            kind,
            ..sync_args()
        }
    }

    #[test]
    fn a_web_surface_stages_the_server_feature_a_domain_lacks() {
        let shop = ShopProject::beside_a_bare_billing();
        let prompts = ScaffoldPrompts::new(CommandContext::new(true));
        let resolver = PlanResolver::new(&prompts, false);
        let (_route, staged) = surface_route(
            &resolver,
            &web_args(Some(&["shop", "billing"])),
            shop.project(),
            &manifest_of(&shop),
            prompts.ui(),
        )
        .expect("billing gains the feature");
        let additions: Vec<_> = staged
            .provisions()
            .iter()
            .map(DomainProvision::additions)
            .collect();
        assert_eq!(
            additions,
            [
                &[][..],
                &[
                    DomainAddition::Dependency(DomainDependency::Fundamental),
                    DomainAddition::Feature(DomainCargoFeature::Server),
                ][..],
            ]
        );
    }

    #[test]
    fn a_web_surface_is_refused_when_a_domain_defines_the_server_feature_differently() {
        use fundamental::core::Error as _;

        let shop = ShopProject::beside_a_bare_billing();
        shop.put(
            "domain/billing/Cargo.toml",
            "[package]\nname = \"domain_billing\"\n[features]\nserver = []\n",
        );
        let error = route_of(&shop, &web_args(Some(&["shop", "billing"])))
            .expect_err("billing defines server without the framework");
        assert!(
            matches!(&error, CliError::DomainFeatureConflict { package, feature, .. }
                if package == "domain_billing" && feature == "server"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_091");
        assert_eq!(error.http_status_code(), 409);
    }

    #[test]
    fn a_web_surface_is_added_with_the_domains_the_flag_names() {
        let shop = ShopProject::beside_a_bare_billing();
        let route = route_of(&shop, &web_args(Some(&["shop"]))).expect("shop serves");
        let expected = shop.project().app_domains("www");
        assert!(
            matches!(&route, SurfaceRoute::Web(domains) if *domains == expected),
            "{route:?}"
        );
    }

    #[test]
    fn a_web_surface_among_several_domains_and_none_named_is_refused_unattended() {
        use fundamental::core::Error as _;

        let shop = ShopProject::beside_a_bare_billing();
        let error = route_of(&shop, &web_args(None)).expect_err("two and none named");
        assert!(
            matches!(&error, CliError::AmbiguousDomainCrate { crates } if crates == "billing, shop"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_053");
    }

    #[test]
    fn a_web_surface_is_refused_for_a_domain_the_workspace_does_not_declare() {
        use fundamental::core::Error as _;

        let shop = ShopProject::beside_an_undeclared_billing();
        let error = route_of(&shop, &web_args(Some(&["billing"])))
            .expect_err("billing has no name of its own");
        assert!(
            matches!(&error, CliError::UndeclaredDomain { package, .. } if package == "domain_billing"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_089");
    }

    #[test]
    fn a_native_surface_is_added_as_its_own_crate() {
        let shop = ShopProject::beside_a_bare_billing();
        let route = route_of(&shop, &args_of(Surface::Native)).expect("nothing to refuse");
        assert!(matches!(route, SurfaceRoute::Native(_)), "{route:?}");
    }

    #[test]
    fn a_native_surface_over_a_file_of_its_crate_is_refused_naming_it() {
        use fundamental::core::Error as _;

        let shop = ShopProject::new();
        shop.put("apps/www/native/Cargo.toml", "# mine\n");
        let error = route_of(&shop, &args_of(Surface::Native)).expect_err("a file is in the way");
        let in_the_way = shop.project().root().join("apps/www/native/Cargo.toml");
        assert!(
            matches!(&error, CliError::ScaffoldFilesExist { files } if *files == [in_the_way.clone()]),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_105");
        assert_eq!(error.http_status_code(), 409);
    }

    #[test]
    fn a_refused_native_surface_is_logged_in_a_span_naming_the_app_and_its_domains() {
        let shop = ShopProject::new();
        shop.put("apps/www/native/Cargo.toml", "# mine\n");
        let manifest = manifest_of(&shop);

        let (refused, logs) = logged(|| planned_native_crate(shop.project(), &manifest, "www"));

        refused.expect_err("a file is in the way");
        let refusal = logs
            .lines()
            .find(|line| line.contains("scaffold files already exist"))
            .unwrap_or_else(|| panic!("the refusal is logged: {logs}"));
        assert_span(
            refusal,
            "planned_native_crate",
            &[("app", "www"), ("domains", "domain_shop")],
        );
        assert!(refusal.contains("existing=1"), "{logs}");
    }

    #[test]
    fn writing_a_native_crate_is_a_span_naming_the_app() {
        let shop = ShopProject::new();
        let manifest = manifest_of(&shop);
        let files =
            planned_native_crate(shop.project(), &manifest, "www").expect("none in the way");

        let (written, logs) = logged(|| {
            write_native_tree(
                shop.project(),
                "www",
                &files,
                SqlxSqlitePatch::Leave,
                &Ui::new(true),
            )
        });

        written.expect("written");
        assert_span(&logs, "write_native_tree", &[("app", "www")]);
    }

    #[test]
    fn every_other_surface_is_added_as_a_builder_line() {
        let shop = ShopProject::beside_a_bare_billing();
        for kind in [
            Surface::Worker,
            Surface::Socket,
            Surface::Api,
            Surface::Sync,
        ] {
            let route = route_of(&shop, &args_of(kind)).expect("nothing to refuse");
            assert!(
                matches!(route, SurfaceRoute::BuilderLine),
                "{}: {route:?}",
                kind.as_str()
            );
        }
    }

    #[test]
    fn a_domain_flag_on_a_surface_other_than_web_is_a_warning_naming_the_surface() {
        let shop = ShopProject::beside_a_bare_billing();
        let args = AddSurfaceArgs {
            domain: Some(vec!["nope".to_owned()]),
            ..sync_args()
        };
        let (route, logs) = logged(|| route_of(&shop, &args));
        let route = route.expect("ignored, not refused");
        assert!(matches!(route, SurfaceRoute::BuilderLine), "{route:?}");
        assert!(
            logs.contains("WARN")
                && logs.contains("the web surface only; ignored")
                && logs.contains("kind=\"sync\""),
            "{logs}"
        );
    }

    #[test]
    fn a_surface_other_than_web_with_no_domain_flag_warns_of_nothing() {
        let shop = ShopProject::beside_a_bare_billing();
        let (_route, logs) = logged(|| route_of(&shop, &sync_args()));
        assert!(!logs.contains("WARN"), "{logs}");
    }

    #[test]
    fn the_note_for_an_ignored_domain_flag_names_the_surface() {
        assert_eq!(
            domain_flag_ignored_note(Surface::Sync),
            "`--domain` is ignored: it chooses the domains of the web surface only, and the sync surface uses the domains the app already depends on"
        );
    }

    #[test]
    fn the_web_hint_names_the_server_feature_of_the_one_domain() {
        assert_eq!(
            server_capability_comment(&AppDomains::scaffolded_as(&["shop"])),
            "# `domain_shop/server` is a domain crate's server capability (its `#[action]`"
        );
    }

    #[test]
    fn the_web_hint_names_the_server_feature_of_each_of_several_domains() {
        assert_eq!(
            server_capability_comment(&AppDomains::scaffolded_as(&["shared", "billing"])),
            "# `domain_shared/server` or `domain_billing/server` is a domain crate's server capability (its `#[action]`"
        );
    }

    #[test]
    fn the_mount_example_names_an_action_of_the_one_domain() {
        assert_eq!(
            mount_actions_example(&AppDomains::single()),
            "fundamental::mount_actions! { domain::CreateThing }"
        );
    }

    #[test]
    fn the_mount_example_names_an_action_of_each_of_several_domains() {
        assert_eq!(
            mount_actions_example(&AppDomains::scaffolded_as(&["shared", "billing"])),
            "fundamental::mount_actions! { domain_shared::CreateThing, domain_billing::CreateThing }"
        );
    }

    #[test]
    fn a_sync_surface_asks_each_of_the_apps_domains_for_its_slices() {
        let shop = ShopProject::beside_a_bare_billing();
        shop.put(
            "apps/www/Cargo.toml",
            "[package]\nname = \"www\"\n\n[dependencies]\n\
             fundamental = { workspace = true, features = [\"app\"] }\n\
             domain_shop = { workspace = true, features = [\"server\"] }\n\
             domain_billing = { workspace = true, features = [\"server\"] }\n",
        );
        let domains = shop.project().app_domains("www");
        add_to_app(shop.project(), &sync(&domains)).expect("added");
        let manifest = shop.read("apps/www/Cargo.toml");
        assert_eq!(
            manifest
                .matches("features = [\"sync-server\", \"server\"]")
                .count(),
            2,
            "{manifest}"
        );
    }

    #[test]
    fn adding_a_native_surface_is_a_span_naming_the_app() {
        let shop = ShopProject::new();
        let manifest = manifest_of(&shop);
        let ctx = CommandContext::new(true);
        let args = AddSurfaceArgs {
            kind: Surface::Native,
            ..sync_args()
        };
        let files =
            planned_native_crate(shop.project(), &manifest, "www").expect("none in the way");
        let (added, logs) = logged(|| add_native(shop.project(), &args, &files, ctx.ui()));
        added.expect("added");
        assert_span(&logs, "add_native", &[("app", "www")]);
    }

    #[test]
    fn a_web_surface_brings_its_islands_crate() {
        let root = workspace();
        let wrote =
            write_islands_crate(root.path(), "www", &AppDomains::single()).expect("written");
        assert_eq!(wrote.as_deref(), Some("apps/www/islands"));
        let toml = fs::read_to_string(root.path().join("apps/www/islands/Cargo.toml"))
            .expect("the manifest");
        assert!(toml.contains("name = \"www_islands\""), "{toml}");
        assert!(root.path().join("apps/www/islands/src/lib.rs").is_file());
    }

    #[test]
    fn the_native_surface_leaves_the_sqlx_sqlite_patch_and_says_why() {
        let (patch, logs) = logged(|| sqlx_sqlite_patch(Surface::Native));
        assert_eq!(patch, SqlxSqlitePatch::Leave);
        assert!(
            logs.contains("the surface brings no sqlx; the sqlx-sqlite patch is not checked"),
            "{logs}"
        );
        assert!(logs.contains("kind=\"native\""), "{logs}");
    }

    #[test]
    fn every_server_surface_ensures_the_sqlx_sqlite_patch() {
        for kind in [
            Surface::Worker,
            Surface::Socket,
            Surface::Api,
            Surface::Web,
            Surface::Sync,
        ] {
            assert_eq!(sqlx_sqlite_patch(kind), SqlxSqlitePatch::Ensure, "{kind:?}");
        }
    }

    #[test]
    fn an_islands_crate_already_there_is_left_alone() {
        let root = workspace();
        let islands = root.path().join("apps/www/islands");
        fs::create_dir_all(&islands).expect("the islands");
        fs::write(islands.join("Cargo.toml"), "# mine").expect("the developer's");
        let wrote = write_islands_crate(root.path(), "www", &AppDomains::single())
            .expect("nothing to write");
        assert_eq!(wrote, None);
        assert_eq!(
            fs::read_to_string(islands.join("Cargo.toml")).expect("kept"),
            "# mine"
        );
    }

    #[test]
    fn writing_the_islands_crate_is_a_span_naming_the_app_and_the_domain() {
        let root = workspace();
        let (_wrote, logs) =
            logged(|| write_islands_crate(root.path(), "www", &AppDomains::single()));
        assert_span(
            &logs,
            "write_islands_crate",
            &[("app", "\"www\""), ("domains", "domain")],
        );
    }

    #[test]
    fn a_project_with_no_name_falls_back_to_its_directorys() {
        let (name, _logs) = logged(|| fallback_project_name(Path::new("/work/acme")));
        assert_eq!(name, "acme");
    }

    #[test]
    fn the_directory_name_fallback_is_a_warning_naming_its_source() {
        let (_name, logs) = logged(|| fallback_project_name(Path::new("/work/acme")));
        assert!(
            logs.contains("WARN")
                && logs.contains("fallback=\"root directory name\"")
                && logs.contains("name=\"acme\""),
            "{logs}"
        );
    }

    #[test]
    fn a_root_with_no_directory_name_falls_back_to_the_default_name() {
        let (name, logs) = logged(|| fallback_project_name(Path::new("/")));
        assert_eq!(name, "app");
        assert!(logs.contains("fallback=\"default name\""), "{logs}");
    }
}
