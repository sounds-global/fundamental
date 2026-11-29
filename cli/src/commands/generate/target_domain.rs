//! [`target_domain`]: the domain crate a `fun generate` subcommand writes into.

use console::user_attended;

use crate::CliResult;
use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};
use crate::helpers::{DomainCrate, Project};

/// The domain crate a generator writes into, read: `--domain`, else the project's only domain,
/// else a select at a terminal.
///
/// Every generator resolves its domain here, so whether the run may ask is decided once: it may
/// when a person attends it. The span is [`PlanResolver::domain_crate`]'s, which carries the
/// flag and that decision.
///
/// # Errors
/// [`CliError::NoDomainCrate`](crate::CliError::NoDomainCrate) (`CLI_052`) in a project with no
/// domain, [`CliError::UnknownDomain`](crate::CliError::UnknownDomain) (`CLI_087`) for a
/// `--domain` that names none, [`CliError::AmbiguousDomainCrate`](crate::CliError::AmbiguousDomainCrate)
/// (`CLI_053`) for several domains and no flag in an unattended run,
/// [`CliError::PromptFailed`](crate::CliError::PromptFailed) when the select cannot run, and
/// [`CliError::FileIo`](crate::CliError::FileIo) or [`CliError::TomlSyntax`](crate::CliError::TomlSyntax)
/// when the crate's `Cargo.toml` cannot be read or is not valid TOML, and
/// [`CliError::TomlParse`](crate::CliError::TomlParse) when it names no package.
pub(super) fn target_domain(
    prompts: &ScaffoldPrompts,
    project: &Project,
    flag: Option<&str>,
) -> CliResult<DomainCrate> {
    PlanResolver::new(prompts, user_attended()).domain_crate(flag, project)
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
    fn the_only_domain_is_the_target_without_a_flag() {
        let shop = ShopProject::new();
        let domain = target_domain(&prompts(), shop.project(), None).expect("the only domain");
        assert_eq!(domain.package(), "domain_shop");
    }

    #[test]
    fn the_domain_the_flag_names_is_the_target() {
        let shop = ShopProject::new();
        shop.put(
            "domain/billing/Cargo.toml",
            "[package]\nname = \"domain_billing\"\n",
        );
        let domain = target_domain(&prompts(), shop.project(), Some("billing")).expect("billing");
        assert_eq!(domain.package(), "domain_billing");
    }

    #[test]
    fn a_flag_that_names_no_domain_is_refused() {
        let shop = ShopProject::new();
        let error = target_domain(&prompts(), shop.project(), Some("typo")).expect_err("no typo");
        assert!(
            matches!(&error, CliError::UnknownDomain { name, .. } if name == "typo"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_087");
    }

    #[test]
    fn resolving_the_target_is_a_span_naming_the_flag() {
        let shop = ShopProject::new();
        let (_domain, logs) = logged(|| target_domain(&prompts(), shop.project(), Some("shop")));
        assert!(logs.contains("domain_crate{domain=\"shop\""), "{logs}");
    }
}
