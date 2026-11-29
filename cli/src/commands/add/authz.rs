//! `fun add authz`: wire authorization into an app, assembling its domains' namespaces.

use std::path::Path;

use tracing::{debug, info, instrument};

use super::AddAuthzArgs;
use super::authz_module_source::authz_module_source;
use crate::helpers::{
    AppDomainFeatureEdit, CrateManifest, DomainCargoFeature, DomainCrate, Manifest, Project,
    domain_namespaces, ensure_gated_module_decl, ensure_module_decl, write_file,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext, Surface};

/// The app's module, as its library declares it.
const DECLARATION: &str = "pub mod authz;";

/// The `fundamental` feature the app's authorization module is built under.
const FUNDAMENTAL_AUTHZ: &str = "authz";

/// Create `apps/<app>/src/authz.rs`: the schema assembled from the namespaces the app's domains
/// declare in their `authz` modules, a `NativeEngine` builder and `HasAuthorizer`. The app
/// declares no namespace of its own. Its library declares the module, its `fundamental` asks for
/// `authz`, and its dependency on each domain that contributes a namespace asks for that
/// domain's `authz`; a web app does all three in its server build (`ssr`). Each edit is reported.
///
/// # Errors
/// A [`CliError`] for no project, an app `fun.toml` does not declare (`CLI_009`), an app that
/// already has `src/authz.rs` (`CLI_097`), a domain or app file that cannot be read, an app
/// manifest with no `fundamental` dependency, or an unwritable file. Each is refused before
/// anything is written.
#[instrument(skip(ctx), fields(app = %args.app), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn run(args: AddAuthzArgs, ctx: CommandContext) -> CliResult<()> {
    let app = args.app.as_str();
    let project = Project::discover()?;
    let manifest = Manifest::load(&project.manifest_path())?;
    if !manifest.has_app(app) {
        return Err(CliError::AppNotFound {
            app: app.to_owned(),
        });
    }
    let app_dir = project.app_dir(app);
    let path = app_dir.join("src").join("authz.rs");
    refuse_existing(&path)?;
    let web = manifest.has_surface(app, Surface::Web);

    let (namespaces, contributing) = app_namespaces(&project, app)?;
    // Planned before anything is written, so an unreadable manifest leaves the app as it was.
    let mut asks = Vec::with_capacity(contributing.len());
    for domain in &contributing {
        let planned = AppDomainFeatureEdit::plan(
            &project,
            domain,
            [app].into_iter(),
            DomainCargoFeature::Authz,
        )?;
        asks.extend(planned.into_iter().map(|ask| (domain, ask)));
    }
    let cargo_path = app_dir.join("Cargo.toml");
    // Read once here so an unreadable manifest is refused first; edited once the domain
    // features, which rewrite its text, are asked for.
    CrateManifest::load(&cargo_path)?;

    write_file(&path, &authz_module_source(&namespaces))?;
    let ui = ctx.ui();
    declare_module(&app_dir.join("src").join("lib.rs"), app, web, ui)?;
    for (domain, ask) in &asks {
        ask.apply(domain, ui)?;
    }
    ask_fundamental_authz(&cargo_path, app, web, ui)?;

    info!(
        app,
        namespaces = namespaces.len(),
        "added authorization to the app"
    );
    print_success(ui, app, &namespaces);
    Ok(())
}

/// The namespaces the domains of the app `app` declare, in the order the app names its
/// domains, with the domains that declare at least one.
///
/// # Errors
/// [`CliError::Io`] when a file of a domain's `authz` module cannot be read.
fn app_namespaces(project: &Project, app: &str) -> CliResult<(Vec<String>, Vec<DomainCrate>)> {
    let mut namespaces = Vec::new();
    let mut contributing = Vec::new();
    for domain in project.app_domains(app).iter() {
        let declared = domain_namespaces(project.root(), domain)?;
        debug!(
            package = domain.package(),
            count = declared.len(),
            "read the namespaces of one of the app's domains"
        );
        if !declared.is_empty() {
            contributing.push(domain.clone());
        }
        namespaces.extend(declared);
    }
    Ok((namespaces, contributing))
}

/// Makes the app's manifest at `cargo_path` ask `fundamental` for `authz`: in the server build
/// (`ssr`) of a web app, on its `fundamental` dependency otherwise; reported.
///
/// # Errors
/// [`CliError::Io`] or [`CliError::TomlParse`] when the manifest cannot be read, edited or
/// written, as when it has no `fundamental` dependency.
#[instrument(skip(cargo_path, ui), fields(path = %cargo_path.display()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn ask_fundamental_authz(cargo_path: &Path, app: &str, web: bool, ui: &Ui) -> CliResult<()> {
    let mut cargo = CrateManifest::load(cargo_path)?;
    if web {
        cargo.ensure_crate_feature("ssr", &format!("fundamental/{FUNDAMENTAL_AUTHZ}"))?;
    } else {
        cargo.ensure_fundamental_feature(FUNDAMENTAL_AUTHZ)?;
    }
    cargo.save()?;
    info!(app, web, "the app's fundamental now asks for authorization");
    ui.status(format!(
        "asked for `fundamental/{FUNDAMENTAL_AUTHZ}` in apps/{app}/Cargo.toml"
    ));
    Ok(())
}

/// Refuses `path` when it exists: `fun add authz` never overwrites the app's module.
///
/// # Errors
/// [`CliError::AuthzModuleExists`] when it exists, or [`CliError::Io`] when that cannot be told.
fn refuse_existing(path: &Path) -> CliResult<()> {
    let shown = path.display().to_string();
    match path.try_exists() {
        Ok(false) => Ok(()),
        Ok(true) => Err(CliError::AuthzModuleExists { path: shown }),
        Err(e) => Err(CliError::Io {
            path: shown,
            reason: e.to_string(),
        }),
    }
}

/// Declares the module in the app's library at `lib`, behind the server build of a web app.
///
/// # Errors
/// [`CliError::Io`] when the library cannot be read or written.
#[instrument(skip(lib, ui), fields(lib = %lib.display()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn declare_module(lib: &Path, app: &str, web: bool, ui: &Ui) -> CliResult<()> {
    if web {
        ensure_gated_module_decl(lib, "ssr", DECLARATION)?;
    } else {
        ensure_module_decl(lib, DECLARATION)?;
    }
    debug!(app, web, "declared the authz module in the app's library");
    ui.status(format!("declared `{DECLARATION}` in apps/{app}/src/lib.rs"));
    Ok(())
}

/// The summary: the file, the namespaces it assembles, and what is left to the developer.
fn print_success(ui: &Ui, app: &str, namespaces: &[String]) {
    ui.blank();
    ui.section(format!("Created authorization module for {app}"));
    ui.detail(format!("apps/{app}/src/authz.rs"));
    if namespaces.is_empty() {
        ui.note("its schema assembles no namespace yet");
    }
    for namespace in namespaces {
        ui.detail(format!("assembles {namespace}"));
    }
    ui.blank();
    ui.section("Next steps");
    ui.note("declare a namespace in a domain, added to this schema:");
    ui.command(format!("fun generate namespace document --app {app}"));
    ui.note("enable a database backend (sql / cql / offline) for the tuple store");
    ui.note("add an `[authz]` section to fun.toml to tune the engine");
    ui.note("guard a route with `authorize(Document::Viewer)` (needs the `authz-server` feature)");
    ui.blank();
}
