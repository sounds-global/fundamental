//! `fun add surface <kind>`: add a runtime surface to an existing app.

use std::fs;
use std::path::Path;

use tracing::{debug, instrument, warn};

use super::app_lib;
use super::{AddSurfaceArgs, DomainFeature, SurfaceAddition};
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::helpers::{AppDomains, Manifest, Project, write_file};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext, Surface};

const TAILWIND_CSS_COMMAND: &str = "tailwindcss -i styles/input.css -o dist/app.css";

/// Register the surface in `fun.toml` and add its builder line, handlers and feature to the app.
///
/// The domains of a web surface are resolved, and asked for their `server` feature, before
/// anything is written: a refusal leaves `fun.toml` and the app as they were.
///
/// # Errors
/// A [`CliError`] if the project or app cannot be found, the surface is already declared, a
/// prompt fails, or a file cannot be read or written. For the web surface also: a `--domain`
/// naming no domain ([`CliError::UnknownDomain`]), several domains and no `--domain` in an
/// unattended run ([`CliError::AmbiguousDomainCrate`]), a multi-select confirmed with none ticked
/// ([`CliError::NoDomainChosen`]), several domains of which the workspace does not declare one
/// ([`CliError::UndeclaredDomain`]), or a domain lacking its `server` feature
/// ([`CliError::DomainFeatureMissing`]).
#[instrument(skip(args, ctx), fields(app = %args.app, kind = args.kind.as_str()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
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
    let resolver = PlanResolver::new(&prompts, console::user_attended());
    let tailwind = resolver.tailwind(args.tailwind, &[args.kind])?;
    let web_domains = web_domains(&resolver, &args, &project)?;

    // Matches the `fun new` defaults (worker ignores it).
    manifest.add_surface(&args.app, args.kind, args.kind.default_port())?;
    if tailwind {
        manifest.set_web_css_command(&args.app, TAILWIND_CSS_COMMAND)?;
    }
    manifest.save()?;

    let ui = prompts.ui();
    match web_domains {
        Some(domains) => {
            add_web(&project, &manifest, &args, &domains, ui)?;
            print_web_guidance(ui, &args.app, tailwind, &domains);
        }
        None if args.kind == Surface::Native => add_native(&project, &manifest, &args, ui)?,
        None => add_builder_line(&project, &manifest, &args, ui)?,
    }
    ui.blank();
    Ok(())
}

/// The domains a web surface depends on, each with the `server` feature it needs: resolved and
/// checked here, before `fun.toml` or any file is written. `None` for every other surface, which
/// reads the app's domains from its manifest; a `--domain` given to one is logged as ignored.
///
/// # Errors
/// What [`PlanResolver::app_domains`] refuses, and [`CliError::DomainFeatureMissing`] for a
/// domain that declares no `server` feature.
#[instrument(skip_all, fields(app = %args.app, kind = args.kind.as_str(), domains = ?args.domain))]
fn web_domains(
    resolver: &PlanResolver<'_>,
    args: &AddSurfaceArgs,
    project: &Project,
) -> CliResult<Option<AppDomains>> {
    if args.kind != Surface::Web {
        log_no_web_domains(args.domain.is_some());
        return Ok(None);
    }
    let domains = resolver.app_domains(args.domain.as_deref(), project)?;
    domains.require(&["server"])?;
    Ok(Some(domains))
}

/// Logs that a surface other than web resolves no domains, and a `--domain` it was `flagged`
/// with as ignored.
fn log_no_web_domains(flagged: bool) {
    debug!(
        flagged,
        "not the web surface: the app's domains are read from its manifest"
    );
    if flagged {
        warn_domain_flag_ignored();
    }
}

/// Warns that `--domain` was given to a surface that does not take it.
fn warn_domain_flag_ignored() {
    warn!("`--domain` chooses the domains of the web surface only; ignored for this one");
}

/// The native surface: a sibling crate of all-new files, so it is generated outright.
#[instrument(skip_all, fields(app = %args.app))]
fn add_native(
    project: &Project,
    manifest: &Manifest,
    args: &AddSurfaceArgs,
    ui: &Ui,
) -> CliResult<()> {
    let domains = project.app_domains(&args.app);
    generate_native_tree(project, manifest, &args.app, domains)?;
    print_added(ui, args);
    print_native_guidance(ui, &args.app);
    Ok(())
}

/// The web surface: its islands crate; the caller prints the setup to wire by hand.
///
/// It alone asks which domains (`--domain`), so the other surfaces need no such flag; the caller
/// has already checked that each of `domains` declares the `server` feature.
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
    if !app_crate_bundle && write_islands_crate(project.root(), &args.app, domains)? {
        ui.status(format!(
            "wrote apps/{}/islands: the browser bundle is built from it; keep each `#[island]` in a crate it uses, never in pages/",
            args.app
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
            Self::LeftAlone => kind == Surface::Sync,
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
/// built by `fundamental::app!()`. Both files are read before either is written. A manifest with
/// no list to ask a domain's feature in is a warning and [`AppEdit::AddedWithoutDomainFeature`].
///
/// # Errors
/// [`CliError::Io`] if the manifest cannot be read, or either file cannot be written.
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
    let manifest = fs::read_to_string(&manifest_path).map_err(|e| CliError::Io {
        path: manifest_path.display().to_string(),
        reason: e.to_string(),
    })?;
    write_file(&lib_path, &added)?;
    let asked = app_lib::add_feature(&manifest, addition.kind, addition.web);
    let domain_feature =
        app_lib::add_domain_feature(asked.as_deref().unwrap_or(&manifest), addition);
    let (edited, edit) = settle_domain_feature(&manifest_path, asked, domain_feature);
    if let Some(manifest) = edited {
        write_file(&manifest_path, &manifest)?;
    }
    Ok(edit)
}

/// The manifest text to write, if any, and what the edit amounts to, given the manifest that
/// `asked` the surface's own feature and what became of the domain's.
///
/// A manifest with no list to ask the domain's feature in is a warning naming it.
fn settle_domain_feature(
    manifest_path: &Path,
    asked: Option<String>,
    domain_feature: DomainFeature,
) -> (Option<String>, AppEdit) {
    match domain_feature {
        DomainFeature::Added(with_domain) => (Some(with_domain), AppEdit::Added),
        DomainFeature::NotNeeded | DomainFeature::AlreadyAsked => (asked, AppEdit::Added),
        DomainFeature::NoListToEdit => {
            warn!(
                manifest = %manifest_path.display(),
                "the app manifest has no feature list under the name of each domain; their `sync-server` feature is left to enable by hand"
            );
            (asked, AppEdit::AddedWithoutDomainFeature)
        }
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

/// Write `apps/<app>/islands` and register it; one already there is left alone (`Ok(false)`).
///
/// # Errors
/// [`CliError::Io`] if a file or the workspace manifest cannot be read, parsed or written.
#[instrument(skip(domains), fields(root = %root.display(), domains = %domains.packages()))]
fn write_islands_crate(root: &Path, app: &str, domains: &AppDomains) -> CliResult<bool> {
    use crate::commands::new::{islands_cargo_toml, islands_lib_rs};
    use crate::helpers::{add_workspace_member, sanitize_crate_name};

    let islands = root.join("apps").join(app).join("islands");
    if islands.join("Cargo.toml").exists() {
        return Ok(false);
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
    add_workspace_member(&root.join("Cargo.toml"), &format!("apps/{app}/islands"))?;
    Ok(true)
}

/// Generate `apps/<app>/native` and register it and its hooks crate in the workspace.
///
/// # Errors
/// [`CliError::Io`] if a file or the workspace manifest cannot be read, parsed or written.
#[instrument(skip_all, fields(app = app, domains = %domains.packages()))]
fn generate_native_tree(
    project: &Project,
    manifest: &Manifest,
    app: &str,
    domains: AppDomains,
) -> CliResult<()> {
    use crate::commands::new::generate_native_crate;
    use crate::commands::scaffold::ProjectPlan;
    use crate::helpers::add_workspace_member;

    let root = project.root().to_path_buf();
    let name = manifest.project_name().unwrap_or_else(|| {
        root.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "app".to_owned())
    });
    let plan = ProjectPlan::new(&name, root.clone(), &[Surface::Native], domains).with_app(app);
    generate_native_crate(&plan, &root.join("apps").join(app).join("native"))?;
    let workspace = project.workspace_manifest_path();
    add_workspace_member(&workspace, &format!("apps/{app}/native"))?;
    add_workspace_member(&workspace, &format!("apps/{app}/native/hooks"))?;
    Ok(())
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
    if edit.leaves_domain_feature(kind) {
        for domain in domains.iter() {
            ui.note(format!(
                "enable `{}/sync-server` on the app's domain dependency",
                domain.dependency_key()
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
fn mount_actions_example(domains: &AppDomains) -> String {
    let actions: Vec<String> = domains
        .iter()
        .map(|domain| format!("{}::actions::create_thing", domain.crate_name()))
        .collect();
    format!("fundamental::mount_actions! {{ {} }}", actions.join(", "))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::{ShopProject, logged};

    fn single() -> AppDomains {
        AppDomains::single()
    }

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
        let edit = add_to_app(shop.project(), &sync(&single())).expect("added");
        assert_eq!(edit, AppEdit::AddedWithoutDomainFeature);
    }

    #[test]
    fn a_domain_feature_left_to_enable_by_hand_is_a_warning_naming_the_manifest_and_the_domain() {
        let shop = ShopProject::new();
        let single = single();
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

    #[test]
    fn a_manifest_that_does_not_name_the_domain_still_gets_the_surface_and_its_feature() {
        let shop = ShopProject::new();
        add_to_app(shop.project(), &sync(&single())).expect("added");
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
    fn a_surface_that_serves_no_slices_leaves_no_domain_feature_when_added_by_hand() {
        assert!(!AppEdit::LeftAlone.leaves_domain_feature(Surface::Worker));
    }

    #[test]
    fn a_library_that_cannot_be_read_is_left_alone() {
        let shop = ShopProject::new();
        shop.remove("apps/www/src/lib.rs");
        let edit = add_to_app(shop.project(), &sync(&single()));
        assert_eq!(edit.expect("left alone"), AppEdit::LeftAlone);
    }

    #[test]
    fn a_library_that_cannot_be_read_is_a_warning() {
        let shop = ShopProject::new();
        shop.remove("apps/www/src/lib.rs");
        let single = single();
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
        let edit = add_to_app(shop.project(), &sync(&single()));
        assert_eq!(edit.expect("left alone"), AppEdit::LeftAlone);
    }

    #[test]
    fn a_library_with_no_app_is_a_warning() {
        let shop = ShopProject::new();
        shop.put("apps/www/src/lib.rs", "pub fn nothing() {}\n");
        let single = single();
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
        let error = add_to_app(shop.project(), &sync(&single())).expect_err("no manifest to edit");
        assert!(matches!(error, CliError::Io { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_007");
    }

    #[test]
    fn an_unreadable_manifest_fails_before_the_library_is_written() {
        let shop = ShopProject::new();
        shop.remove("apps/www/Cargo.toml");
        let _error = add_to_app(shop.project(), &sync(&single()));
        assert_eq!(shop.read("apps/www/src/lib.rs"), ShopProject::LIB);
    }

    #[test]
    fn adding_to_the_library_is_a_span_naming_its_path_and_the_surface() {
        let shop = ShopProject::new();
        let single = single();
        let (_edit, logs) = logged(|| add_to_app(shop.project(), &sync(&single)));
        let lib = shop.path("apps/www/src/lib.rs");
        assert!(
            logs.contains(&format!(
                "with_surface{{path={} kind=\"sync\"",
                lib.display()
            )),
            "{logs}"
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
        assert!(
            logs.contains("add_builder_line{app=www kind=\"sync\"}"),
            "{logs}"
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
        assert!(
            logs.contains("add_web{app=www domains=domain_shop, domain_billing}"),
            "{logs}"
        );
    }

    /// `shop` and `billing`, both declared by the workspace; `billing` declares no feature.
    fn shop_beside_a_bare_billing() -> ShopProject {
        let shop = ShopProject::new();
        shop.put(
            "domain/billing/Cargo.toml",
            "[package]\nname = \"domain_billing\"\n",
        );
        shop.put(
            "Cargo.toml",
            "[workspace.dependencies]\ndomain_shop = { path = \"domain/shop\" }\n\
             domain_billing = { path = \"domain/billing\" }\n",
        );
        shop
    }

    fn web_args(domain: Option<&[&str]>) -> AddSurfaceArgs {
        AddSurfaceArgs {
            kind: Surface::Web,
            domain: domain.map(|names| names.iter().map(|name| (*name).to_owned()).collect()),
            ..sync_args()
        }
    }

    /// What [`web_domains`] answers for `args` in an unattended run.
    fn web_domains_of(shop: &ShopProject, args: &AddSurfaceArgs) -> CliResult<Option<AppDomains>> {
        let prompts = ScaffoldPrompts::new(CommandContext::new(true));
        let resolver = PlanResolver::new(&prompts, false);
        web_domains(&resolver, args, shop.project())
    }

    #[test]
    fn a_web_surface_is_refused_when_one_of_its_domains_lacks_the_server_feature() {
        use fundamental::core::Error as _;

        let shop = shop_beside_a_bare_billing();
        let error = web_domains_of(&shop, &web_args(Some(&["shop", "billing"])))
            .expect_err("billing declares no server feature");
        assert!(
            matches!(&error, CliError::DomainFeatureMissing { package, .. } if package == "domain_billing"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_054");
    }

    #[test]
    fn the_domains_of_a_web_surface_are_those_the_flag_names() {
        let shop = shop_beside_a_bare_billing();
        let domains = web_domains_of(&shop, &web_args(Some(&["shop"])))
            .expect("shop serves")
            .expect("a web surface has domains");
        assert_eq!(domains.packages(), "domain_shop");
    }

    #[test]
    fn a_web_surface_among_several_domains_and_none_named_is_refused_unattended() {
        use fundamental::core::Error as _;

        let shop = shop_beside_a_bare_billing();
        let error = web_domains_of(&shop, &web_args(None)).expect_err("two and none named");
        assert!(
            matches!(&error, CliError::AmbiguousDomainCrate { crates } if crates == "billing, shop"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_053");
    }

    #[test]
    fn a_surface_other_than_web_resolves_no_domains() {
        let shop = shop_beside_a_bare_billing();
        let domains = web_domains_of(&shop, &sync_args()).expect("nothing to refuse");
        assert_eq!(domains, None);
    }

    #[test]
    fn a_domain_flag_on_a_surface_other_than_web_is_a_warning() {
        let shop = shop_beside_a_bare_billing();
        let args = AddSurfaceArgs {
            domain: Some(vec!["nope".to_owned()]),
            ..sync_args()
        };
        let (domains, logs) = logged(|| web_domains_of(&shop, &args));
        assert_eq!(domains.expect("ignored, not refused"), None);
        assert!(
            logs.contains("WARN") && logs.contains("the web surface only; ignored"),
            "{logs}"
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
            mount_actions_example(&single()),
            "fundamental::mount_actions! { domain::actions::create_thing }"
        );
    }

    #[test]
    fn the_mount_example_names_an_action_of_each_of_several_domains() {
        assert_eq!(
            mount_actions_example(&AppDomains::scaffolded_as(&["shared", "billing"])),
            "fundamental::mount_actions! { domain_shared::actions::create_thing, domain_billing::actions::create_thing }"
        );
    }

    #[test]
    fn a_sync_surface_asks_each_of_the_apps_domains_for_its_slices() {
        let shop = shop_beside_a_bare_billing();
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
        let (added, logs) = logged(|| add_native(shop.project(), &manifest, &args, ctx.ui()));
        added.expect("added");
        assert!(logs.contains("add_native{app=www}"), "{logs}");
    }

    #[test]
    fn a_web_surface_brings_its_islands_crate() {
        let root = workspace();
        let wrote = write_islands_crate(root.path(), "www", &single()).expect("written");
        assert!(wrote);
        let toml = fs::read_to_string(root.path().join("apps/www/islands/Cargo.toml"))
            .expect("the manifest");
        assert!(toml.contains("name = \"www_islands\""), "{toml}");
        assert!(root.path().join("apps/www/islands/src/lib.rs").is_file());
        let members = fs::read_to_string(root.path().join("Cargo.toml")).expect("the workspace");
        assert!(members.contains("\"apps/www/islands\""), "{members}");
    }

    #[test]
    fn an_islands_crate_already_there_is_left_alone() {
        let root = workspace();
        let islands = root.path().join("apps/www/islands");
        fs::create_dir_all(&islands).expect("the islands");
        fs::write(islands.join("Cargo.toml"), "# mine").expect("the developer's");
        let wrote = write_islands_crate(root.path(), "www", &single()).expect("nothing to write");
        assert!(!wrote);
        assert_eq!(
            fs::read_to_string(islands.join("Cargo.toml")).expect("kept"),
            "# mine"
        );
    }

    #[test]
    fn writing_the_islands_crate_is_a_span_naming_the_app_and_the_domain() {
        let root = workspace();
        let (_wrote, logs) = logged(|| write_islands_crate(root.path(), "www", &single()));
        assert!(
            logs.contains("app=\"www\"") && logs.contains("domains=domain"),
            "{logs}"
        );
    }
}
