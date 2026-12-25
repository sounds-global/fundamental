//! [`TypedbStore`] — a TypeDB database the local node holds for one of a project's apps.

use fundamental_manifest::{KeyPath, Manifest};
use toml::Value;
use tracing::{info, warn};

use crate::{LocalError, TypedbLogin};

/// The database an app's `[apps.<app>.database.typeql]` names, and the user it signs in as when
/// that is not the node's own `admin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedbStore {
    database: String,
    login: Option<TypedbLogin>,
}

/// The address an app's settings have when they name none.
const DEFAULT_ADDRESS: &str = "localhost:1729";

/// The database an app's settings have when they name none.
const DEFAULT_DATABASE: &str = "app";

/// The user every TypeDB server starts with.
const ADMIN: &str = "admin";

impl TypedbStore {
    /// The stores `manifest` asks the local node for: one per app whose `[database.typeql]`
    /// addresses this machine's port 1729, each database and login once.
    ///
    /// # Errors
    ///
    /// [`LocalError::TypedbNameInvalid`] (`LOCAL_027`) for a database or a user whose name the
    /// node cannot be asked for.
    pub fn of_manifest(manifest: &Manifest) -> Result<Vec<Self>, LocalError> {
        let apps = manifest
            .get(&KeyPath::from_segments(["apps"]))
            .and_then(Value::as_table);
        let mut stores: Vec<Self> = Vec::new();
        for (app, settings) in apps.into_iter().flatten() {
            let Some(section) = settings
                .get("database")
                .and_then(|database| database.get("typeql"))
            else {
                continue;
            };
            let Some(store) = Self::of_section(app, section)? else {
                continue;
            };
            if !stores.contains(&store) {
                stores.push(store);
            }
        }
        Ok(stores)
    }

    /// The store `section` names, or `None` when it addresses a server that is not this
    /// machine's node.
    fn of_section(app: &str, section: &Value) -> Result<Option<Self>, LocalError> {
        let text = |key: &str| section.get(key).and_then(Value::as_str);
        let address = text("address").unwrap_or(DEFAULT_ADDRESS);
        if !is_local(address) {
            info!(
                app,
                address, "local.typedb: the app's server is not this machine's node"
            );
            return Ok(None);
        }
        let database = named(text("database").unwrap_or(DEFAULT_DATABASE), "database")?;
        let login = Self::login_of(app, section)?;
        Ok(Some(Self { database, login }))
    }

    /// The user `section` signs in as, when it is not `admin` and its password is written there.
    fn login_of(app: &str, section: &Value) -> Result<Option<TypedbLogin>, LocalError> {
        let text = |key: &str| section.get(key).and_then(Value::as_str);
        let Some(name) = text("username").filter(|name| *name != ADMIN) else {
            return Ok(None);
        };
        let written = text("password")
            .filter(|password| !password.is_empty() && !password.starts_with("${"))
            .filter(|_| section.get("credentials").is_none());
        let Some(password) = written else {
            warn!(
                app,
                user = name,
                "local.typedb: the user's password is not written in fun.toml, so the user is not made"
            );
            return Ok(None);
        };
        Ok(Some(TypedbLogin::new(
            named(name, "user")?,
            password.to_owned(),
        )))
    }

    /// The database's name.
    #[must_use]
    pub fn database(&self) -> &str {
        &self.database
    }

    /// The user the app signs in as, when the node has to make it.
    #[must_use]
    pub const fn login(&self) -> Option<&TypedbLogin> {
        self.login.as_ref()
    }
}

/// Whether `address` is this machine's port 1729, where the local node answers.
fn is_local(address: &str) -> bool {
    matches!(
        address.rsplit_once(':'),
        Some(("localhost" | "127.0.0.1", "1729"))
    )
}

/// `raw`, when it is a letter and then up to 62 letters, digits, underscores and hyphens, so it
/// is written into a request's path as it stands.
fn named(raw: &str, what: &'static str) -> Result<String, LocalError> {
    let mut chars = raw.chars();
    let plain = raw.len() <= 63
        && chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if plain {
        Ok(raw.to_owned())
    } else {
        Err(LocalError::TypedbNameInvalid {
            name: raw.to_owned(),
            what,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental_core::Error as _;
    use fundamental_manifest::Manifest;

    use super::TypedbStore;

    const HEAD: &str = "[project]\nname = \"acme\"\n\n[local]\napexes = [\"acme.test\"]\n";

    fn stores(apps: &str) -> Result<Vec<TypedbStore>, crate::LocalError> {
        let root = tempfile::tempdir().expect("a temporary directory");
        fs::write(root.path().join("fun.toml"), format!("{HEAD}\n{apps}")).expect("a manifest");
        let manifest = Manifest::discover(root.path()).expect("a manifest that reads");
        TypedbStore::of_manifest(&manifest)
    }

    #[test]
    fn a_project_without_a_typeql_section_asks_for_no_node() {
        let none = stores("[apps.main.database.sql]\nurl = \"postgres://localhost:5433/main\"\n")
            .expect("read");
        assert!(none.is_empty(), "{none:?}");
    }

    #[test]
    fn an_app_signing_in_as_admin_asks_for_its_database_and_no_user() {
        let found = stores(
            "[apps.main.database.typeql]\naddress = \"localhost:1729\"\ndatabase = \"main\"\ntls = \"disabled\"\nusername = \"admin\"\npassword = \"password\"\n",
        )
        .expect("read");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].database(), "main");
        assert!(found[0].login().is_none());
    }

    #[test]
    fn an_app_signing_in_as_its_own_user_asks_for_that_user() {
        let found = stores(
            "[apps.main.database.typeql]\ndatabase = \"library\"\nusername = \"librarian\"\npassword = \"s3cret\"\n",
        )
        .expect("read");
        let login = found[0].login().expect("a user to make");
        assert_eq!(login.name(), "librarian");
        assert_eq!(login.password(), "s3cret");
    }

    #[test]
    fn two_apps_on_one_database_ask_for_it_once() {
        let found = stores(
            "[apps.api.database.typeql]\ndatabase = \"library\"\n\n[apps.worker.database.typeql]\ndatabase = \"library\"\n",
        )
        .expect("read");
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn an_app_on_another_server_asks_for_no_node() {
        let found = stores(
            "[apps.main.database.typeql]\naddress = \"typedb.internal:1729\"\ndatabase = \"library\"\n",
        )
        .expect("read");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_user_whose_password_is_read_from_elsewhere_is_not_made() {
        let found = stores(
            "[apps.main.database.typeql]\ndatabase = \"library\"\nusername = \"librarian\"\npassword = \"${file:secrets/typedb}\"\n",
        )
        .expect("read");
        assert_eq!(found[0].database(), "library");
        assert!(found[0].login().is_none());
    }

    #[test]
    fn a_name_that_would_not_be_one_path_segment_is_refused() {
        for section in [
            "database = \"lib/rary\"\n",
            "database = \"1library\"\n",
            "database = \"library\"\nusername = \"a b\"\npassword = \"x\"\n",
        ] {
            let refused = stores(&format!("[apps.main.database.typeql]\n{section}"))
                .expect_err("a name the node cannot be asked for");
            assert_eq!(refused.error_code(), "LOCAL_027", "{section}");
        }
    }
}
