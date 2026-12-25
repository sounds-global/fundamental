//! `fun add migrations`: create a migrations directory with a sample migration, or for TypeDB
//! wire the app to migrate from its models.

use std::fs;
use std::path::PathBuf;
use tracing::{debug, instrument};

use fundamental::build::discover_migrations;

use super::AddMigrationsArgs;
use crate::engine::Engine;
use crate::helpers::{
    CrateManifest, Manifest, Project, WorkspaceManifest, down_stub, ensure_module_decl, up_stub,
    write_file,
};
use crate::typedb::TypedbApp;
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// Ensure `apps/<app>/migrations/<engine>/` exists, with a `0001_init` pair when it holds none.
///
/// TypeDB's migrations are generated from the models, so `--engine typeql` writes no sample:
/// it gives the app what generates and applies them, as [`wire_typedb`] says.
///
/// # Errors
/// A [`CliError`] if the project cannot be found; [`CliError::FileIo`] if the migrations directory
/// or a migration file cannot be written; [`CliError::Build`] forwarding the `BUILD_0xx` code
/// when the migrations cannot be read; for `typeql`, what [`wire_typedb`] refuses.
#[instrument(skip_all, fields(app = %args.app, engine = %args.engine))]
pub(crate) fn run(args: AddMigrationsArgs, ctx: CommandContext) -> CliResult<()> {
    let project = Project::discover()?;
    let app_dir = project.app_dir(&args.app);
    let engine = Engine::parse(&args.engine);
    if engine == Engine::TypeDb {
        return wire_typedb(&project, &args.app, ctx.ui());
    }
    let engine_dir = app_dir.join("migrations").join(engine.dir_name());

    fs::create_dir_all(&engine_dir).map_err(|e| CliError::file_io(&engine_dir, e))?;

    let existing = discover_migrations(&app_dir)?;
    let has_for_engine = existing.iter().any(|m| m.engine == engine.dir_name());

    let ui = ctx.ui();
    if has_for_engine {
        ui.status(format!(
            "migrations/{} already exists for app {}; left untouched",
            engine.dir_name(),
            args.app,
        ));
        return Ok(());
    }

    let ext = engine.extension();
    let up = engine_dir.join(format!("0001_init.up.{ext}"));
    let down = engine_dir.join(format!("0001_init.down.{ext}"));
    write_file(&up, up_stub())?;
    write_file(&down, down_stub())?;

    ui.blank();
    ui.section(format!(
        "Created migrations for {} ({})",
        args.app,
        engine.dir_name()
    ));
    ui.detail(format!(
        "apps/{}/migrations/{}/0001_init.up.{ext}",
        args.app,
        engine.dir_name()
    ));
    ui.blank();
    Ok(())
}

/// Wires the app `app` for TypeDB, as `fun new --db typeql` would have: its `src/typedb.rs`
/// (schema and migrations), `src/bin/migrate.rs`, `tests/migrations.rs`, what its
/// `Cargo.toml` needs for them, and its `[apps.<app>.database.typeql]` settings. A file already
/// there is kept, so running it again changes nothing.
///
/// # Errors
/// [`CliError::NoServerBinary`] (`CLI_117`) for an app with no `src/main.rs`, and what reading
/// or writing the app's manifest, `fun.toml` or a file refuses.
#[instrument(skip(project, ui), fields(root = %project.root().display()))]
fn wire_typedb(project: &Project, app: &str, ui: &Ui) -> CliResult<()> {
    let app_dir = project.app_dir(app);
    if !app_dir.join("src").join("main.rs").is_file() {
        return Err(CliError::NoServerBinary {
            app: app.to_owned(),
        });
    }
    let mut manifest = CrateManifest::load(&app_dir.join("Cargo.toml"))?;
    let domains = project.app_domains(app);
    let wiring = TypedbApp::of_existing(app, &manifest, project.root(), domains.iter());
    let from_workspace =
        WorkspaceManifest::load(project.root())?.declares_workspace_dependency("tokio");
    wiring.amend(&mut manifest, from_workspace)?;
    manifest.save()?;

    let mut written = write_missing(wiring.files(&app_dir))?;
    ensure_module_decl(
        &app_dir.join("src").join("lib.rs"),
        wiring.gate(),
        "pub mod typedb;",
    )?;
    let mut settings = Manifest::load(&project.manifest_path())?;
    if !settings.has_database(app, &Engine::TypeDb) {
        settings.add_database(app, app, &Engine::TypeDb)?;
        settings.save()?;
        written.push(project.manifest_path());
    }
    print_wired(ui, project, app, &written);
    Ok(())
}

/// Writes each of `files` that is not there yet, and answers the paths written.
fn write_missing(files: Vec<(PathBuf, String)>) -> CliResult<Vec<PathBuf>> {
    let mut written = Vec::new();
    for (path, source) in files {
        if path.exists() {
            debug!(path = %path.display(), "already there; kept");
            continue;
        }
        write_file(&path, &source)?;
        written.push(path);
    }
    Ok(written)
}

/// Says what wiring `app` for TypeDB wrote, and what to run next.
fn print_wired(ui: &Ui, project: &Project, app: &str, written: &[PathBuf]) {
    ui.blank();
    ui.section(format!("Wired {app} for TypeDB"));
    for path in written {
        ui.detail(path.strip_prefix(project.root()).unwrap_or(path).display());
    }
    ui.blank();
    ui.section("Next steps");
    ui.command("fun generate model <Name> --db typeql -f name:String");
    ui.command("fun migrate generate <name>");
    ui.command(format!("fun migrate apply --app {app}"));
    ui.note("the app opens the TypeDB pool itself when it serves: its state takes it from `served.typeql_pool(\"default\")`");
    ui.blank();
}
