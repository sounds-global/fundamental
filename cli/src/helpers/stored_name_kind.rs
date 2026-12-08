//! [`StoredNameKind`]: the kinds of declaration an app mounts under a stored name.

use std::fmt;

/// A kind of declaration that is stored under a name: pending jobs under a job's, a device's
/// rows under a slice's or a projection's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum StoredNameKind {
    /// A `#[job]`, mounted by `mount_jobs!`.
    Job,
    /// A `#[projection]`, mounted by `mount_projections!`.
    Projection,
    /// A `#[slice]`, mounted by `mount_slices!`.
    Slice,
}

impl StoredNameKind {
    /// Every kind.
    pub(crate) const ALL: [Self; 3] = [Self::Job, Self::Projection, Self::Slice];

    /// The word for the kind: what a line of `names.lock` starts with, and the attribute that
    /// declares one.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Job => "job",
            Self::Projection => "projection",
            Self::Slice => "slice",
        }
    }

    /// The macro that mounts the kind.
    pub(crate) fn mount_macro(self) -> &'static str {
        match self {
            Self::Job => "mount_jobs",
            Self::Projection => "mount_projections",
            Self::Slice => "mount_slices",
        }
    }

    /// The kind `word` names.
    pub(crate) fn of_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }

    /// The kind the macro `name` mounts.
    pub(crate) fn of_mount_macro(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.mount_macro() == name)
    }
}

impl fmt::Display for StoredNameKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_is_found_by_its_word_and_by_its_mount_macro() {
        for kind in StoredNameKind::ALL {
            assert_eq!(StoredNameKind::of_word(kind.word()), Some(kind));
            assert_eq!(
                StoredNameKind::of_mount_macro(kind.mount_macro()),
                Some(kind)
            );
        }
    }

    #[test]
    fn another_word_or_macro_names_no_kind() {
        assert_eq!(StoredNameKind::of_word("table"), None);
        assert_eq!(StoredNameKind::of_mount_macro("mount_actions"), None);
        assert_eq!(StoredNameKind::of_mount_macro("mount_device_slices"), None);
    }

    #[test]
    fn a_kind_is_written_as_its_word() {
        assert_eq!(StoredNameKind::Projection.to_string(), "projection");
    }
}
