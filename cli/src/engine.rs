//! The [`Engine`] of a database migration directory and its file extension.

use tracing::instrument;

use crate::{CliError, CliResult};

/// A database engine a migration set targets; an unknown name is kept as [`Other`](Engine::Other).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Engine {
    /// YugabyteDB YSQL (PostgreSQL-compatible SQL).
    SqlDb,
    /// YugabyteDB YCQL (Cassandra-compatible CQL).
    CqlDb,
    /// Any other engine name, kept verbatim as the directory name.
    Other(String),
}

impl Engine {
    /// Parse an engine name, case-insensitively for the known engines.
    pub(crate) fn parse(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "sql" => Engine::SqlDb,
            "cql" => Engine::CqlDb,
            _ => Engine::Other(name.to_string()),
        }
    }

    /// The backend a `--db` value names: `sql` or `cql`, in any case and with the whitespace
    /// around it ignored. Unlike [`Self::parse`], any other name is refused.
    ///
    /// # Errors
    /// [`CliError::InvalidDatabase`] (`CLI_016`) for any other value, kept as given.
    #[instrument(level = "debug")]
    pub(crate) fn parse_flag(value: &str) -> CliResult<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "sql" => Ok(Engine::SqlDb),
            "cql" => Ok(Engine::CqlDb),
            _ => Err(CliError::InvalidDatabase {
                value: value.to_string(),
            }),
        }
    }

    /// The backend a `fun new --db` value names, read as [`Self::parse_flag`] reads it, except
    /// that `none` or an empty value names no backend and yields `None`.
    ///
    /// # Errors
    /// [`CliError::InvalidDatabase`] (`CLI_016`) for a value that is not `none`, `sql` or `cql`.
    #[instrument(level = "debug")]
    pub(crate) fn parse_flag_or_none(value: &str) -> CliResult<Option<Self>> {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" | "" => Ok(None),
            _ => Self::parse_flag(value).map(Some),
        }
    }

    /// The `migrations/<dir>/` subdirectory name for this engine.
    pub(crate) fn dir_name(&self) -> &str {
        match self {
            Engine::SqlDb => "sql",
            Engine::CqlDb => "cql",
            Engine::Other(name) => name,
        }
    }

    /// The migration-script file extension (`sql` or `cql`).
    pub(crate) fn extension(&self) -> &'static str {
        match self {
            Engine::CqlDb => "cql",
            Engine::SqlDb | Engine::Other(_) => "sql",
        }
    }

    /// The `fundamental` cargo feature that enables this engine's backend; unknown engines get `sql`.
    pub(crate) fn feature(&self) -> &'static str {
        match self {
            Engine::CqlDb => "cql",
            Engine::SqlDb | Engine::Other(_) => "sql",
        }
    }

    /// Whether this engine's backend pulls sqlx, and so needs the workspace's `sqlx-sqlite`
    /// patch: every engine but CQL, the engines whose [`feature`](Self::feature) is `sql`.
    pub(crate) fn brings_sqlx(&self) -> bool {
        match self {
            Engine::CqlDb => false,
            Engine::SqlDb | Engine::Other(_) => true,
        }
    }

    /// The `[apps.<app>.database.<key>]` table key for this engine.
    pub(crate) fn config_key(&self) -> &'static str {
        self.feature()
    }

    /// The default `[apps.<app>.database.<key>]` fields of a scaffolded app, shared by `fun new` and `fun add app`.
    pub(crate) fn scaffold_config(&self, db: &str) -> Vec<(&'static str, DbConfigValue)> {
        match self {
            Engine::CqlDb => vec![
                (
                    "hosts",
                    DbConfigValue::List(vec!["127.0.0.1:9042".to_string()]),
                ),
                ("keyspace", DbConfigValue::Str(db.to_string())),
            ],
            Engine::SqlDb | Engine::Other(_) => vec![(
                "url",
                DbConfigValue::Str(format!(
                    "postgresql://yugabyte@localhost:5433/{db}?sslmode=disable"
                )),
            )],
        }
    }
}

/// A default value for a database config field: a string or a list of strings.
pub(crate) enum DbConfigValue {
    Str(String),
    List(Vec<String>),
}

impl DbConfigValue {
    /// Render this value as a `key = value` TOML line, with a trailing newline.
    pub(crate) fn render_toml(&self, key: &str) -> String {
        match self {
            DbConfigValue::Str(s) => format!("{key} = \"{s}\"\n"),
            DbConfigValue::List(items) => {
                let joined = items
                    .iter()
                    .map(|i| format!("\"{i}\""))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{key} = [{joined}]\n")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::{assert_span, lines_at_level, logged};

    #[test]
    fn parsing_a_flag_opens_a_span_naming_the_value() {
        let (_, logs) = logged(|| Engine::parse_flag("Mongo"));
        let debug = lines_at_level(&logs, "DEBUG");
        assert_span(&debug, "parse_flag", &[("value", "\"Mongo\"")]);
    }

    #[test]
    fn known_engines_map_to_extensions() {
        assert_eq!(Engine::parse("sql").extension(), "sql");
        assert_eq!(Engine::parse("cql").extension(), "cql");
    }

    #[test]
    fn parsing_is_case_insensitive() {
        assert_eq!(Engine::parse("SQL"), Engine::SqlDb);
        assert_eq!(Engine::parse("Cql"), Engine::CqlDb);
    }

    #[test]
    fn unknown_engine_keeps_its_name_and_defaults_to_sql() {
        let e = Engine::parse("duckdb");
        assert_eq!(e.dir_name(), "duckdb");
        assert_eq!(e.extension(), "sql");
        assert_eq!(e, Engine::Other("duckdb".to_string()));
    }

    #[test]
    fn a_flag_names_either_backend_in_any_case_and_with_spaces_around() {
        assert_eq!(Engine::parse_flag("sql").unwrap(), Engine::SqlDb);
        assert_eq!(Engine::parse_flag("cql").unwrap(), Engine::CqlDb);
        assert_eq!(Engine::parse_flag(" SQL ").unwrap(), Engine::SqlDb);
        assert_eq!(Engine::parse_flag("\tCql\n").unwrap(), Engine::CqlDb);
    }

    #[test]
    fn a_flag_naming_no_backend_is_an_invalid_database() {
        use fundamental::core::Error as _;
        let err = Engine::parse_flag("duckdb").expect_err("unknown backend");
        assert!(
            matches!(&err, CliError::InvalidDatabase { value } if value == "duckdb"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_016");
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn an_empty_flag_and_none_are_invalid_databases() {
        for value in ["", "  ", "none"] {
            let err = Engine::parse_flag(value).expect_err("no backend");
            assert!(
                matches!(&err, CliError::InvalidDatabase { value: kept } if kept == value),
                "{value:?}: {err:?}"
            );
        }
    }

    #[test]
    fn none_or_an_empty_value_names_no_backend() {
        for value in ["", "  ", "none", " NONE\t"] {
            assert_eq!(
                Engine::parse_flag_or_none(value).unwrap(),
                None,
                "{value:?}"
            );
        }
    }

    #[test]
    fn a_value_naming_a_backend_is_read_as_the_flag_reads_it() {
        assert_eq!(
            Engine::parse_flag_or_none(" Cql ").unwrap(),
            Some(Engine::CqlDb)
        );
        assert_eq!(
            Engine::parse_flag_or_none("sql").unwrap(),
            Some(Engine::SqlDb)
        );
    }

    #[test]
    fn a_value_that_is_neither_none_nor_a_backend_is_an_invalid_database() {
        use fundamental::core::Error as _;
        let err = Engine::parse_flag_or_none("duckdb").expect_err("unknown backend");
        assert!(
            matches!(&err, CliError::InvalidDatabase { value } if value == "duckdb"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_016");
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn every_engine_but_cql_brings_sqlx() {
        assert!(Engine::SqlDb.brings_sqlx());
        assert!(Engine::Other("postgres".into()).brings_sqlx());
        assert!(!Engine::CqlDb.brings_sqlx());
    }

    #[test]
    fn config_key_collapses_the_sql_family_to_sql() {
        assert_eq!(Engine::SqlDb.config_key(), "sql");
        assert_eq!(Engine::CqlDb.config_key(), "cql");
        assert_eq!(Engine::Other("duckdb".to_string()).config_key(), "sql");
    }

    #[test]
    fn scaffold_config_renders_the_sql_url() {
        let fields = Engine::SqlDb.scaffold_config("billing");
        assert_eq!(fields.len(), 1);
        let (key, value) = &fields[0];
        assert_eq!(*key, "url");
        assert_eq!(
            value.render_toml(key),
            "url = \"postgresql://yugabyte@localhost:5433/billing?sslmode=disable\"\n"
        );
    }

    #[test]
    fn scaffold_config_renders_cql_hosts_and_keyspace() {
        let fields = Engine::CqlDb.scaffold_config("billing");
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].0, "hosts");
        assert_eq!(
            fields[0].1.render_toml("hosts"),
            "hosts = [\"127.0.0.1:9042\"]\n"
        );
        assert_eq!(fields[1].0, "keyspace");
        assert_eq!(
            fields[1].1.render_toml("keyspace"),
            "keyspace = \"billing\"\n"
        );
    }
}
