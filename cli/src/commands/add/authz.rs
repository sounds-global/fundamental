//! `fun add authz`: wire authorization into an app, assembling its domains' namespaces.

use std::fs;
use std::path::Path;

use tracing::{debug, info, instrument};

use super::AddAuthzArgs;
use super::authz_module_source::authz_module_source;
use crate::helpers::{
    AppDomainFeatureEdit, CrateManifest, DomainCargoFeature, DomainCrate, ExistingFileRefusal,
    Manifest, Project, domain_namespaces, ensure_module_decl, refuse_existing_file, write_new_file,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext, Surface};

/// The app's module, as its library declares it.
const DECLARATION: &str = "pub mod authz;";

/// The `fundamental` feature the app's authorization module is built under.
const FUNDAMENTAL_AUTHZ: &str = "authz";

/// How `fun add authz` refuses an app that already has its module.
const REFUSAL: ExistingFileRefusal = ExistingFileRefusal::AuthzModule;

/// Create `apps/<app>/src/authz.rs`: the schema assembled from the namespaces the app's domains
/// declare in their `authz` modules, a `NativeEngine` builder and `HasAuthorizer`. The app
/// declares no namespace of its own. Its library declares the module, its `fundamental` asks for
/// `authz`, and its dependency on each domain that contributes a namespace asks for that
/// domain's `authz`; a web app does all three in its server build (`ssr`). Each edit made is
/// reported; one the app already has is left as it is.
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
    refuse_existing_file(&path, REFUSAL)?;
    let web = manifest.has_surface(app, Surface::Web);

    let contributing = contributing_domains(&project, app)?;
    let namespaces: Vec<String> = contributing
        .iter()
        .flat_map(|domain| domain.namespaces.iter().cloned())
        .collect();
    // Planned before anything is written, so an unreadable manifest leaves the app as it was.
    let cargo = AppManifestEdit::plan(&app_dir.join("Cargo.toml"), app, web, &contributing)?;

    write_new_file(&path, &authz_module_source(&namespaces), REFUSAL)?;
    let ui = ctx.ui();
    declare_module(&app_dir.join("src").join("lib.rs"), app, web, ui)?;
    cargo.apply(app, web, ui)?;

    info!(
        app,
        namespaces = namespaces.len(),
        "added authorization to the app"
    );
    print_success(ui, app, &namespaces);
    Ok(())
}

/// A domain of the app that declares at least one namespace, with the namespaces it declares.
struct ContributingDomain {
    domain: DomainCrate,
    /// Each namespace by its path as the app names it (`domain_acme::authz::Document`).
    namespaces: Vec<String>,
}

/// The domains of the app `app` that declare a namespace, in the order the app names its
/// domains.
///
/// # Errors
/// [`CliError::FileIo`] when a file of a domain's `authz` module cannot be read.
#[instrument(skip(project), fields(root = %project.root().display()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn contributing_domains(project: &Project, app: &str) -> CliResult<Vec<ContributingDomain>> {
    let mut contributing = Vec::new();
    for domain in project.app_domains(app).iter() {
        let namespaces = domain_namespaces(project.root(), domain)?;
        debug!(
            package = domain.package(),
            count = namespaces.len(),
            "read the namespaces of one of the app's domains"
        );
        if !namespaces.is_empty() {
            contributing.push(ContributingDomain {
                domain: domain.clone(),
                namespaces,
            });
        }
    }
    Ok(contributing)
}

/// The app manifest's staged edit: each contributing domain asked for `authz`, then
/// `fundamental` asked for `authz`, all on one text written once.
struct AppManifestEdit<'a> {
    asks: Vec<(&'a DomainCrate, AppDomainFeatureEdit)>,
    cargo: CrateManifest,
    /// Whether the text differs from the manifest as it was read.
    edited: bool,
    /// Whether `fundamental` was asked for `authz` by this edit, rather than already.
    fundamental_added: bool,
}

impl<'a> AppManifestEdit<'a> {
    /// The edit of the app `app`'s manifest at `cargo_path` asking each of `contributing` and
    /// `fundamental` for `authz`: in the server build (`ssr`) of a web app, on the dependency
    /// otherwise.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the manifest cannot be read, [`CliError::TomlSyntax`] when it
    /// is not valid TOML, or [`CliError::TomlParse`] when it cannot be edited, as when it has no
    /// `fundamental` dependency.
    #[instrument(skip(cargo_path, contributing), fields(path = %cargo_path.display()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn plan(
        cargo_path: &Path,
        app: &str,
        web: bool,
        contributing: &'a [ContributingDomain],
    ) -> CliResult<Self> {
        let text = fs::read_to_string(cargo_path).map_err(|e| CliError::file_io(cargo_path, e))?;
        let mut staged = text.clone();
        let mut asks = Vec::with_capacity(contributing.len());
        for ContributingDomain { domain, .. } in contributing {
            // Each ask is planned on the text the one before it staged, so none undoes another.
            let ask = AppDomainFeatureEdit::plan_in(
                app,
                cargo_path.to_path_buf(),
                &staged,
                web,
                domain,
                DomainCargoFeature::Authz,
            );
            if let Some(asked) = ask.staged() {
                staged = asked.to_owned();
            }
            asks.push((domain, ask));
        }
        let mut cargo = CrateManifest::parse(cargo_path, &staged)?;
        let fundamental_added = if web {
            cargo.ensure_crate_feature("ssr", &format!("fundamental/{FUNDAMENTAL_AUTHZ}"))?
        } else {
            cargo.ensure_fundamental_feature(FUNDAMENTAL_AUTHZ)?
        };
        let edited = fundamental_added || staged != text;
        debug!(
            app,
            web, fundamental_added, edited, "planned the app manifest's edit"
        );
        Ok(Self {
            asks,
            cargo,
            edited,
            fundamental_added,
        })
    }

    /// Writes the manifest when the edit changed it, and reports each ask it made.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the manifest cannot be written.
    #[instrument(skip(self, ui), fields(edited = self.edited), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn apply(&self, app: &str, web: bool, ui: &Ui) -> CliResult<()> {
        if self.edited {
            self.cargo.save()?;
        } else {
            debug!(
                app,
                "the app manifest already asks for everything; left as it is"
            );
        }
        for (domain, ask) in &self.asks {
            ask.report(domain, ui);
        }
        if self.fundamental_added {
            info!(app, web, "the app's fundamental now asks for authorization");
            ui.status(format!(
                "asked for `fundamental/{FUNDAMENTAL_AUTHZ}` in apps/{app}/Cargo.toml"
            ));
        } else {
            debug!(
                app,
                web, "the app's fundamental already asks for authorization; left as it is"
            );
        }
        Ok(())
    }
}

/// Declares the module in the app's library at `lib`, behind the server build of a web app;
/// reported when it is added.
///
/// # Errors
/// [`CliError::FileIo`] when the library cannot be read or written.
#[instrument(skip(lib, ui), fields(lib = %lib.display()), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
fn declare_module(lib: &Path, app: &str, web: bool, ui: &Ui) -> CliResult<()> {
    let added = ensure_module_decl(lib, web.then_some("ssr"), DECLARATION)?;
    debug!(
        app,
        web, added, "ensured the authz module in the app's library"
    );
    if added {
        ui.status(format!("declared `{DECLARATION}` in apps/{app}/src/lib.rs"));
    }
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
    ui.note(
        "guard a route with `authorize(…)`, naming a relation one of its namespaces declares (needs the `authz-server` feature)",
    );
    ui.blank();
}
