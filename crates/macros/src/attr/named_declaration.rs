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

impl fmt::Display for NamedDeclaration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Slice => "slice",
            Self::Projection => "projection",
            Self::Job => "job",
        })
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
}
