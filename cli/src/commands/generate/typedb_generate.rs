//! [`generate_typedb_model`]: what `fun generate model --db typeql` writes into a domain crate.

use std::path::{Path, PathBuf};

use tracing::{debug, info, instrument};

use super::{Field, ModelName, Player, Role, TypedbModel};
use crate::CliResult;
use crate::helpers::{
    CrateManifest, DomainContent, DomainCrate, DomainModule, DomainProvision, ExistingFileRefusal,
    Project, WorkspaceManifest, ensure_module_decl, read_if_present, write_file, write_new_file,
};
use crate::typedb::{ModelKind, ModelRegistry, SchemaRegistries, TypedbApp};
use crate::ui::Ui;

/// Writes the entity or relation `name` into `domain`: the model, its registration in the
/// crate's `models/typedb.rs`, the role each player now plays, and a test that stores it in an
/// in-process database; then lists the crate's registry in the schema of the app `app`, when
/// that app is wired for TypeDB.
///
/// Everything that can be refused is, before the first file is written: a player that is no
/// entity of the crate, a registry `fun` no longer recognises, a model file already there.
///
/// # Errors
/// [`CliError::UnknownPlayer`](crate::CliError::UnknownPlayer) (`CLI_115`),
/// [`CliError::RegistryShape`](crate::CliError::RegistryShape) (`CLI_116`), what
/// [`DomainProvision`] refuses of the crate's manifest, a model file that already exists, or a
/// file that cannot be read or written.
#[instrument(skip_all, fields(model = name.type_name(), package = domain.package(), app))]
pub(super) fn generate_typedb_model(
    project: &Project,
    ui: &Ui,
    app: &str,
    domain: &DomainCrate,
    (name, fields, roles): (&ModelName, &[Field], &[Role]),
) -> CliResult<()> {
    let dir = domain.dir_under(project.root());
    let models = dir.join("src").join(DomainModule::Models.name());

    let mut players = read_players(&models, roles)?;
    let (source, test) = play_roles(&mut players, (name, fields, roles), domain.package())?;
    let kind = TypedbModel::kind_of(roles);
    let registry_path = models.join(format!("{}.rs", ModelRegistry::MODULE));
    let registry = registry_with(&registry_path, kind, name)?;
    let app_schema = app_schema(project, app, domain)?;
    let mut provision =
        DomainProvision::plan(project.root(), domain, &[DomainContent::Models], &[])?;
    provision.plan_storage(ModelRegistry::FEATURE)?;

    let model_path = models.join(format!("{}.rs", name.snake()));
    write_new_file(&model_path, source, ExistingFileRefusal::Generated)?;
    provision.apply(ui)?;
    declare(&models.join("mod.rs"), name)?;
    write_file(&registry_path, registry.text())?;
    players
        .iter()
        .try_for_each(|player| write_file(player.path(), player.source()))?;
    let test_path = dir.join("tests").join(format!("{}.rs", name.snake()));
    let test_path = write_test(project, &dir, test_path, &test)?;
    let schema_path = write_schema(app_schema)?;

    let mut written = vec![model_path, registry_path];
    written.extend(players.iter().map(|player| player.path().to_path_buf()));
    written.extend(test_path);
    written.extend(schema_path);
    let written: Vec<PathBuf> = written
        .iter()
        .map(|path| {
            path.strip_prefix(project.root())
                .unwrap_or(path)
                .to_path_buf()
        })
        .collect();
    let unwired = (!TypedbApp::module_path(&project.app_dir(app)).is_file()).then_some(app);
    print_success(ui, domain, (name, kind.method()), &written, unwired);
    Ok(())
}

/// Renders the model and its test for the crate `package`, and makes each of `players` play
/// the roles the model gives it; the model's source, then its test's.
fn play_roles(
    players: &mut [Player],
    (name, fields, roles): (&ModelName, &[Field], &[Role]),
    package: &str,
) -> CliResult<(String, String)> {
    let chosen: Vec<(&Role, &Player)> = roles
        .iter()
        .filter_map(|role| Some((role, player_of(players, role)?)))
        .collect();
    let model = TypedbModel::new(name, fields, chosen);
    let rendered = (model.source(), model.test_source(package));
    let role_paths: Vec<(&Role, String)> = roles
        .iter()
        .map(|role| (role, model.role_path(role)))
        .collect();
    for (role, path) in &role_paths {
        let plays = |player: &&mut Player| player.name().type_name() == role.player().type_name();
        if let Some(entity) = players.iter_mut().find(plays) {
            entity.play(path)?;
        }
    }
    Ok(rendered)
}

/// The registry at `path`, or an empty one when the crate has none yet, with the model `name`
/// registered.
fn registry_with(path: &Path, kind: ModelKind, name: &ModelName) -> CliResult<ModelRegistry> {
    let mut registry =
        read_if_present(path)?.map_or_else(ModelRegistry::empty, ModelRegistry::parse);
    registry.register(kind, name.snake(), name.type_name(), path)?;
    Ok(registry)
}

/// Declares the model's module, and the registry's behind its feature, in the crate's
/// `models/mod.rs`.
fn declare(models_mod: &Path, name: &ModelName) -> CliResult<()> {
    ensure_module_decl(models_mod, None, &format!("pub mod {};", name.snake()))?;
    ensure_module_decl(
        models_mod,
        Some(ModelRegistry::FEATURE),
        ModelRegistry::DECLARATION,
    )?;
    Ok(())
}

/// Each distinct player of `roles`, read from the crate's `models/` once.
fn read_players(models: &Path, roles: &[Role]) -> CliResult<Vec<Player>> {
    let mut players: Vec<Player> = Vec::new();
    for role in roles {
        if player_of(&players, role).is_none() {
            players.push(Player::read(models, role.player())?);
        }
    }
    Ok(players)
}

/// The player of `role` among `players`.
fn player_of<'p>(players: &'p [Player], role: &Role) -> Option<&'p Player> {
    players
        .iter()
        .find(|player| player.name().type_name() == role.player().type_name())
}

/// The schema of the app `app` with `domain`'s registry listed, and where it is written:
/// `None` for an app that is not wired for TypeDB, or already lists it.
fn app_schema(
    project: &Project,
    app: &str,
    domain: &DomainCrate,
) -> CliResult<Option<(PathBuf, SchemaRegistries)>> {
    let path = TypedbApp::module_path(&project.app_dir(app));
    let Some(text) = read_if_present(&path)? else {
        debug!(
            app,
            "the app has no `src/typedb.rs`; its schema is not touched"
        );
        return Ok(None);
    };
    let mut schema = SchemaRegistries::parse(text);
    let added = schema.add(&TypedbApp::registry_of(domain), &path)?;
    Ok(added.then_some((path, schema)))
}

/// Writes the app's schema with the crate's registry newly listed, when there is one to write;
/// the path written.
fn write_schema(schema: Option<(PathBuf, SchemaRegistries)>) -> CliResult<Option<PathBuf>> {
    let Some((path, schema)) = schema else {
        return Ok(None);
    };
    write_file(&path, schema.text())?;
    Ok(Some(path))
}

/// Writes the model's test at `path` and gives the crate at `dir` what it runs with:
/// `fundamental`'s in-process TypeDB and `tokio`, as dev-dependencies. A test file already
/// there is kept; the path when the test was written.
fn write_test(
    project: &Project,
    dir: &Path,
    path: PathBuf,
    test: &str,
) -> CliResult<Option<PathBuf>> {
    if path.exists() {
        debug!(path = %path.display(), "a test of that name is already there; kept");
        return Ok(None);
    }
    let from_workspace =
        WorkspaceManifest::load(project.root())?.declares_workspace_dependency("tokio");
    let mut manifest = CrateManifest::load(&dir.join("Cargo.toml"))?;
    manifest.ensure_dev_dependency("fundamental", &["typeql-memory"], true, "0")?;
    manifest.ensure_dev_dependency("tokio", &["rt-multi-thread", "macros"], from_workspace, "1")?;
    manifest.save()?;
    write_file(&path, test)?;
    Ok(Some(path))
}

/// Tells the developer what was written, each path from the project's root, and what to run
/// next; `unwired` is the app when it is not wired for TypeDB yet.
fn print_success(
    ui: &Ui,
    domain: &DomainCrate,
    (name, kind): (&ModelName, &str),
    written: &[PathBuf],
    unwired: Option<&str>,
) {
    info!(model = name.type_name(), kind, "generated TypeDB model");
    ui.blank();
    ui.section(format!(
        "Generated {kind} {} ({})",
        name.type_name(),
        domain.package()
    ));
    for path in written {
        ui.detail(path.display());
    }
    ui.blank();
    ui.section("Next steps");
    if let Some(app) = unwired {
        ui.note(format!(
            "app `{app}` is not wired for TypeDB yet: `fun add migrations --app {app} --engine typeql` gives it its schema and migrate binary"
        ));
    }
    ui.command(format!(
        "cargo test -p {} --features typeql --test {}",
        domain.package(),
        name.snake()
    ));
    ui.command(format!("fun migrate generate create_{}", name.snake()));
    ui.blank();
}
