//! `fun generate slice <NAME>`: a domain slice and its syncable base model.

use std::path::Path;

use console::user_attended;
use dialoguer::Select;
use tracing::{info, instrument};

use super::slice_template::slice_source;
use super::{
    GenerateSliceArgs, ModelName, MountKind, MountWiring, MountedItem, pascalize, target_domain,
};
use crate::commands::scaffold::ScaffoldPrompts;
use crate::engine::Engine;
use crate::helpers::{
    CrateManifest, DomainAddition, DomainContent, DomainCrate, DomainModule, DomainProvision,
    Manifest, Project, ensure_module_decl, refuse_existing_file, write_new_file,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// The domain module a slice is written into.
const SLICES: DomainModule = DomainModule::Slices;

/// Write the slice into the domain crate's `src/slices/`, adding the `slices` module gated on the
/// `sync` feature and the sync features to a domain that lacks them, each reported. A `sync`
/// module an older project has is left untouched. Then add it to the `mount_slices!` list of
/// each sync app `--app` names that runs a server, and to the `mount_device_slices!` list of each
/// that is native, making its native crate depend on the domain; at a terminal without the
/// flag, the apps are chosen from those that depend on the domain and serve slices. Each edit is
/// reported, and a list that cannot be edited is left with a warning and the line to paste.
///
/// # Errors
/// A [`CliError`] for an invalid name, no project, a project with no domain crate
/// (`CLI_052`), a `--domain` that names no domain (`CLI_087`), several domains and no `--domain`
/// in an unattended run (`CLI_053`), an `--app` that names no app (`CLI_009`) or one that does
/// not depend on the domain (`CLI_094`), a select that cannot run, a `fun.toml` that cannot be
/// read, a domain crate, named app or native crate whose `Cargo.toml` cannot be read, a slice
/// file that already exists, an unknown or ambiguous database, a sync feature the domain defines
/// differently (`CLI_091`), an app's `src/lib.rs` or `native/src/lib.rs` that cannot be read, or
/// an unwritable file. An `--app` is refused before anything is written.
#[instrument(skip(args, ctx), fields(name = %args.name, domain = args.domain, app = ?args.app), err(Debug))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn run(args: GenerateSliceArgs, ctx: CommandContext) -> CliResult<()> {
    let name = ModelName::parse(&args.name)?;
    let snake = name.snake().to_string();
    let pascal = pascalize(&snake);

    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    let domain = target_domain(&prompts, &project, args.domain.as_deref())?;
    let dir = domain.dir_under(project.root());
    let src = dir.join("src");

    // Before the engine is resolved, so an existing slice is refused ahead of any prompt.
    let slice_path = src.join(SLICES.name()).join(format!("{snake}.rs"));
    refuse_existing_file(&slice_path)?;

    let engine = resolve_engine(args.db.as_deref(), &project, prompts.ui())?;
    // Resolved before anything is written, so a refused `--app` leaves the project as it was.
    let wiring = MountWiring::resolve(
        &prompts,
        &project,
        &domain,
        MountedItem::new(MountKind::Slice, &domain, &pascal),
        args.app.as_deref(),
    )?;
    // Planned before the slice is written, so a conflicting feature leaves the domain untouched.
    let provision = DomainProvision::plan(project.root(), &domain, &[DomainContent::Slices], &[])?;
    write_new_file(&slice_path, &slice_source(&snake, &pascal, &engine))?;
    provision.apply(prompts.ui())?;

    let slices_mod = src.join(SLICES.name()).join("mod.rs");
    ensure_module_decl(&slices_mod, &format!("mod {snake};"))?;
    ensure_module_decl(&slices_mod, &format!("pub use {snake}::*;"))?;
    let slices_declared = provision
        .additions()
        .contains(&DomainAddition::Module(SLICES));

    amend_cargo_toml(&dir.join("Cargo.toml"), &engine)?;
    wiring.apply(&project, prompts.ui())?;

    info!(
        slice = %snake,
        engine = engine.feature(),
        slices_declared,
        "generated slice"
    );
    print_success(
        prompts.ui(),
        &snake,
        &engine,
        &domain,
        wiring.wires_nothing(),
    );
    Ok(())
}

/// `--db`, else the sole wired backend, YSQL with none, or a prompt (when attended) among several.
///
/// # Errors
/// [`CliError::InvalidDatabase`], [`CliError::AmbiguousDatabase`], or a manifest or prompt error.
fn resolve_engine(db: Option<&str>, project: &Project, ui: &Ui) -> CliResult<Engine> {
    if let Some(value) = db {
        return parse_engine_flag(value);
    }
    let engines = Manifest::load(&project.manifest_path())?.database_engines();
    match engines.as_slice() {
        [] => {
            ui.note(
                "no database in fun.toml; defaulting the slice model to SqlDb (pass --db cql to override)",
            );
            Ok(Engine::SqlDb)
        }
        [only] => Ok(only.clone()),
        many if user_attended() => prompt_engine(many),
        many => Err(CliError::AmbiguousDatabase {
            engines: engine_list(many),
        }),
    }
}

fn parse_engine_flag(value: &str) -> CliResult<Engine> {
    match value.trim().to_ascii_lowercase().as_str() {
        "sql" => Ok(Engine::SqlDb),
        "cql" => Ok(Engine::CqlDb),
        _ => Err(CliError::InvalidDatabase {
            value: value.to_string(),
        }),
    }
}

fn prompt_engine(engines: &[Engine]) -> CliResult<Engine> {
    let labels: Vec<&str> = engines.iter().map(engine_label).collect();
    let index = Select::with_theme(&Ui::prompt_theme())
        .with_prompt("Which database should the slice model target?")
        .items(&labels)
        .default(0)
        .interact()
        .map_err(|e| CliError::PromptFailed {
            reason: format!("prompt failed: {e}"),
        })?;
    Ok(engines[index].clone())
}

fn engine_label(engine: &Engine) -> &str {
    match engine {
        Engine::SqlDb => "sql",
        Engine::CqlDb => "cql",
        Engine::Other(name) => name,
    }
}

fn engine_list(engines: &[Engine]) -> String {
    engines
        .iter()
        .map(engine_label)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The slice model's `uuid` and its engine capability; the sync features come with the module.
fn amend_cargo_toml(cargo_path: &Path, engine: &Engine) -> CliResult<()> {
    let mut manifest = CrateManifest::load(cargo_path)?;
    manifest.ensure_dependency("uuid", "1", &["v4", "js"])?;
    manifest.ensure_engine_capability(engine.feature())?;
    manifest.save()
}

/// The summary; with `unwired`, no app was chosen, and the line to serve the slice is printed.
fn print_success(ui: &Ui, snake: &str, engine: &Engine, domain: &DomainCrate, unwired: bool) {
    let pascal = pascalize(snake);
    ui.blank();
    ui.section(format!(
        "Generated slice {snake} ({} model, {})",
        engine_label(engine),
        domain.package()
    ));
    ui.detail(format!("{}/src/{}/{snake}.rs", domain.dir(), SLICES.name()));
    ui.blank();
    ui.section("Next steps");
    if unwired {
        ui.note(
            "serve it — list its marker type in a sync surface's `mount_slices!`, or pass `--app`:",
        );
        ui.code(format!(
            "mount_slices! {{ {}::{}::{pascal} }}",
            domain.crate_name(),
            SLICES.name()
        ));
    }
    ui.note("bind it on a device — `mount_slices!` generates the typed binder:");
    ui.code(format!("slices::{snake}(local_table, params, strategy)?"));
    ui.note("pull-only by default; add `#[model(bidirectional)]` to accept device writes");
    ui.blank();
    ui.command("cargo build");
    ui.blank();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_engine_flag_accepts_the_two_backends_case_insensitively() {
        assert_eq!(parse_engine_flag("sql").unwrap(), Engine::SqlDb);
        assert_eq!(parse_engine_flag(" CQL ").unwrap(), Engine::CqlDb);
    }

    #[test]
    fn parse_engine_flag_rejects_an_unknown_backend() {
        use fundamental::core::Error as _;
        let err = parse_engine_flag("duckdb").expect_err("unknown backend");
        assert!(matches!(err, CliError::InvalidDatabase { .. }));
        assert_eq!(err.error_code(), "CLI_016");
    }

    #[test]
    fn engine_list_joins_labels_for_the_ambiguous_error() {
        let list = engine_list(&[Engine::SqlDb, Engine::CqlDb]);
        assert_eq!(list, "sql, cql");
    }
}
