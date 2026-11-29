//! [`AppDomains`]: the domain crates one app depends on.

use std::iter::once;

use tracing::debug;

use crate::CliError;
use crate::helpers::DomainCrate;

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

    /// Refuses a feature that one of the domains does not declare.
    ///
    /// # Errors
    /// [`CliError::DomainFeatureMissing`] naming the first crate that lacks one, and the feature.
    pub(crate) fn require(&self, features: &[&str]) -> Result<(), CliError> {
        self.iter().try_for_each(|domain| domain.require(features))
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
    use fundamental::core::Error as _;

    use super::*;
    use crate::helpers::logged;

    fn scaffolded(name: &str) -> DomainCrate {
        DomainCrate::scaffolded_as(name)
    }

    fn shared_and_billing() -> AppDomains {
        AppDomains::from_crates([scaffolded("shared"), scaffolded("billing")]).expect("two domains")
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
            AppDomains::one(DomainCrate::single()).dependencies(2, &[]),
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

    #[test]
    fn a_feature_every_domain_declares_is_not_refused() {
        assert!(shared_and_billing().require(&["server"]).is_ok());
    }

    #[test]
    fn a_feature_one_domain_lacks_is_refused_naming_that_domain() {
        let domains =
            AppDomains::from_crates([scaffolded("shared"), DomainCrate::unread("billing")])
                .expect("two domains");
        let error = domains.require(&["server"]).expect_err("billing lacks it");
        assert!(
            matches!(&error, CliError::DomainFeatureMissing { package, feature }
                if package == "domain_billing" && feature == "server"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_054");
    }
}
