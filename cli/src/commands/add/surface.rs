//! `fun add surface <kind>`: add a runtime surface to an existing app.

use std::fs;
use std::path::Path;

use tracing::{instrument, warn};

use super::app_lib;
use super::{AddSurfaceArgs, DomainFeature, SurfaceAddition};
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::helpers::{AppDomains, DomainCrate, Manifest, Project, write_file};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext, Surface};

const TAILWIND_CSS_COMMAND: &str = "tailwindcss -i styles/input.css -o dist/app.css";

/// Register the surface in `fun.toml` and add its builder line, handlers and feature to the app.
///
/// # Errors
/// A [`CliError`] if the project or app cannot be found, or the surface is already declared.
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

    // Matches the `fun new` defaults (worker ignores it).
    manifest.add_surface(&args.app, args.kind, args.kind.default_port())?;
    if tailwind {
        manifest.set_web_css_command(&args.app, TAILWIND_CSS_COMMAND)?;
    }
    manifest.save()?;

    let ui = prompts.ui();
    match args.kind {
        Surface::Native => add_native(&project, &manifest, &args, ui)?,
        Surface::Web => {
            let domains = resolver.app_domains(args.domain.as_deref(), &project)?;
            add_web(&project, &manifest, &args, &domains, ui)?;
            print_web_guidance(ui, &args.app, tailwind, &domains);
        }
        Surface::Worker | Surface::Socket | Surface::Api | Surface::Sync => {
            add_builder_line(&project, &manifest, &args, ui)?;
        }
    }
    ui.blank();
    Ok(())
}

/// The native surface: a sibling crate of all-new files, so it is generated outright.
#[instrument(skip_all, fields(app = %args.app))]
fn add_native(
    project: &Project,
    manifest: &Manifest,
    args: &AddSurfaceArgs,
    ui: &Ui,
) -> CliResult<()> {
    let domain = project.app_domain(&args.app);
    generate_native_tree(project, manifest, &args.app, domain)?;
    print_added(ui, args);
    print_native_guidance(ui, &args.app);
    Ok(())
}

/// The web surface: its islands crate; the caller prints the setup to wire by hand.
///
/// It alone asks which domains (`--domain`), so the other surfaces need no such flag.
#[instrument(skip_all, fields(app = %args.app, domains = %domains.packages()))]
fn add_web(
    project: &Project,
    manifest: &Manifest,
    args: &AddSurfaceArgs,
    domains: &AppDomains,
    ui: &Ui,
) -> CliResult<()> {
    domains.require(&["server"])?;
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
    let domain = project.app_domain(&args.app);
    let addition = SurfaceAddition {
        app: &args.app,
        kind: args.kind,
        web: manifest.has_surface(&args.app, Surface::Web),
        domain: &domain,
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
/// no list to ask the domain's feature in is a warning and [`AppEdit::AddedWithoutDomainFeature`].
///
/// # Errors
/// [`CliError::Io`] if the manifest cannot be read, or either file cannot be written.
#[instrument(
    skip_all,
    fields(
        app = addition.app,
        kind = addition.kind.as_str(),
        web = addition.web,
        domain = addition.domain.dependency_key()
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
                "the app manifest has no feature list under the domain's name; its `sync-server` feature is left to enable by hand"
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
#[instrument(skip_all, fields(app = app, domain = domain.dependency_key()))]
fn generate_native_tree(
    project: &Project,
    manifest: &Manifest,
    app: &str,
    domain: DomainCrate,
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
    let plan = ProjectPlan::new(
        &name,
        root.clone(),
        &[Surface::Native],
        AppDomains::one(domain),
    )
    .with_app(app);
    generate_native_crate(&plan, &root.join("apps").join(app).join("native"))?;
    let workspace = project.workspace_manifest_path();
    add_workspace_member(&workspace, &format!("apps/{app}/native"))?;
    add_workspace_member(&workspace, &format!("apps/{app}/native/hooks"))?;
    Ok(())
}

/// What is left for an added surface, or the exact line to add when the library has no `app()`.
///
/// The feature to enable by hand is named after `domain`, as the app's manifest names it.
///
/// # Errors
/// [`CliError::Internal`] for a surface that is not one builder line (web, native).
fn print_app_guidance(ui: &Ui, addition: &SurfaceAddition<'_>, edit: AppEdit) -> CliResult<()> {
    let SurfaceAddition {
        app, kind, domain, ..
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
        ui.note(format!(
            "enable `{}/sync-server` on the app's domain dependency",
            domain.dependency_key()
        ));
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
    ui.code(format!(
        "# `{}/server` is a domain crate's server capability (its `#[action]`",
        domains.first().dependency_key()
    ));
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
    ui.code(format!(
        "fundamental::mount_actions! {{ {}::actions::create_thing }}",
        domains.first().crate_name()
    ));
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

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::{ShopProject, logged};

    fn single() -> AppDomains {
        AppDomains::one(DomainCrate::single())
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

    /// The sync surface being added to `www`, which depends on `domain`.
    fn sync(domain: &DomainCrate) -> SurfaceAddition<'_> {
        SurfaceAddition {
            app: "www",
            kind: Surface::Sync,
            web: false,
            domain,
        }
    }

    #[test]
    fn a_sync_surface_is_added_with_every_feature_it_needs() {
        let shop = ShopProject::new();
        let domain = shop.project().app_domain("www");
        let edit = add_to_app(shop.project(), &sync(&domain)).expect("added");
        assert_eq!(edit, AppEdit::Added);
    }

    #[test]
    fn a_sync_surface_asks_the_apps_domain_for_its_slices() {
        let shop = ShopProject::new();
        let domain = shop.project().app_domain("www");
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
        let edit = add_to_app(shop.project(), &sync(&DomainCrate::single())).expect("added");
        assert_eq!(edit, AppEdit::AddedWithoutDomainFeature);
    }

    #[test]
    fn a_domain_feature_left_to_enable_by_hand_is_a_warning_naming_the_manifest_and_the_domain() {
        let shop = ShopProject::new();
        let single = DomainCrate::single();
        let (_edit, logs) = logged(|| add_to_app(shop.project(), &sync(&single)));
        let manifest = shop.path("apps/www/Cargo.toml");
        assert!(
            logs.contains("WARN")
                && logs.contains("no feature list under the domain's name")
                && logs.contains(&format!("manifest={}", manifest.display()))
                && logs.contains("domain=\"domain\""),
            "{logs}"
        );
    }

    #[test]
    fn a_manifest_that_does_not_name_the_domain_still_gets_the_surface_and_its_feature() {
        let shop = ShopProject::new();
        add_to_app(shop.project(), &sync(&DomainCrate::single())).expect("added");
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
        let edit = add_to_app(shop.project(), &sync(&DomainCrate::single()));
        assert_eq!(edit.expect("left alone"), AppEdit::LeftAlone);
    }

    #[test]
    fn a_library_that_cannot_be_read_is_a_warning() {
        let shop = ShopProject::new();
        shop.remove("apps/www/src/lib.rs");
        let single = DomainCrate::single();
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
        let edit = add_to_app(shop.project(), &sync(&DomainCrate::single()));
        assert_eq!(edit.expect("left alone"), AppEdit::LeftAlone);
    }

    #[test]
    fn a_library_with_no_app_is_a_warning() {
        let shop = ShopProject::new();
        shop.put("apps/www/src/lib.rs", "pub fn nothing() {}\n");
        let single = DomainCrate::single();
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
        let error = add_to_app(shop.project(), &sync(&DomainCrate::single()))
            .expect_err("no manifest to edit");
        assert!(matches!(error, CliError::Io { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_007");
    }

    #[test]
    fn an_unreadable_manifest_fails_before_the_library_is_written() {
        let shop = ShopProject::new();
        shop.remove("apps/www/Cargo.toml");
        let _error = add_to_app(shop.project(), &sync(&DomainCrate::single()));
        assert_eq!(shop.read("apps/www/src/lib.rs"), ShopProject::LIB);
    }

    #[test]
    fn adding_to_the_library_is_a_span_naming_its_path_and_the_surface() {
        let shop = ShopProject::new();
        let single = DomainCrate::single();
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
        let domains = AppDomains::from_crates([
            DomainCrate::scaffolded_as("shop"),
            DomainCrate::scaffolded_as("billing"),
        ])
        .expect("two domains");
        let (added, logs) =
            logged(|| add_web(shop.project(), &manifest, &args, &domains, ctx.ui()));
        added.expect("added");
        assert!(
            logs.contains("add_web{app=www domains=domain_shop, domain_billing}"),
            "{logs}"
        );
    }

    #[test]
    fn a_web_surface_is_refused_when_one_of_its_domains_lacks_the_server_feature() {
        use fundamental::core::Error as _;

        let shop = ShopProject::new();
        let manifest = manifest_of(&shop);
        let ctx = CommandContext::new(true);
        let args = AddSurfaceArgs {
            kind: Surface::Web,
            ..sync_args()
        };
        let domains = AppDomains::from_crates([
            DomainCrate::scaffolded_as("shop"),
            DomainCrate::unread("billing"),
        ])
        .expect("two domains");
        let error = add_web(shop.project(), &manifest, &args, &domains, ctx.ui())
            .expect_err("billing declares no server feature");
        assert!(
            matches!(&error, CliError::DomainFeatureMissing { package, .. } if package == "domain_billing"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_054");
        assert!(!shop.path("apps/www/islands").exists());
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
