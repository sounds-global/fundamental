//! [`AppDomains`]: the domain crates one app depends on.

use std::iter::once;
use std::path::Path;

use tracing::debug;

use crate::CliError;
use crate::helpers::{DomainCargoFeature, DomainContent, DomainCrate, DomainProvision};

/// The domain crates an app depends on, in the order they were chosen: at least one, each once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AppDomains {
    first: DomainCrate,
    rest: Vec<DomainCrate>,
}

impl AppDomains {
    /// The domains of an app that depends on `domain` alone.
    pub(crate) fn one(domain: DomainCrate) -> Self {
        Self {
            first: domain,
            rest: Vec::new(),
        }
    }

    /// The domains of an app that depends on each of `crates`, in their order; `None` for no crate.
    ///
    /// A crate given again is left out, and logged, so no manifest names a dependency twice.
    pub(crate) fn from_crates(crates: impl IntoIterator<Item = DomainCrate>) -> Option<Self> {
        let mut crates = crates.into_iter();
        let mut domains = Self::one(crates.next()?);
        for domain in crates {
            domains.push(domain);
        }
        Some(domains)
    }

    /// The crates `fun new` scaffolds for the domains `names`, in their order, for a test that
    /// needs an app's domains.
    ///
    /// # Panics
    /// If `names` is empty, or one of them is not a domain name.
    #[cfg(test)]
    pub(crate) fn scaffolded_as(names: &[&str]) -> Self {
        Self::from_crates(names.iter().map(|name| DomainCrate::scaffolded_as(name)))
            .expect("at least one domain name")
    }

    /// The domains of an app beside the single crate at `domain/`, for a test that needs them.
    #[cfg(test)]
    pub(crate) fn single() -> Self {
        Self::one(DomainCrate::single())
    }

    /// Adds `domain` after the others, unless the app already depends on that package.
    fn push(&mut self, domain: DomainCrate) {
        if self.iter().any(|held| held.package() == domain.package()) {
            debug!(
                package = domain.package(),
                "left out a domain named twice: the app depends on it once"
            );
        } else {
            self.rest.push(domain);
        }
    }

    /// The first domain chosen: the one `fun new` scaffolds, in the plan of a new project.
    pub(crate) fn first(&self) -> &DomainCrate {
        &self.first
    }

    /// Each domain, in the order chosen.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &DomainCrate> {
        once(&self.first).chain(&self.rest)
    }

    /// What each domain, a crate of the workspace at `root`, lacks to declare `features`, and
    /// the first to hold `first_contents` too, in the order chosen; nothing is written until each
    /// is applied.
    ///
    /// # Errors
    /// What [`DomainProvision::plan`] refuses for the first domain it refuses.
    pub(crate) fn provision(
        &self,
        root: &Path,
        first_contents: &[DomainContent],
        features: &[DomainCargoFeature],
    ) -> Result<Vec<DomainProvision>, CliError> {
        self.with_first_contents(first_contents)
            .map(|(domain, contents)| DomainProvision::plan(root, domain, contents, features))
            .collect()
    }

    /// Each domain, in the order chosen, with what a command asks it to hold: `first_contents`
    /// for the first, where a command's sample lives, and nothing for the rest.
    pub(crate) fn with_first_contents<'a>(
        &'a self,
        first_contents: &'a [DomainContent],
    ) -> impl Iterator<Item = (&'a DomainCrate, &'a [DomainContent])> {
        self.iter().enumerate().map(move |(at, domain)| {
            let contents: &[DomainContent] = if at == 0 { first_contents } else { &[] };
            (domain, contents)
        })
    }

    /// Refuses a domain at `domain/<name>/` that is not a workspace dependency: an app would
    /// depend on it by path under the fixed alias `domain`, not under its own name.
    ///
    /// The single crate at `domain/` is never refused: the old layout keeps the alias.
    ///
    /// # Errors
    /// [`CliError::UndeclaredDomain`] naming the first such crate, with the line that declares it.
    pub(crate) fn require_own_names(&self) -> Result<(), CliError> {
        let nameless =
            |domain: &&DomainCrate| !domain.is_workspace_dependency() && !domain.is_single();
        match self.iter().find(nameless) {
            None => Ok(()),
            Some(undeclared) => {
                debug!(
                    package = undeclared.package(),
                    domains = self.iter().count(),
                    "refused: a domain is not a workspace dependency"
                );
                Err(CliError::UndeclaredDomain {
                    package: undeclared.package().to_owned(),
                    line: undeclared.workspace_dependency(),
                })
            }
        }
    }

    /// One `[dependencies]` line for each domain, in a crate `depth` directories below the
    /// workspace root, each asking for `features`; the lines are separated by a line break.
    pub(crate) fn dependencies(&self, depth: usize, features: &[&str]) -> String {
        self.iter()
            .map(|domain| domain.dependency(depth, features))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// `feature` of each domain as an entry of a member's `[features]` list: `"<key>/<feature>"`.
    pub(crate) fn feature_entries(&self, feature: &str) -> Vec<String> {
        self.iter()
            .map(|domain| format!("\"{}/{feature}\"", domain.dependency_key()))
            .collect()
    }

    /// The Rust path of `item` in each domain, as a comment names them:
    /// `` `domain_a::<item>` or `domain_b::<item>` ``.
    pub(crate) fn paths(&self, item: &str) -> String {
        self.iter()
            .map(|domain| format!("`{}::{item}`", domain.crate_name()))
            .collect::<Vec<_>>()
            .join(" or ")
    }

    /// The package names, separated by a comma, as a line of output lists them.
    pub(crate) fn packages(&self) -> String {
        self.iter()
            .map(DomainCrate::package)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::logged;

    fn scaffolded(name: &str) -> DomainCrate {
        DomainCrate::scaffolded_as(name)
    }

    fn shared_and_billing() -> AppDomains {
        AppDomains::scaffolded_as(&["shared", "billing"])
    }

    #[test]
    fn only_the_first_domain_holds_the_first_contents() {
        let domains = shared_and_billing();
        let held: Vec<_> = domains
            .with_first_contents(&[DomainContent::Events])
            .map(|(domain, contents)| (domain.package(), contents.to_vec()))
            .collect();
        assert_eq!(
            held,
            [
                ("domain_shared", vec![DomainContent::Events]),
                ("domain_billing", vec![])
            ]
        );
    }

    /// The crate at `domain/billing` of a workspace that does not declare it: read, so it would be
    /// depended on by path under the alias `domain`.
    fn undeclared_billing() -> (TempDir, DomainCrate) {
        let root = TempDir::new().expect("a workspace");
        let dir = root.path().join("domain/billing");
        fs::create_dir_all(&dir).expect("its directory");
        fs::write(root.path().join("Cargo.toml"), "[workspace]\n").expect("the workspace");
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"domain_billing\"\n",
        )
        .expect("its manifest");
        let billing = DomainCrate::read(root.path(), &dir).expect("read");
        (root, billing)
    }

    #[test]
    fn the_scaffolded_domains_are_one_crate_for_each_name_in_order() {
        assert_eq!(
            Some(AppDomains::scaffolded_as(&["shared", "billing"])),
            AppDomains::from_crates([scaffolded("shared"), scaffolded("billing")])
        );
    }

    #[test]
    fn several_workspace_dependencies_are_each_named_apart() {
        assert!(shared_and_billing().require_own_names().is_ok());
    }

    #[test]
    fn the_single_domain_keeps_its_alias() {
        assert!(AppDomains::single().require_own_names().is_ok());
    }

    #[test]
    fn one_undeclared_domain_chosen_alone_is_refused_with_the_line_that_declares_it() {
        let (_root, billing) = undeclared_billing();
        let error = AppDomains::one(billing)
            .require_own_names()
            .expect_err("billing has no own name");
        assert!(
            matches!(&error, CliError::UndeclaredDomain { package, line }
                if package == "domain_billing"
                    && line == "domain_billing = { path = \"domain/billing\" }"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_089");
    }

    #[test]
    fn an_undeclared_domain_among_several_is_refused_with_the_line_that_declares_it() {
        let (_root, billing) = undeclared_billing();
        let domains = AppDomains::from_crates([scaffolded("shared"), billing]).expect("two");
        let error = domains
            .require_own_names()
            .expect_err("billing has no own name");
        assert!(
            matches!(&error, CliError::UndeclaredDomain { package, line }
                if package == "domain_billing"
                    && line == "domain_billing = { path = \"domain/billing\" }"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_089");
        assert_eq!(error.http_status_code(), 400);
    }

    #[test]
    fn an_undeclared_domain_among_several_is_logged_as_the_refusal() {
        let (_root, billing) = undeclared_billing();
        let domains = AppDomains::from_crates([scaffolded("shared"), billing]).expect("two");
        let (_refused, logs) = logged(|| domains.require_own_names());
        assert!(logs.contains("is not a workspace dependency"), "{logs}");
        assert!(logs.contains("package=\"domain_billing\""), "{logs}");
    }

    #[test]
    fn one_domain_is_the_first_and_the_only_one() {
        let domains = AppDomains::one(scaffolded("shop"));
        assert_eq!(domains.first(), &scaffolded("shop"));
        assert_eq!(domains.iter().count(), 1);
    }

    #[test]
    fn no_crate_makes_no_domains() {
        assert_eq!(AppDomains::from_crates([]), None);
    }

    #[test]
    fn the_domains_keep_the_order_they_were_chosen_in() {
        assert_eq!(
            shared_and_billing().packages(),
            "domain_shared, domain_billing"
        );
    }

    #[test]
    fn a_domain_named_twice_is_held_once() {
        let domains = AppDomains::from_crates([
            scaffolded("shared"),
            scaffolded("billing"),
            scaffolded("shared"),
        ])
        .expect("two domains");
        assert_eq!(domains, shared_and_billing());
    }

    #[test]
    fn a_domain_named_twice_is_logged_as_left_out() {
        let (_domains, logs) =
            logged(|| AppDomains::from_crates([scaffolded("shared"), scaffolded("shared")]));
        assert!(logs.contains("left out a domain named twice"), "{logs}");
        assert!(logs.contains("package=\"domain_shared\""), "{logs}");
    }

    #[test]
    fn each_domain_gets_its_own_dependency_line() {
        assert_eq!(
            shared_and_billing().dependencies(2, &["server"]),
            "domain_shared = { workspace = true, features = [\"server\"] }\n\
             domain_billing = { workspace = true, features = [\"server\"] }"
        );
    }

    #[test]
    fn the_single_domain_keeps_its_one_path_dependency_line() {
        assert_eq!(
            AppDomains::single().dependencies(2, &[]),
            "domain = { path = \"../../domain\" }"
        );
    }

    #[test]
    fn a_feature_is_listed_under_the_key_of_each_domain() {
        assert_eq!(
            shared_and_billing().feature_entries("server"),
            ["\"domain_shared/server\"", "\"domain_billing/server\""]
        );
    }

    #[test]
    fn a_comment_names_an_item_of_one_domain_by_its_path() {
        assert_eq!(
            AppDomains::one(scaffolded("shop")).paths("<Action>"),
            "`domain_shop::<Action>`"
        );
    }

    #[test]
    fn a_comment_names_an_item_in_each_of_several_domains() {
        assert_eq!(
            shared_and_billing().paths("<Action>"),
            "`domain_shared::<Action>` or `domain_billing::<Action>`"
        );
    }
}
