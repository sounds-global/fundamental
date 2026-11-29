//! `fun generate slice <NAME>`: a domain slice and its syncable base model.

use std::fs;
use std::path::Path;

use console::user_attended;
use dialoguer::Select;
use tracing::{info, instrument};

use super::slice_template::slice_source;
use super::{GenerateSliceArgs, ModelName, pascalize, target_domain};
use crate::commands::scaffold::ScaffoldPrompts;
use crate::engine::Engine;
use crate::helpers::{
    CrateManifest, DomainCrate, Manifest, Project, ensure_module_decl, refuse_existing_file,
    write_new_file,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext};

/// The domain module a slice is written into, compiled under the `sync` feature.
const SLICES: &str = "slices";

/// Write the slice into the domain crate's `src/slices/`, wire the `slices` module gated on the
/// `sync` feature, and the feature matrix. A `sync` module an older project has is left untouched.
///
/// # Errors
/// A [`CliError`] for an invalid name, no project, a project with no domain crate
/// (`CLI_052`), a `--domain` that names no domain (`CLI_087`), several domains and no `--domain`
/// in an unattended run (`CLI_053`), a select that cannot run, a domain crate whose `Cargo.toml`
/// cannot be read, a slice file that already exists, an unknown or ambiguous database, or an unwritable file.
#[instrument(skip(args, ctx), fields(name = %args.name, domain = args.domain), err(Debug))]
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
    let slice_path = src.join(SLICES).join(format!("{snake}.rs"));
    refuse_existing_file(&slice_path)?;

    let engine = resolve_engine(args.db.as_deref(), &project, prompts.ui())?;

    write_new_file(&slice_path, &slice_source(&snake, &pascal, &engine))?;

    let slices_mod = src.join(SLICES).join("mod.rs");
    ensure_module_decl(&slices_mod, &format!("mod {snake};"))?;
    ensure_module_decl(&slices_mod, &format!("pub use {snake}::*;"))?;
    let slices_declared = ensure_gated_slices_module(&src.join("lib.rs"))?;

    amend_cargo_toml(&dir.join("Cargo.toml"), &engine)?;

    info!(
        slice = %snake,
        engine = engine.feature(),
        slices_declared,
        "generated slice"
    );
    print_success(prompts.ui(), &snake, &pascal, &engine, &domain);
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

/// Declare the `slices` module in the crate root at `entry`, gated on the `sync` feature;
/// `true` when it was added, `false` when the root already declared it. The declaration is two
/// lines (`cfg` and `mod`), so `ensure_module_decl` cannot match it.
///
/// # Errors
/// [`CliError::Io`] when the crate root cannot be read or written.
fn ensure_gated_slices_module(entry: &Path) -> CliResult<bool> {
    let Some(next) = with_slices_declared(read_crate_root(entry)?) else {
        return Ok(false);
    };
    fs::write(entry, next).map_err(|e| CliError::Io {
        path: entry.display().to_string(),
        reason: e.to_string(),
    })?;
    Ok(true)
}

/// `root` with the gated `slices` declaration appended, or `None` when it already declares it.
fn with_slices_declared(mut root: String) -> Option<String> {
    if root.lines().any(|line| line.trim() == "pub mod slices;") {
        return None;
    }
    if !root.is_empty() && !root.ends_with('\n') {
        root.push('\n');
    }
    root.push_str("#[cfg(feature = \"sync\")]\npub mod slices;\n");
    Some(root)
}

/// The crate root's text, or empty when there is none yet.
///
/// # Errors
/// [`CliError::Io`] when the file exists but cannot be read.
fn read_crate_root(entry: &Path) -> CliResult<String> {
    match fs::read_to_string(entry) {
        Ok(text) => Ok(text),
        // A domain crate always has one; a missing root is written with the declaration alone.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(CliError::Io {
            path: entry.display().to_string(),
            reason: e.to_string(),
        }),
    }
}

/// The sync feature matrix (`device`, `sync-server`), the engine capability, and `uuid`/`serde`.
fn amend_cargo_toml(cargo_path: &Path, engine: &Engine) -> CliResult<()> {
    let mut manifest = CrateManifest::load(cargo_path)?;
    manifest.ensure_dependency("uuid", "1", &["v4", "js"]);
    manifest.ensure_dependency("serde", "1", &["derive"]);
    manifest.ensure_crate_feature("sync", "fundamental/sync");
    manifest.ensure_crate_feature("device", "sync");
    manifest.ensure_crate_feature("device", "fundamental/ws_client");
    manifest.ensure_crate_feature("sync-server", "sync");
    manifest.ensure_crate_feature("sync-server", "fundamental/sync_server");
    manifest.ensure_engine_capability(engine.feature());
    manifest.save()
}

fn print_success(ui: &Ui, snake: &str, pascal: &str, engine: &Engine, domain: &DomainCrate) {
    ui.blank();
    ui.section(format!(
        "Generated slice {snake} ({} model, {})",
        engine_label(engine),
        domain.package()
    ));
    ui.detail(format!("{}/src/{SLICES}/{snake}.rs", domain.dir()));
    ui.blank();
    ui.section("Next steps");
    ui.note("serve it — list its marker type in a sync surface's `mount_slices!`:");
    ui.code(format!(
        "mount_slices! {{ {}::{SLICES}::{pascal} }}",
        domain.crate_name()
    ));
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
