//! The declarations that are stored under a name.

use core::fmt;

/// A declaration known by a stored name, as an error names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NamedDeclaration {
    /// A `#[slice]`.
    Slice,
    /// A `#[projection]`.
    Projection,
    /// A `#[job]`.
    Job,
}

impl NamedDeclaration {
    /// Every declaration.
    pub(crate) const ALL: [Self; 3] = [Self::Slice, Self::Projection, Self::Job];

    /// The word for the declaration: how an error names it, and what its lines of `names.lock`
    /// start with.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Slice => "slice",
            Self::Projection => "projection",
            Self::Job => "job",
        }
    }

    /// The declaration `word` names.
    pub(crate) fn of_word(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|declaration| declaration.word() == word)
    }

    /// The macro that mounts the declaration, without its `!`.
    pub(crate) fn mount_macro(self) -> &'static str {
        match self {
            Self::Slice => "mount_slices",
            Self::Projection => "mount_projections",
            Self::Job => "mount_jobs",
        }
    }
}

impl fmt::Display for NamedDeclaration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slice_is_named_slice() {
        assert_eq!(NamedDeclaration::Slice.to_string(), "slice");
    }

    #[test]
    fn a_projection_is_named_projection() {
        assert_eq!(NamedDeclaration::Projection.to_string(), "projection");
    }

    #[test]
    fn a_job_is_named_job() {
        assert_eq!(NamedDeclaration::Job.to_string(), "job");
    }

    #[test]
    fn each_declaration_is_found_by_its_word() {
        for declaration in NamedDeclaration::ALL {
            assert_eq!(
                NamedDeclaration::of_word(declaration.word()),
                Some(declaration)
            );
        }
    }

    #[test]
    fn another_word_names_no_declaration() {
        assert_eq!(NamedDeclaration::of_word("table"), None);
    }

    #[test]
    fn a_job_is_mounted_by_mount_jobs() {
        assert_eq!(NamedDeclaration::Job.mount_macro(), "mount_jobs");
    }

    #[test]
    fn a_slice_is_mounted_by_mount_slices() {
        assert_eq!(NamedDeclaration::Slice.mount_macro(), "mount_slices");
    }

    #[test]
    fn a_projection_is_mounted_by_mount_projections() {
        assert_eq!(
            NamedDeclaration::Projection.mount_macro(),
            "mount_projections"
        );
    }
}
