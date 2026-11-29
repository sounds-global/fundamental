//! [`ServingApps`]: the project's apps, as a generator chooses which of them serve a new item.

use tracing::{debug, instrument, warn};

use crate::helpers::{CrateManifest, DomainCrate, Project};
use crate::{CliError, CliResult};

/// The project's apps, each with whether it depends on the domain a generator writes into and
/// whether it has a surface that serves what the generator makes.
#[derive(Debug)]
pub(crate) struct ServingApps {
    /// The domain's package, as a refusal names it.
    package: String,
    apps: Vec<ServingApp>,
}

#[derive(Debug)]
struct ServingApp {
    name: String,
    /// Whether its manifest names the domain, or why the manifest could not be read.
    depends: Result<bool, CliError>,
    serves: bool,
}

impl ServingApp {
    /// Whether its manifest could be read and names the domain.
    fn depends(&self) -> bool {
        matches!(self.depends, Ok(true))
    }
}

impl ServingApps {
    /// Each of `apps`, read from its `Cargo.toml` for a dependency on `domain`, with `serves`
    /// answering whether it has a surface that serves the item.
    ///
    /// An app whose manifest cannot be read is not offered, which is logged with the cause; the
    /// cause is kept, and is the refusal when the app is named.
    #[instrument(skip(project, apps, serves), fields(package = domain.package(), apps = apps.len()))]
    pub(crate) fn read(
        project: &Project,
        apps: &[String],
        domain: &DomainCrate,
        serves: impl Fn(&str) -> bool,
    ) -> Self {
        let key = domain.dependency_key();
        let apps = apps
            .iter()
            .map(|app| {
                let path = project.app_dir(app).join("Cargo.toml");
                let depends = CrateManifest::load(&path)
                    .inspect_err(|error| {
                        warn!(app, path = %path.display(), ?error, "app manifest unreadable; the app is not offered, and is refused if named");
                    })
                    .map(|manifest| manifest.dependency_names().iter().any(|name| name == key));
                let serves = serves(app);
                debug!(app, depends = ?depends.as_ref().ok(), serves, "read whether the app can serve the item");
                ServingApp {
                    name: app.clone(),
                    depends,
                    serves,
                }
            })
            .collect();
        Self {
            package: domain.package().to_owned(),
            apps,
        }
    }

    /// The apps given as `(name, depends, serves)`, for a test.
    #[cfg(test)]
    pub(crate) fn of(package: &str, apps: &[(&str, bool, bool)]) -> Self {
        Self {
            package: package.to_owned(),
            apps: apps
                .iter()
                .map(|&(name, depends, serves)| ServingApp {
                    name: name.to_owned(),
                    depends: Ok(depends),
                    serves,
                })
                .collect(),
        }
    }

    /// Every app's name, in the project's order.
    pub(crate) fn names(&self) -> Vec<String> {
        self.apps.iter().map(|app| app.name.clone()).collect()
    }

    /// The apps a prompt offers: those that depend on the domain and have a surface that
    /// serves the item.
    pub(crate) fn offered(&self) -> Vec<String> {
        self.apps
            .iter()
            .filter(|app| app.depends() && app.serves)
            .map(|app| app.name.clone())
            .collect()
    }

    /// `chosen`, once each depends on the domain.
    ///
    /// # Errors
    /// For the first of `chosen` that does not depend on it, [`CliError::AppWithoutDomain`], or
    /// the error its manifest could not be read with.
    pub(crate) fn require_depending(self, chosen: Vec<String>) -> CliResult<Vec<String>> {
        let lacking = chosen.iter().find(|name| {
            !self
                .apps
                .iter()
                .any(|app| app.name == **name && app.depends())
        });
        match lacking {
            None => Ok(chosen),
            Some(app) => Err(self.refusal(app)),
        }
    }

    /// Why the app `app` is refused: the error its manifest could not be read with, else
    /// [`CliError::AppWithoutDomain`]; logged either way.
    fn refusal(self, app: &str) -> CliError {
        let unreadable = self
            .apps
            .into_iter()
            .find(|serving| serving.name == app)
            .and_then(|serving| serving.depends.err());
        let why = if unreadable.is_some() {
            "its manifest cannot be read"
        } else {
            "it does not depend on the domain"
        };
        debug!(app, package = self.package, why, "refused the app");
        unreadable.unwrap_or_else(|| CliError::AppWithoutDomain {
            app: app.to_owned(),
            package: self.package,
        })
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;
    use crate::helpers::{ShopProject, logged};

    fn shop() -> DomainCrate {
        DomainCrate::scaffolded_as("shop")
    }

    #[test]
    fn an_app_that_names_the_domain_in_its_manifest_depends_on_it() {
        let project = ShopProject::new();
        let apps = ServingApps::read(project.project(), &["www".to_owned()], &shop(), |_| true);
        assert_eq!(apps.offered(), ["www"]);
    }

    #[test]
    fn an_app_without_a_serving_surface_is_not_offered() {
        let project = ShopProject::new();
        let apps = ServingApps::read(project.project(), &["www".to_owned()], &shop(), |_| false);
        assert!(apps.offered().is_empty());
        assert_eq!(
            apps.require_depending(vec!["www".to_owned()]).unwrap(),
            ["www"]
        );
    }

    #[test]
    fn an_app_whose_manifest_cannot_be_read_is_not_offered_and_says_why() {
        let project = ShopProject::new();
        project.remove("apps/www/Cargo.toml");
        let (apps, logs) =
            logged(|| ServingApps::read(project.project(), &["www".to_owned()], &shop(), |_| true));
        assert!(
            logs.contains("WARN") && logs.contains("app manifest unreadable"),
            "{logs}"
        );
        assert!(apps.offered().is_empty());
    }

    #[test]
    fn an_app_named_whose_manifest_cannot_be_read_is_refused_with_the_read_error() {
        let project = ShopProject::new();
        project.remove("apps/www/Cargo.toml");
        let apps = ServingApps::read(project.project(), &["www".to_owned()], &shop(), |_| true);
        let err = apps.require_depending(vec!["www".to_owned()]).unwrap_err();
        assert!(
            matches!(&err, CliError::FileIo { path, .. } if path.ends_with("Cargo.toml")),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_102");
    }

    #[test]
    fn an_app_named_whose_manifest_is_not_toml_is_refused_with_the_parse_error() {
        let project = ShopProject::new();
        project.put("apps/www/Cargo.toml", "[package\n");
        let apps = ServingApps::read(project.project(), &["www".to_owned()], &shop(), |_| true);
        let err = apps.require_depending(vec!["www".to_owned()]).unwrap_err();
        assert!(matches!(&err, CliError::TomlSyntax { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_103");
    }

    #[test]
    fn an_app_named_that_does_not_depend_on_the_domain_is_refused() {
        let project = ShopProject::new();
        project.put("apps/www/Cargo.toml", "[package]\nname = \"www\"\n");
        let apps = ServingApps::read(project.project(), &["www".to_owned()], &shop(), |_| true);
        let err = apps.require_depending(vec!["www".to_owned()]).unwrap_err();
        assert!(
            matches!(&err, CliError::AppWithoutDomain { app, package } if app == "www" && package == "domain_shop"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_094");
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn a_refusal_is_logged_with_why() {
        let project = ShopProject::new();
        project.remove("apps/www/Cargo.toml");
        let apps = ServingApps::read(project.project(), &["www".to_owned()], &shop(), |_| true);
        let (_err, logs) = logged(|| apps.require_depending(vec!["www".to_owned()]));
        assert!(
            logs.contains("refused the app")
                && logs.contains("app=\"www\"")
                && logs.contains("why=\"its manifest cannot be read\""),
            "{logs}"
        );
    }
}
