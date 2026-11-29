//! [`DomainListing`]: the domain crates of one project by name, and the choice of one among them.

use std::path::PathBuf;

use tracing::{debug, instrument};

use super::DomainEntry;
use crate::CliError;

/// The listing [`Project::domain_crates`](super::Project::domain_crates) reads, sorted by name.
///
/// It keeps the project's `domain/` directory beside its entries, so [`Self::pick`] can only ever
/// answer for the project the listing was read from.
#[derive(Debug, Clone)]
pub(crate) struct DomainListing {
    /// The project's `domain/` directory, whether or not it exists.
    root: PathBuf,
    entries: Vec<DomainEntry>,
}

impl DomainListing {
    /// The listing of the crates found under `root`, sorted here by name.
    pub(super) fn new(root: PathBuf, mut entries: Vec<DomainEntry>) -> Self {
        entries.sort_by(|a, b| a.name().cmp(b.name()));
        Self { root, entries }
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// The entry at `index`, in name order: the position a select over [`Self::names`] answers with.
    pub(crate) fn get(&self, index: usize) -> Option<&DomainEntry> {
        self.entries.get(index)
    }

    /// The entries, in name order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &DomainEntry> {
        self.entries.iter()
    }

    /// The names `--domain` takes, sorted.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(DomainEntry::name)
    }

    /// The `wanted` domain, or the project's only one when none is named.
    ///
    /// # Errors
    /// [`CliError::NoDomainCrate`] when the project has none, [`CliError::UnknownDomain`] when
    /// `wanted` names none of them, [`CliError::AmbiguousDomainCrate`] for several unnamed.
    #[instrument(skip(self), fields(domains = self.entries.len()))]
    pub(crate) fn pick(&self, wanted: Option<&str>) -> Result<&DomainEntry, CliError> {
        match (wanted, self.entries.as_slice()) {
            (_, []) => Err(self.none()),
            (None, [only]) => Ok(picked(only, PickedBy::Only)),
            (None, _) => Err(self.several_unnamed()),
            (Some(name), entries) => entries
                .iter()
                .find(|entry| entry.name() == name)
                .map(|found| picked(found, PickedBy::Name))
                .ok_or_else(|| self.unknown(name)),
        }
    }

    fn none(&self) -> CliError {
        debug!(root = %self.root.display(), "refused: the project has no domain crate");
        CliError::NoDomainCrate {
            domain: self.root.display().to_string(),
        }
    }

    fn several_unnamed(&self) -> CliError {
        let domains = self.name_list();
        debug!(domains, "refused: several domains and none named");
        CliError::AmbiguousDomainCrate { crates: domains }
    }

    fn unknown(&self, name: &str) -> CliError {
        let domains = self.name_list();
        debug!(name, domains, "refused: no domain has that name");
        CliError::UnknownDomain {
            name: name.to_string(),
            domains,
        }
    }

    fn name_list(&self) -> String {
        self.names().collect::<Vec<_>>().join(", ")
    }
}

/// `entry`, logged with the branch that picked it.
fn picked(entry: &DomainEntry, by: PickedBy) -> &DomainEntry {
    debug!(
        domain = entry.name(),
        dir = %entry.dir().display(),
        branch = by.as_str(),
        "domain picked"
    );
    entry
}

/// The branch of [`DomainListing::pick`] that answered with a domain.
#[derive(Debug, Clone, Copy)]
enum PickedBy {
    /// `--domain` named it.
    Name,
    /// No name was given and the project has only this one.
    Only,
}

impl PickedBy {
    /// The value of the `branch` field on the `domain picked` event.
    fn as_str(self) -> &'static str {
        match self {
            Self::Name => "named",
            Self::Only => "only",
        }
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;
    use crate::helpers::logged;

    fn listing(names: &[&str]) -> DomainListing {
        let root = PathBuf::from("/p/domain");
        let entries = names
            .iter()
            .map(|name| DomainEntry::new(*name, root.join(name)))
            .collect();
        DomainListing::new(root, entries)
    }

    #[test]
    fn a_listing_is_sorted_by_name() {
        let crates = listing(&["shared", "billing"]);
        assert_eq!(crates.names().collect::<Vec<_>>(), ["billing", "shared"]);
    }

    #[test]
    fn len_counts_the_domains() {
        assert_eq!(listing(&["shared", "billing"]).len(), 2);
    }

    #[test]
    fn len_of_a_project_without_a_domain_is_zero() {
        assert_eq!(listing(&[]).len(), 0);
    }

    #[test]
    fn get_answers_the_entry_at_a_position_in_name_order() {
        let crates = listing(&["shared", "billing"]);
        assert_eq!(crates.get(1).map(DomainEntry::name), Some("shared"));
    }

    #[test]
    fn get_past_the_last_entry_is_none() {
        assert!(listing(&["shared", "billing"]).get(2).is_none());
    }

    #[test]
    fn pick_finds_the_named_domain() {
        let crates = listing(&["billing", "shared"]);
        let found = crates.pick(Some("shared")).unwrap();
        assert_eq!(found, &DomainEntry::new("shared", "/p/domain/shared"));
    }

    #[test]
    fn pick_falls_back_to_the_only_domain() {
        let crates = listing(&["shared"]);
        assert_eq!(crates.pick(None).unwrap().name(), "shared");
    }

    #[test]
    fn pick_refuses_several_domains_unnamed() {
        let err = listing(&["billing", "shared"]).pick(None).unwrap_err();
        assert!(
            matches!(&err, CliError::AmbiguousDomainCrate { crates } if crates == "billing, shared")
        );
        assert_eq!(err.error_code(), "CLI_053");
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn pick_refuses_a_name_that_is_no_domain() {
        let err = listing(&["domain"]).pick(Some("typo")).unwrap_err();
        assert!(
            matches!(&err, CliError::UnknownDomain { name, domains } if name == "typo" && domains == "domain")
        );
        assert_eq!(err.error_code(), "CLI_087");
        assert_eq!(err.http_status_code(), 400);
        assert!(!err.to_string().contains("several"), "{err}");
    }

    #[test]
    fn pick_refuses_when_there_is_no_domain() {
        let err = listing(&[]).pick(Some("shared")).unwrap_err();
        assert!(matches!(&err, CliError::NoDomainCrate { domain } if domain == "/p/domain"));
        assert_eq!(err.error_code(), "CLI_052");
    }

    #[test]
    fn pick_spans_its_inputs_and_logs_the_by_name_branch() {
        let crates = listing(&["billing", "shared"]);
        let ((), text) = logged(|| {
            crates.pick(Some("shared")).unwrap();
        });
        assert!(text.contains("pick{"), "{text}");
        assert!(text.contains("wanted=Some(\"shared\")"), "{text}");
        assert!(text.contains("domains=2"), "{text}");
        assert!(text.contains("domain picked"), "{text}");
        assert!(text.contains("domain=\"shared\""), "{text}");
        assert!(text.contains("dir=/p/domain/shared"), "{text}");
        assert!(text.contains("branch=\"named\""), "{text}");
    }

    #[test]
    fn pick_logs_the_fallback_to_the_only_domain() {
        let crates = listing(&["shared"]);
        let ((), text) = logged(|| {
            crates.pick(None).unwrap();
        });
        assert!(text.contains("wanted=None"), "{text}");
        assert!(text.contains("domain=\"shared\""), "{text}");
        assert!(text.contains("branch=\"only\""), "{text}");
    }

    #[test]
    fn pick_logs_the_refusal_of_a_project_without_a_domain() {
        let ((), text) = logged(|| {
            listing(&[]).pick(None).unwrap_err();
        });
        assert!(text.contains("the project has no domain crate"), "{text}");
        assert!(text.contains("root=/p/domain"), "{text}");
    }

    #[test]
    fn pick_logs_the_refusal_of_several_domains_unnamed() {
        let ((), text) = logged(|| {
            listing(&["billing", "shared"]).pick(None).unwrap_err();
        });
        assert!(text.contains("several domains and none named"), "{text}");
        assert!(text.contains("domains=\"billing, shared\""), "{text}");
    }

    #[test]
    fn pick_logs_the_refusal_of_a_name_that_is_no_domain() {
        let ((), text) = logged(|| {
            listing(&["billing"]).pick(Some("typo")).unwrap_err();
        });
        assert!(text.contains("no domain has that name"), "{text}");
        assert!(text.contains("name=\"typo\""), "{text}");
    }
}
