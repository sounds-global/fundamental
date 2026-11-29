//! [`target_engine`]: the database engine a generated slice model targets.

use console::user_attended;

use crate::CliResult;
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::engine::Engine;
use crate::helpers::Project;

/// The engine a slice model targets: `--db`, else the one database `fun.toml` wires, else YSQL
/// when it wires none, else a select at a terminal.
///
/// Whether the run may ask is decided here: it may when a person attends it. The span is
/// [`PlanResolver::slice_engine`]'s, which carries the flag and that decision.
///
/// # Errors
/// [`CliError::InvalidDatabase`](crate::CliError::InvalidDatabase) (`CLI_016`) for a `--db`
/// that names no backend, [`CliError::AmbiguousDatabase`](crate::CliError::AmbiguousDatabase)
/// (`CLI_028`) for several databases and no flag in an unattended run, the error `fun.toml`
/// could not be read with, and [`CliError::PromptFailed`](crate::CliError::PromptFailed) when
/// the select cannot run.
pub(super) fn target_engine(
    prompts: &ScaffoldPrompts,
    project: &Project,
    flag: Option<&str>,
) -> CliResult<Engine> {
    PlanResolver::new(prompts, user_attended()).slice_engine(flag, project)
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;
    use crate::helpers::{ShopProject, logged};
    use crate::{CliError, CommandContext};

    fn prompts() -> ScaffoldPrompts {
        ScaffoldPrompts::new(CommandContext::new(true))
    }

    #[test]
    fn the_engine_the_flag_names_is_the_target() {
        let shop = ShopProject::new();
        let engine = target_engine(&prompts(), shop.project(), Some("cql")).expect("cql");
        assert_eq!(engine, Engine::CqlDb);
    }

    #[test]
    fn a_project_with_no_database_targets_sql() {
        let shop = ShopProject::new();
        let engine = target_engine(&prompts(), shop.project(), None).expect("the default");
        assert_eq!(engine, Engine::SqlDb);
    }

    #[test]
    fn a_flag_that_names_no_backend_is_refused() {
        let shop = ShopProject::new();
        let error = target_engine(&prompts(), shop.project(), Some("duckdb")).expect_err("no duck");
        assert!(
            matches!(&error, CliError::InvalidDatabase { value } if value == "duckdb"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_016");
    }

    #[test]
    fn resolving_the_target_is_a_span_naming_the_flag() {
        let shop = ShopProject::new();
        let (_engine, logs) = logged(|| target_engine(&prompts(), shop.project(), Some("sql")));
        assert!(logs.contains("slice_engine{db=\"sql\""), "{logs}");
    }
}
