//! [`DomainListing`]: the domain crates of one project by name, and the choice of one among them.

use std::ffi::OsStr;
use std::fs::{DirEntry, read_dir};
use std::io::{Error as IoError, ErrorKind};
use std::path::{Path, PathBuf};

use tracing::{debug, instrument, warn};

use super::DomainEntry;
use crate::CliError;

/// The domain crates [`Project::domain_crates`](super::Project::domain_crates) lists, sorted by name.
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
    fn new(root: PathBuf, mut entries: Vec<DomainEntry>) -> Self {
        entries.sort_by(|a, b| a.name().cmp(b.name()));
        Self { root, entries }
    }

    /// The listing read from `domain`, a project's `domain/` directory: itself the one crate, or
    /// a directory holding one crate for each `<name>/`.
    ///
    /// Reading is never an error: what cannot be read is left out and logged with its cause, a
    /// missing `domain/` at `debug` and every other failure at `warn`. The caller's span names
    /// the project.
    pub(super) fn read(domain: PathBuf) -> Self {
        if domain.join("Cargo.toml").is_file() {
            return single_crate_listing(domain);
        }
        let crates = match read_dir(&domain) {
            Ok(entries) => entries
                .filter_map(|entry| listed_domain(&domain, entry))
                .collect(),
            Err(cause) => {
                log_unlisted_domain_dir(&domain, &cause);
                Vec::new()
            }
        };
        Self::new(domain, crates)
    }

    /// How many domains the project has.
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

/// The listing of the single-crate shape: `domain/` is itself the one domain crate.
fn single_crate_listing(domain: PathBuf) -> DomainListing {
    debug!(domain = %domain.display(), "domain/ is itself the one domain crate");
    let only = DomainEntry::new("domain", domain.clone());
    DomainListing::new(domain, vec![only])
}

/// Logs why `domain/` lists no crate: missing at `debug`, any other failure at `warn`.
fn log_unlisted_domain_dir(domain: &Path, cause: &IoError) {
    if cause.kind() == ErrorKind::NotFound {
        log_missing_domain_dir(domain, cause);
    } else {
        log_unreadable_domain_dir(domain, cause);
    }
}

fn log_missing_domain_dir(domain: &Path, cause: &IoError) {
    debug!(domain = %domain.display(), %cause, "no domain directory");
}

fn log_unreadable_domain_dir(domain: &Path, cause: &IoError) {
    warn!(
        domain = %domain.display(),
        %cause,
        "the domain directory cannot be read: listing no domain"
    );
}

/// The domain crate one entry of `domain/` is, or `None` with the reason it is left out logged.
fn listed_domain(domain: &Path, entry: Result<DirEntry, IoError>) -> Option<DomainEntry> {
    let path = readable_entry(domain, entry)?;
    if !holds_a_crate(&path) {
        return None;
    }
    let name = utf8_dir_name(&path)?;
    Some(DomainEntry::new(name, path))
}

/// The path of an entry of `domain/`, or `None` with the read failure logged.
fn readable_entry(domain: &Path, entry: Result<DirEntry, IoError>) -> Option<PathBuf> {
    match entry {
        Ok(entry) => Some(entry.path()),
        Err(cause) => {
            warn!(
                domain = %domain.display(),
                %cause,
                "left out an entry of the domain directory that cannot be read"
            );
            None
        }
    }
}

/// Whether `path` holds a `Cargo.toml`, logging the path that does not.
fn holds_a_crate(path: &Path) -> bool {
    let is_crate = path.join("Cargo.toml").is_file();
    if !is_crate {
        debug!(path = %path.display(), "left out: no Cargo.toml, so not a domain crate");
    }
    is_crate
}

/// The directory name of the crate at `path`, or `None` with the path logged when it is not UTF-8.
fn utf8_dir_name(path: &Path) -> Option<String> {
    let name = path.file_name().and_then(OsStr::to_str);
    if name.is_none() {
        warn!(
            path = %path.display(),
            "left out a domain crate whose directory name is not UTF-8, so `--domain` cannot name it"
        );
    }
    name.map(str::to_string)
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

    use std::fs;

    use super::*;
    use crate::helpers::{DomainsProject, logged};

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

    /// The listing read from the `domain/` directory of `fixture`.
    fn read_from(fixture: &DomainsProject) -> DomainListing {
        DomainListing::read(fixture.path("domain"))
    }

    #[test]
    fn reading_lists_no_domain_without_a_domain_directory() {
        assert_eq!(read_from(&DomainsProject::new(&[])).len(), 0);
    }

    #[test]
    fn reading_logs_a_missing_domain_directory_without_a_warning() {
        let fixture = DomainsProject::new(&[]);
        let ((), text) = logged(|| {
            read_from(&fixture);
        });
        assert!(text.contains("no domain directory"), "{text}");
        assert!(!text.contains("WARN"), "{text}");
    }

    #[test]
    fn reading_takes_the_single_crate_shape_as_the_one_domain() {
        let fixture = DomainsProject::new(&[]);
        fs::create_dir_all(fixture.path("domain")).unwrap();
        fs::write(fixture.path("domain/Cargo.toml"), "[package]\n").unwrap();
        let crates = read_from(&fixture);
        assert_eq!(
            crates.pick(None).unwrap(),
            &DomainEntry::new("domain", fixture.path("domain"))
        );
    }

    #[test]
    fn reading_takes_the_many_crate_shape_sorted_by_name() {
        let fixture = DomainsProject::new(&["shared", "layer1", "layer0"]);
        let crates = read_from(&fixture);
        assert_eq!(
            crates.names().collect::<Vec<_>>(),
            ["layer0", "layer1", "shared"]
        );
    }

    #[test]
    fn reading_gives_each_crate_its_directory() {
        let fixture = DomainsProject::new(&["layer0", "layer1"]);
        let crates = read_from(&fixture);
        assert_eq!(
            crates.pick(Some("layer1")).unwrap().dir(),
            fixture.path("domain/layer1")
        );
    }

    #[test]
    fn reading_leaves_out_a_directory_without_a_cargo_toml() {
        let fixture = DomainsProject::new(&["shared"]);
        fs::create_dir_all(fixture.path("domain/not_a_crate")).unwrap();
        let crates = read_from(&fixture);
        assert_eq!(crates.names().collect::<Vec<_>>(), ["shared"]);
    }

    #[test]
    fn reading_logs_the_directory_it_leaves_out_for_having_no_cargo_toml() {
        let fixture = DomainsProject::new(&["shared"]);
        let left_out = fixture.path("domain/not_a_crate");
        fs::create_dir_all(&left_out).unwrap();
        let ((), text) = logged(|| {
            read_from(&fixture);
        });
        assert!(text.contains("left out: no Cargo.toml"), "{text}");
        assert!(
            text.contains(&format!("path={}", left_out.display())),
            "{text}"
        );
    }

    #[test]
    fn reading_lists_no_domain_when_the_directory_cannot_be_read() {
        let fixture = DomainsProject::new(&[]);
        fs::write(fixture.path("domain"), "a file, not a directory").unwrap();
        assert_eq!(read_from(&fixture).len(), 0);
    }

    #[test]
    fn reading_warns_with_the_cause_when_the_directory_cannot_be_read() {
        let fixture = DomainsProject::new(&[]);
        let domain = fixture.path("domain");
        fs::write(&domain, "a file, not a directory").unwrap();
        let ((), text) = logged(|| {
            read_from(&fixture);
        });
        assert!(text.contains("WARN"), "{text}");
        assert!(
            text.contains("the domain directory cannot be read"),
            "{text}"
        );
        assert!(text.contains("cause="), "{text}");
        assert!(
            text.contains(&format!("domain={}", domain.display())),
            "{text}"
        );
        assert!(!text.contains("no domain directory"), "{text}");
    }

    #[test]
    fn an_unreadable_entry_of_the_domain_directory_is_left_out() {
        let failed = Err(IoError::other("entry went away"));
        assert_eq!(listed_domain(Path::new("/p/domain"), failed), None);
    }

    #[test]
    fn an_unreadable_entry_of_the_domain_directory_is_warned_with_its_cause() {
        let ((), text) = logged(|| {
            listed_domain(
                Path::new("/p/domain"),
                Err(IoError::other("entry went away")),
            );
        });
        assert!(text.contains("WARN"), "{text}");
        assert!(text.contains("cannot be read"), "{text}");
        assert!(text.contains("cause=entry went away"), "{text}");
        assert!(text.contains("domain=/p/domain"), "{text}");
    }

    /// A project with the domain `shared` and one whose directory name is not UTF-8.
    #[cfg(target_os = "linux")]
    fn project_with_a_non_utf8_domain() -> DomainsProject {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let fixture = DomainsProject::new(&["shared"]);
        let dir = fixture
            .path("domain")
            .join(OsString::from_vec(vec![b'b', 0xff, b'd']));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
        fixture
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reading_leaves_out_a_crate_whose_directory_name_is_not_utf8() {
        let fixture = project_with_a_non_utf8_domain();
        let crates = read_from(&fixture);
        assert_eq!(crates.names().collect::<Vec<_>>(), ["shared"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reading_warns_of_a_crate_whose_directory_name_is_not_utf8() {
        let fixture = project_with_a_non_utf8_domain();
        let ((), text) = logged(|| {
            read_from(&fixture);
        });
        assert!(text.contains("WARN"), "{text}");
        assert!(text.contains("directory name is not UTF-8"), "{text}");
        assert!(text.contains("path="), "{text}");
    }
}
