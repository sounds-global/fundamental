//! `fun generate model <NAME>`: scaffold a domain model and its empty migration pair, or for
//! TypeDB an entity or relation, registered in the schema its migrations are generated from.

use std::path::{Path, PathBuf};

use tracing::{debug, info, instrument};

use super::model_template::model_template;
use super::typedb_generate::generate_typedb_model;
use super::{Field, GenerateModelArgs, ModelName, Role, TypedbModel};
use crate::commands::migrate::migration_timestamp;
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::engine::Engine;
use crate::helpers::{
    CrateManifest, DomainContent, DomainCrate, DomainModule, DomainProvision, ExistingFileRefusal,
    FeatureListGrowth, Project, down_stub, ensure_module_decl, up_stub, write_file, write_new_file,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// The module a model is written into, in a domain crate or an app.
const MODELS: DomainModule = DomainModule::Models;

/// Where a generated model lives: a domain crate under `domain/`, or a single app.
enum ModelCrate {
    /// The domain crate `domain`, which lies at `dir`.
    Domain {
        dir: PathBuf,
        domain: DomainCrate,
    },
    App {
        dir: PathBuf,
    },
}

impl ModelCrate {
    fn src_dir(&self) -> PathBuf {
        self.dir().join("src")
    }

    fn dir(&self) -> &PathBuf {
        match self {
            ModelCrate::Domain { dir, .. } | ModelCrate::App { dir } => dir,
        }
    }

    fn entry_file(&self) -> PathBuf {
        match self {
            ModelCrate::Domain { .. } => self.src_dir().join("lib.rs"),
            ModelCrate::App { .. } => self.src_dir().join("main.rs"),
        }
    }

    /// `pub` for a domain crate's models, private for an app's.
    fn models_decl(&self) -> &'static str {
        match self {
            ModelCrate::Domain { .. } => "pub mod models;",
            ModelCrate::App { .. } => "mod models;",
        }
    }

    /// What the success line calls it: a domain crate by its package name, an app as `app crate`.
    fn label(&self) -> &str {
        match self {
            ModelCrate::Domain { domain, .. } => domain.package(),
            ModelCrate::App { .. } => "app crate",
        }
    }
}

/// Write the model, wire it into its crate, amend `Cargo.toml`, and write an empty migration pair.
///
/// # Errors
/// A [`CliError`] for an invalid name or field,
/// [`CliError::InvalidDatabase`] (`CLI_016`) for a `--db` that
/// names no backend, no project, what [`resolve_model_crate`] refuses, a model file that already
/// exists, or an unwritable file.
#[instrument(skip(args, ctx), fields(name = %args.name, db = %args.db, app = %args.app, domain = args.domain))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn run(args: GenerateModelArgs, ctx: CommandContext) -> CliResult<()> {
    let name = ModelName::parse(&args.name)?;
    let (fields, roles) = fields_and_roles(&args)?;
    let engine = Engine::parse_flag(&args.db)?;
    check_options(&engine, &fields, &roles)?;

    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    let model_crate = resolve_model_crate(
        &project,
        &PlanResolver::for_run_without_yes(&prompts),
        &args.app,
        args.domain.as_deref(),
    )?;

    if engine == Engine::TypeDb {
        let domain = typedb_domain(&model_crate)?;
        return generate_typedb_model(
            &project,
            prompts.ui(),
            &args.app,
            domain,
            (&name, &fields, &roles),
        );
    }

    let model_path = model_crate
        .src_dir()
        .join(MODELS.name())
        .join(format!("{}.rs", name.snake()));
    // Planned first, so nothing is written for a domain whose manifest cannot be read.
    let provision = models_provision(&project, &model_crate, &engine)?;
    write_new_file(
        &model_path,
        model_template(&name, &fields, &engine),
        ExistingFileRefusal::Generated,
    )?;
    if let Some(provision) = &provision {
        provision.apply(prompts.ui())?;
    }

    let models_mod = model_crate.src_dir().join(MODELS.name()).join("mod.rs");
    ensure_module_decl(&models_mod, None, &format!("pub mod {};", name.snake()))?;
    ensure_module_decl(&model_crate.entry_file(), None, model_crate.models_decl())?;

    if let ModelCrate::App { dir } = &model_crate {
        amend_app_cargo_toml(dir, &engine)?;
    }

    let (up_rel, down_rel, stem) =
        write_migration(&project, &args.app, &model_crate, &name, &engine)?;

    info!(
        model = name.type_name(),
        table = name.snake(),
        "generated model"
    );
    let model_rel = relative_to(project.root(), &model_path);
    print_success(
        prompts.ui(),
        &name,
        &model_crate,
        &model_rel,
        &up_rel,
        &down_rel,
        &stem,
    );
    Ok(())
}

/// The `--field`s and `--role`s of `args`, parsed in the order given.
///
/// # Errors
/// [`CliError::InvalidField`] or [`CliError::InvalidRole`] (`CLI_114`) for the first that does
/// not parse.
fn fields_and_roles(args: &GenerateModelArgs) -> CliResult<(Vec<Field>, Vec<Role>)> {
    let fields = args
        .fields
        .iter()
        .map(|spec| Field::parse(spec))
        .collect::<Result<Vec<_>, _>>()?;
    let roles = args
        .roles
        .iter()
        .map(|spec| Role::parse(spec))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((fields, roles))
}

/// Refuses what the model's backend cannot have: a role or a marked field for a table engine,
/// and for TypeDB what [`TypedbModel::check`] refuses.
///
/// # Errors
/// [`CliError::ModelOptionRefused`] (`CLI_113`), or what [`TypedbModel::check`] gives.
fn check_options(engine: &Engine, fields: &[Field], roles: &[Role]) -> CliResult<()> {
    if *engine == Engine::TypeDb {
        return TypedbModel::check(fields, roles);
    }
    let refused = |option: &str, what: &str| CliError::ModelOptionRefused {
        option: option.to_owned(),
        reason: format!(
            "{what}, and `--db {}` writes a table model; pass `--db typeql`",
            engine.dir_name()
        ),
    };
    if !roles.is_empty() {
        return Err(refused("--role", "only a TypeDB relation has roles"));
    }
    match fields.iter().find_map(Field::mark) {
        Some(mark) => Err(refused(
            mark.spelled(),
            "only a TypeDB model's field is marked",
        )),
        None => Ok(()),
    }
}

/// The domain crate a TypeDB model goes into.
///
/// # Errors
/// [`CliError::ModelOptionRefused`] (`CLI_113`) in a project with no `domain/` directory, whose
/// models go into an app: a TypeDB model is registered in a domain crate's schema.
fn typedb_domain(model_crate: &ModelCrate) -> CliResult<&DomainCrate> {
    match model_crate {
        ModelCrate::Domain { domain, .. } => Ok(domain),
        ModelCrate::App { .. } => Err(CliError::ModelOptionRefused {
            option: "--db typeql".to_owned(),
            reason: "a TypeDB model goes into a domain crate, and this project has no `domain/` directory; add one with `fun add domain <name>`".to_owned(),
        }),
    }
}

/// What a domain crate lacks to hold models stored with `engine`: the `models` module, its
/// dependencies, `uuid` and the engine's features, each reported when it is added; `None` for an
/// app, which gets its module and dependencies below.
///
/// # Errors
/// What [`DomainProvision::plan`] and [`DomainProvision::plan_storage`] refuse.
#[instrument(
    skip_all,
    fields(
        root = %project.root().display(),
        dir = %model_crate.dir().display(),
        engine = engine.feature(),
    )
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn models_provision(
    project: &Project,
    model_crate: &ModelCrate,
    engine: &Engine,
) -> CliResult<Option<DomainProvision>> {
    match model_crate {
        ModelCrate::Domain { domain, .. } => {
            let mut provision =
                DomainProvision::plan(project.root(), domain, &[DomainContent::Models], &[])?;
            provision.plan_storage(engine.feature())?;
            Ok(Some(provision))
        }
        ModelCrate::App { .. } => {
            debug!("the model goes into an app: its manifest is amended after the model");
            Ok(None)
        }
    }
}

/// Where the model goes: a domain crate when the project has a `domain/` directory or the run
/// names a domain, else the named app.
///
/// `--domain` is never dropped: in a project with no `domain/` it is refused instead of writing
/// the model into the app. The branch taken is logged with what chose it.
///
/// # Errors
/// What [`PlanResolver::domain_crate`] refuses: [`CliError::NoDomainCrate`]
/// (`CLI_052`) when `domain/` holds no crate, or when `--domain` is given and there is no
/// `domain/`; [`CliError::UnknownDomain`] (`CLI_087`) for a
/// `--domain` that names no domain; [`CliError::AmbiguousDomainCrate`]
/// (`CLI_053`) for several domains and none named in an unattended run;
/// [`CliError::PromptFailed`] when the select cannot run; and
/// [`CliError::FileIo`] or [`CliError::TomlSyntax`]
/// for a domain crate whose `Cargo.toml` cannot be read or is not valid TOML, and
/// [`CliError::TomlParse`] for one that names no package.
#[instrument(skip(project, resolver), fields(root = %project.root().display()))]
fn resolve_model_crate(
    project: &Project,
    resolver: &PlanResolver<'_>,
    app: &str,
    wanted: Option<&str>,
) -> CliResult<ModelCrate> {
    if goes_into_a_domain(project, wanted) {
        let domain = resolver.domain_crate(wanted, project)?;
        return Ok(ModelCrate::Domain {
            dir: domain.dir_under(project.root()),
            domain,
        });
    }
    Ok(app_model_crate(project, app))
}

/// Whether the model goes into a domain crate, logged with the two facts that decide it.
fn goes_into_a_domain(project: &Project, wanted: Option<&str>) -> bool {
    let has_domain_dir = project.domain_dir().is_dir();
    let into_domain = has_domain_dir || wanted.is_some();
    debug!(
        has_domain_dir,
        domain = wanted,
        into_domain,
        "decided whether the model goes into a domain crate"
    );
    into_domain
}

/// The app as the model's crate, logged as the branch taken.
fn app_model_crate(project: &Project, app: &str) -> ModelCrate {
    debug!(
        app,
        "no domain directory and no --domain: the model goes into the app"
    );
    ModelCrate::App {
        dir: project.app_dir(app),
    }
}

/// Add `uuid`, `serde` and the engine, as a feature of `fundamental`, to the app at `dir`, which
/// holds the model; a domain crate gets these through its [`DomainProvision`].
///
/// # Errors
/// A [`CliError`] if the `Cargo.toml` cannot be read, parsed, edited or written;
/// the dispatch in `Cli::run` logs it.
#[instrument(level = "debug", skip(engine), fields(dir = %dir.display(), ?engine))]
fn amend_app_cargo_toml(dir: &Path, engine: &Engine) -> CliResult<()> {
    let mut manifest = CrateManifest::load(&dir.join("Cargo.toml"))?;
    // `js` gives `uuid`'s `v4` randomness on `wasm32`, where the model also compiles.
    manifest.ensure_dependency("uuid", "1", &["v4", "js"])?;
    manifest.ensure_dependency("serde", "1", &["derive"])?;
    manifest.ensure_dependency_feature(
        "fundamental",
        engine.feature(),
        FeatureListGrowth::Appended,
    )?;
    manifest.save()
}

/// Write the empty migration pair; answers the directory, both relative paths and the stem.
///
/// # Errors
/// A [`CliError`] if either migration file cannot be written.
fn write_migration(
    project: &Project,
    app: &str,
    model_crate: &ModelCrate,
    name: &ModelName,
    engine: &Engine,
) -> CliResult<(String, String, String)> {
    let base = match model_crate {
        ModelCrate::App { .. } => project.app_dir(app),
        ModelCrate::Domain { dir, .. } => dir.clone(),
    };
    let engine_dir = base.join("migrations").join(engine.dir_name());

    let ext = engine.extension();
    let stem = format!("{}_create_{}", migration_timestamp(), name.snake());
    let up = engine_dir.join(format!("{stem}.up.{ext}"));
    let down = engine_dir.join(format!("{stem}.down.{ext}"));

    // A stub: a schema is not a struct, and DDL from the fields could not express sharding or indexes.
    write_file(&up, up_stub())?;
    write_file(&down, down_stub())?;

    let rel = |p: &PathBuf| relative_to(project.root(), p);
    Ok((rel(&up), rel(&down), stem))
}

fn relative_to(root: &std::path::Path, path: &std::path::Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

#[expect(clippy::too_many_arguments, reason = "readability baseline")]
fn print_success(
    ui: &Ui,
    name: &ModelName,
    model_crate: &ModelCrate,
    model_rel: &str,
    up_rel: &str,
    down_rel: &str,
    stem: &str,
) {
    ui.blank();
    ui.section(format!(
        "Generated model {} ({})",
        name.type_name(),
        model_crate.label()
    ));
    ui.detail(model_rel);
    ui.detail(up_rel);
    ui.detail(down_rel);
    ui.blank();
    ui.section("Next steps");
    ui.note(format!(
        "review the generated migration `{stem}` and its column types"
    ));
    ui.command("cargo build");
    ui.blank();
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::CliError;
    use crate::helpers::{DomainsProject, ShopProject, assert_span, logged};

    fn prompts() -> ScaffoldPrompts {
        ScaffoldPrompts::new(CommandContext::new(true))
    }

    #[test]
    fn a_model_goes_into_the_app_of_a_project_without_a_domain_directory() {
        let fixture = DomainsProject::new(&[]);
        let project = fixture.project();
        let model_crate =
            resolve_model_crate(project, &PlanResolver::new(&prompts(), false), "main", None)
                .unwrap();
        assert!(
            matches!(&model_crate, ModelCrate::App { dir } if *dir == fixture.path("apps/main"))
        );
    }

    #[test]
    fn a_domain_flag_is_refused_in_a_project_without_a_domain_directory() {
        use fundamental::core::Error as _;

        let fixture = DomainsProject::new(&[]);
        let refused = resolve_model_crate(
            fixture.project(),
            &PlanResolver::new(&prompts(), false),
            "main",
            Some("billing"),
        );
        let Err(error) = refused else {
            panic!("the model went into the app although --domain was given");
        };
        assert!(matches!(error, CliError::NoDomainCrate { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_052");
    }

    #[test]
    fn a_model_goes_into_the_projects_only_domain() {
        let shop = ShopProject::new();
        let model_crate = resolve_model_crate(
            shop.project(),
            &PlanResolver::new(&prompts(), false),
            "www",
            None,
        )
        .unwrap();
        assert!(
            matches!(&model_crate, ModelCrate::Domain { dir, .. } if *dir == shop.path("domain/shop"))
        );
    }

    #[test]
    fn the_branch_that_sends_a_model_into_the_app_is_logged_with_the_app() {
        let fixture = DomainsProject::new(&[]);
        let (_crate, logs) = logged(|| {
            resolve_model_crate(
                fixture.project(),
                &PlanResolver::new(&prompts(), false),
                "main",
                None,
            )
        });
        assert!(logs.contains("the model goes into the app"), "{logs}");
        assert!(logs.contains("app=\"main\""), "{logs}");
    }

    #[test]
    fn a_role_or_a_marked_field_is_refused_for_a_table_engine_naming_the_flag() {
        use fundamental::core::Error as _;
        let roles = [Role::parse("employee:Person").unwrap()];
        let err = check_options(&Engine::SqlDb, &[], &roles).unwrap_err();
        assert_eq!(err.error_code(), "CLI_113");
        assert_eq!(
            err.to_string(),
            "`--role` does not apply here: only a TypeDB relation has roles, and `--db sql` writes a table model; pass `--db typeql`"
        );
        let fields = [Field::parse("email:String@unique").unwrap()];
        let err = check_options(&Engine::CqlDb, &fields, &[]).unwrap_err();
        assert!(
            matches!(&err, CliError::ModelOptionRefused { option, .. } if option == "@unique"),
            "{err:?}"
        );
        check_options(&Engine::TypeDb, &fields, &[]).unwrap();
        check_options(
            &Engine::SqlDb,
            &[Field::parse("title:String").unwrap()],
            &[],
        )
        .unwrap();
    }

    #[test]
    fn a_typedb_model_is_refused_for_a_project_whose_models_go_into_an_app() {
        use fundamental::core::Error as _;
        let err = typedb_domain(&ModelCrate::App {
            dir: PathBuf::from("apps/main"),
        })
        .unwrap_err();
        assert_eq!(err.error_code(), "CLI_113");
        assert!(err.to_string().contains("fun add domain <name>"), "{err}");
    }

    #[test]
    fn feature_maps_backend_to_fundamental_feature() {
        assert_eq!(Engine::SqlDb.feature(), "sql");
        assert_eq!(Engine::CqlDb.feature(), "cql");
        assert_eq!(Engine::Other("duckdb".into()).feature(), "sql");
    }

    #[test]
    fn domain_crate_uses_a_pub_models_decl_and_lib_entry() {
        let mc = ModelCrate::Domain {
            dir: PathBuf::from("/x/domain"),
            domain: DomainCrate::single(),
        };
        assert_eq!(mc.models_decl(), "pub mod models;");
        assert!(mc.entry_file().ends_with("src/lib.rs"));
    }

    #[test]
    fn a_domain_crate_is_labelled_by_its_package() {
        let mc = ModelCrate::Domain {
            dir: PathBuf::from("/x/domain/acme"),
            domain: DomainCrate::scaffolded_as("acme"),
        };
        assert_eq!(mc.label(), "domain_acme");
    }

    #[test]
    fn an_app_crate_is_labelled_as_the_app_crate() {
        let mc = ModelCrate::App {
            dir: PathBuf::from("/x/apps/main"),
        };
        assert_eq!(mc.label(), "app crate");
    }

    #[test]
    fn app_crate_uses_a_private_models_decl_and_main_entry() {
        let mc = ModelCrate::App {
            dir: PathBuf::from("/x/apps/main"),
        };
        assert_eq!(mc.models_decl(), "mod models;");
        assert!(mc.entry_file().ends_with("src/main.rs"));
    }

    #[test]
    fn amending_the_apps_manifest_opens_a_debug_span_naming_its_dir_and_engine() {
        let tmp = TempDir::new().unwrap();
        fs::write(
            tmp.path().join("Cargo.toml"),
            "[package]\nname = \"main\"\n\n[dependencies]\nfundamental = { workspace = true }\n",
        )
        .unwrap();
        let (amended, logs) = logged(|| amend_app_cargo_toml(tmp.path(), &Engine::SqlDb));
        amended.unwrap();
        let opened = logs
            .lines()
            .find(|line| line.contains("amend_app_cargo_toml{"))
            .unwrap_or_else(|| panic!("no amend_app_cargo_toml span: {logs}"));
        assert!(opened.contains("DEBUG"), "{logs}");
        assert_span(
            opened,
            "amend_app_cargo_toml",
            &[
                ("dir", &tmp.path().display().to_string()),
                ("engine", "SqlDb"),
            ],
        );
    }

    #[test]
    fn an_app_manifest_that_cannot_be_read_is_left_to_the_command_to_log() {
        let tmp = TempDir::new().unwrap();
        let (amended, logs) = logged(|| amend_app_cargo_toml(tmp.path(), &Engine::SqlDb));
        assert!(
            matches!(amended, Err(CliError::FileIo { .. })),
            "{amended:?}"
        );
        assert!(!logs.contains("ERROR"), "{logs}");
        assert_span(
            &logs,
            "amend_app_cargo_toml",
            &[("dir", &tmp.path().display().to_string())],
        );
    }
}
