//! `fun migrate create <name>`: create a timestamped migration pair, or for TypeDB the next
//! numbered forward-only file.

use std::path::Path;

use super::MigrateCreateArgs;
use super::timestamp::migration_timestamp;
use crate::engine::Engine;
use crate::helpers::{Project, down_stub, up_stub, write_file};
use crate::{CliResult, CommandContext};
use tracing::instrument;

/// The engine directory whose files are TypeQL: numbered, forward-only, and followed by a
/// snapshot.
const TYPEQL: &str = "typeql";

/// What every TypeDB migration file's name ends with.
const TYPEQL_EXTENSION: &str = ".up.tql";

/// The body of a TypeDB migration written by hand: comments only, so it applies as written
/// until its queries are filled in.
const TYPEQL_STUB: &str = "# TypeDB migration, written by hand. Forward-only: there is no down file.\n\
     # Write its TypeQL queries here, each ending in `;`. They run in one schema transaction\n\
     # with the migration's ledger row, so the file applies whole or not at all.\n\
     #\n\
     #   match $p isa person, has nick $n; delete has $n of $p;\n\
     #   undefine owns nick from person;\n\
     #\n\
     # Then change the models to match, and record the snapshot after this file:\n\
     #   fun migrate generate baseline\n";

/// Write a `<timestamp>_<name>.up/.down.<ext>` pair under `apps/<app>/migrations/<engine>/`.
///
/// For `--engine typeql` it writes one `<number>_<name>.up.tql` instead: TypeDB migrations are
/// numbered in order and never reversed.
///
/// # Errors
/// A [`CliError`](crate::CliError) if the project cannot be found or a file cannot be written.
#[instrument(skip_all, fields(name = %args.name, app = %args.app, engine = %args.engine))]
pub(crate) fn run(args: MigrateCreateArgs, ctx: CommandContext) -> CliResult<()> {
    let project = Project::discover()?;
    if args.engine.trim().eq_ignore_ascii_case(TYPEQL) {
        return create_typeql(&project.app_dir(&args.app), &args, &ctx);
    }
    let engine = Engine::parse(&args.engine);
    let engine_dir = project
        .app_dir(&args.app)
        .join("migrations")
        .join(engine.dir_name());

    let ext = engine.extension();
    let stem = format!("{}_{}", migration_timestamp(), args.name);
    let up = engine_dir.join(format!("{stem}.up.{ext}"));
    let down = engine_dir.join(format!("{stem}.down.{ext}"));

    write_file(&up, up_stub())?;
    write_file(&down, down_stub())?;

    let ui = ctx.ui();
    ui.blank();
    ui.section(format!("Created migration {stem}"));
    ui.detail(format!(
        "apps/{}/migrations/{}/{stem}.up.{ext}",
        args.app,
        engine.dir_name()
    ));
    ui.detail(format!(
        "apps/{}/migrations/{}/{stem}.down.{ext}",
        args.app,
        engine.dir_name()
    ));
    ui.blank();
    Ok(())
}

/// Writes the next TypeDB migration of the app at `app_dir` as a stub, and says what follows
/// it: the snapshot is stale until `fun migrate generate baseline` records it.
fn create_typeql(app_dir: &Path, args: &MigrateCreateArgs, ctx: &CommandContext) -> CliResult<()> {
    let dir = app_dir.join("migrations").join(TYPEQL);
    let stem = next_typeql_stem(&dir, &args.name);
    write_file(&dir.join(format!("{stem}{TYPEQL_EXTENSION}")), TYPEQL_STUB)?;

    let ui = ctx.ui();
    ui.blank();
    ui.section(format!("Created migration {stem}"));
    ui.detail(format!(
        "apps/{}/migrations/{TYPEQL}/{stem}{TYPEQL_EXTENSION}",
        args.app
    ));
    ui.note("TypeDB migrations are forward-only: no down file was written");
    ui.note(
        "once it holds its queries and the models match, record the snapshot: \
         `fun migrate generate baseline`",
    );
    ui.blank();
    Ok(())
}

/// `<number>_<name>` for the file after those in `dir`, numbered as `fun migrate generate`
/// numbers them: one more than the `.up.tql` files there, `0001` when there is no directory.
fn next_typeql_stem(dir: &Path, name: &str) -> String {
    let files = std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .ends_with(TYPEQL_EXTENSION)
            })
            .count()
    });
    format!("{:04}_{name}", files + 1)
}

#[cfg(test)]
mod tests {
    use super::{TYPEQL_STUB, next_typeql_stem};

    #[test]
    fn the_first_typedb_migration_is_numbered_one_and_the_next_follows_the_files() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let typeql = dir.path().join("typeql");
        assert_eq!(next_typeql_stem(&typeql, "init"), "0001_init");

        std::fs::create_dir_all(&typeql).expect("dir");
        std::fs::write(typeql.join("0001_init.up.tql"), "").expect("file");
        std::fs::write(typeql.join("notes.txt"), "").expect("file");
        assert_eq!(next_typeql_stem(&typeql, "drop_nick"), "0002_drop_nick");
    }

    #[test]
    fn the_typedb_stub_is_comments_alone_and_names_the_baseline() {
        assert!(TYPEQL_STUB.lines().all(|line| line.starts_with('#')));
        assert!(TYPEQL_STUB.contains("fun migrate generate baseline"));
    }
}
