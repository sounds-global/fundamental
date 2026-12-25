//! [`DeclaredPools`]: the pools of one engine an app's settings declare, and which of them lease.

use fundamental_config::settings::DatabaseSettings;

/// How the logs name an engine's default pool, `[database.<engine>]`, which has no domain.
const DEFAULT_POOL: &str = "default";

/// The pools of one engine in an app's `[database]`, by domain; `default` is
/// `[database.<engine>]`.
///
/// Read from [`DatabaseSettings::connections`], so the rule for which pools there are and which
/// lease lives with the settings that declare them, once for every engine the app opens.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeclaredPools<'a> {
    /// Every pool of the engine.
    pub(crate) names: Vec<&'a str>,
    /// Those that lease their credential from the vault.
    pub(crate) leasing: Vec<&'a str>,
}

impl<'a> DeclaredPools<'a> {
    /// The pools of `engine` (`sql`, `typeql`) that `database` declares.
    pub(crate) fn of(database: &'a DatabaseSettings, engine: &str) -> Self {
        let mut declared = Self {
            names: Vec::new(),
            leasing: Vec::new(),
        };
        for pool in database.connections().filter(|pool| pool.engine == engine) {
            let name = pool.name.unwrap_or(DEFAULT_POOL);
            declared.names.push(name);
            if pool.credentials.requires_secret_manager() {
                declared.leasing.push(name);
            }
        }
        declared
    }
}

#[cfg(test)]
mod tests {
    use fundamental_config::settings::{
        CqlSettings, CredentialSource, SqlSettings, TypeqlSettings,
    };

    use super::*;

    fn vault() -> CredentialSource {
        CredentialSource::VaultDynamic {
            mount: "database".to_owned(),
            role: "www".to_owned(),
        }
    }

    fn leased() -> SqlSettings {
        SqlSettings {
            credentials: vault(),
            ..SqlSettings::default()
        }
    }

    fn leasing(database: &DatabaseSettings, engine: &str) -> Vec<String> {
        DeclaredPools::of(database, engine)
            .leasing
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn no_pool_leases_when_none_is_declared() {
        let declared = DatabaseSettings::default();

        assert!(DeclaredPools::of(&declared, "sql").names.is_empty());
        assert!(leasing(&declared, "sql").is_empty());
    }

    #[test]
    fn a_pool_with_its_credential_in_its_url_leases_nothing() {
        let database = DatabaseSettings {
            sql: Some(SqlSettings::default()),
            ..DatabaseSettings::default()
        };

        assert_eq!(DeclaredPools::of(&database, "sql").names, ["default"]);
        assert!(leasing(&database, "sql").is_empty());
    }

    #[test]
    fn the_default_and_every_named_pool_that_lease_are_named() {
        let mut database = DatabaseSettings {
            sql: Some(leased()),
            ..DatabaseSettings::default()
        };
        let named = database.named.get_or_insert_with(Default::default);
        named.sql.insert("reports".to_owned(), leased());
        named.sql.insert("audit".to_owned(), SqlSettings::default());

        assert_eq!(leasing(&database, "sql"), ["default", "reports"]);
    }

    #[test]
    fn a_pool_of_another_engine_is_not_one_of_this_engines() {
        let leased_cql = CqlSettings {
            credentials: vault(),
            ..CqlSettings::default()
        };
        let leased_typeql = TypeqlSettings {
            credentials: vault(),
            ..TypeqlSettings::default()
        };
        let mut database = DatabaseSettings {
            cql: Some(leased_cql.clone()),
            typeql: Some(leased_typeql),
            ..DatabaseSettings::default()
        };
        let named = database.named.get_or_insert_with(Default::default);
        named.cql.insert("events".to_owned(), leased_cql);

        assert!(leasing(&database, "sql").is_empty());
        assert_eq!(leasing(&database, "typeql"), ["default"]);
    }
}
