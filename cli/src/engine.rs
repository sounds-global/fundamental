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
    /// TypeDB (TypeQL): entities and relations, their schema generated from the models.
    TypeDb,
    /// Any other engine name, kept verbatim as the directory name.
    Other(String),
}

impl Engine {
    /// Parse an engine name, case-insensitively for the known engines.
    pub(crate) fn parse(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "sql" => Engine::SqlDb,
            "cql" => Engine::CqlDb,
            "typeql" => Engine::TypeDb,
            _ => Engine::Other(name.to_string()),
        }
    }

    /// The backend a `--db` value names: `sql`, `cql` or `typeql`, in any case and with the
    /// whitespace around it ignored. Unlike [`Self::parse`], any other name is refused.
    ///
    /// # Errors
    /// [`CliError::InvalidDatabase`] (`CLI_016`) for any other value, kept as given.
    #[instrument(level = "debug")]
    pub(crate) fn parse_flag(value: &str) -> CliResult<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "sql" => Ok(Engine::SqlDb),
            "cql" => Ok(Engine::CqlDb),
            "typeql" => Ok(Engine::TypeDb),
            _ => Err(CliError::InvalidDatabase {
                value: value.to_string(),
            }),
        }
    }

    /// The backend a `fun new --db` value names, read as [`Self::parse_flag`] reads it, except
    /// that `none` or an empty value names no backend and yields `None`.
    ///
    /// # Errors
    /// [`CliError::InvalidDatabase`] (`CLI_016`) for a value that is not `none`, `sql`, `cql` or
    /// `typeql`.
    #[instrument(level = "debug")]
    pub(crate) fn parse_flag_or_none(value: &str) -> CliResult<Option<Self>> {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" | "" => Ok(None),
            _ => Self::parse_flag(value).map(Some),
        }
    }

    /// The backend a slice's rows are stored in, named by a `--db` or `--sync-store` value: read
    /// as [`Self::parse_flag`] reads it, except that TypeDB, which stores no slice, is refused.
    ///
    /// # Errors
    /// [`CliError::InvalidDatabase`] (`CLI_016`) for a value that names no backend, and
    /// [`CliError::NoSliceStore`] (`CLI_112`) for `typeql`.
    #[instrument(level = "debug")]
    pub(crate) fn parse_slice_flag(value: &str) -> CliResult<Self> {
        let engine = Self::parse_flag(value)?;
        if engine.stores_slices() {
            Ok(engine)
        } else {
            Err(CliError::NoSliceStore {
                engine: engine.dir_name().to_owned(),
            })
        }
    }

    /// Whether a slice's rows can be stored in this engine: the table engines, never TypeDB.
    pub(crate) fn stores_slices(&self) -> bool {
        !matches!(self, Engine::TypeDb)
    }

    /// The `migrations/<dir>/` subdirectory name for this engine.
    pub(crate) fn dir_name(&self) -> &str {
        match self {
            Engine::SqlDb => "sql",
            Engine::CqlDb => "cql",
            Engine::TypeDb => "typeql",
            Engine::Other(name) => name,
        }
    }

    /// The migration-script file extension (`sql`, `cql` or `tql`).
    pub(crate) fn extension(&self) -> &'static str {
        match self {
            Engine::CqlDb => "cql",
            Engine::TypeDb => "tql",
            Engine::SqlDb | Engine::Other(_) => "sql",
        }
    }

    /// The `fundamental` cargo feature that enables this engine's backend; unknown engines get `sql`.
    pub(crate) fn feature(&self) -> &'static str {
        match self {
            Engine::CqlDb => "cql",
            Engine::TypeDb => "typeql",
            Engine::SqlDb | Engine::Other(_) => "sql",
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
            // A server on this machine: plain text, which the framework honours in a debug build
            // of a development environment only, and the image's own credentials.
            Engine::TypeDb => vec![
                ("address", DbConfigValue::Str("localhost:1729".to_string())),
                ("database", DbConfigValue::Str(db.to_string())),
                ("tls", DbConfigValue::Str("disabled".to_string())),
                ("username", DbConfigValue::Str("admin".to_string())),
                ("password", DbConfigValue::Str("password".to_string())),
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
        assert_eq!(Engine::parse("TypeQL"), Engine::TypeDb);
    }

    #[test]
    fn typedb_is_named_typeql_everywhere_a_backend_is_named() {
        let engine = Engine::parse_flag(" TypeQL ").unwrap();
        assert_eq!(engine, Engine::TypeDb);
        assert_eq!(engine.dir_name(), "typeql");
        assert_eq!(engine.feature(), "typeql");
        assert_eq!(engine.config_key(), "typeql");
        assert_eq!(engine.extension(), "tql");
        assert_eq!(
            Engine::parse_flag_or_none("typeql").unwrap(),
            Some(Engine::TypeDb)
        );
    }

    #[test]
    fn a_slice_is_stored_in_either_table_engine() {
        assert_eq!(Engine::parse_slice_flag("sql").unwrap(), Engine::SqlDb);
        assert_eq!(Engine::parse_slice_flag(" CQL").unwrap(), Engine::CqlDb);
    }

    #[test]
    fn typedb_is_refused_as_a_slice_store_by_name() {
        use fundamental::core::Error as _;
        let err = Engine::parse_slice_flag("typeql").expect_err("no slice store");
        assert!(
            matches!(&err, CliError::NoSliceStore { engine } if engine == "typeql"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_112");
        assert_eq!(err.http_status_code(), 400);
        assert!(err.to_string().contains("--db sql"), "{err}");
    }

    #[test]
    fn a_slice_flag_naming_no_backend_is_an_invalid_database() {
        use fundamental::core::Error as _;
        let err = Engine::parse_slice_flag("duckdb").expect_err("unknown backend");
        assert_eq!(err.error_code(), "CLI_016");
    }

    #[test]
    fn scaffold_config_renders_a_local_typedb_server_in_plain_text() {
        let rendered: String = Engine::TypeDb
            .scaffold_config("billing")
            .iter()
            .map(|(key, value)| value.render_toml(key))
            .collect();
        assert_eq!(
            rendered,
            "address = \"localhost:1729\"\ndatabase = \"billing\"\ntls = \"disabled\"\n\
             username = \"admin\"\npassword = \"password\"\n"
        );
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
