//! [`UnknownMount`]: what an app mounts whose stored name its sources do not tell.

use std::fmt;

use super::StoredNameKind;

/// A marker an app lists in a mount macro, or a whole list, whose stored names could not be
/// told from the sources, with why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UnknownMount {
    /// No function was found that declares the marker.
    NotDeclared {
        kind: StoredNameKind,
        /// The marker as the list writes it.
        path: String,
        /// The marker's own name, the last segment of `path`.
        marker: String,
    },
    /// Functions of several crates declare the marker, under different names.
    DeclaredTwice {
        kind: StoredNameKind,
        /// The marker as the list writes it.
        path: String,
        /// The marker's own name, the last segment of `path`.
        marker: String,
        one: String,
        other: String,
    },
    /// A list that is not markers and one `retired = ["…"]`, so none of its names was read.
    ListNotRead {
        kind: StoredNameKind,
        /// The crate whose list it is.
        krate: String,
        /// What the parser refused.
        problem: String,
    },
}

impl UnknownMount {
    /// The kind of declaration the mount is of.
    pub(crate) fn kind(&self) -> StoredNameKind {
        match self {
            Self::NotDeclared { kind, .. }
            | Self::DeclaredTwice { kind, .. }
            | Self::ListNotRead { kind, .. } => *kind,
        }
    }
}

impl fmt::Display for UnknownMount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mount_macro = self.kind().mount_macro();
        let attribute = self.kind().word();
        match self {
            Self::NotDeclared { path, marker, .. } => write!(
                f,
                "`{path}` in `{mount_macro}!`: no `#[{attribute}]` function was found that \
                 declares `{marker}`"
            ),
            Self::DeclaredTwice {
                path,
                marker,
                one,
                other,
                ..
            } => write!(
                f,
                "`{path}` in `{mount_macro}!`: several `#[{attribute}]` functions declare a \
                 `{marker}`, as `{one}` and as `{other}`"
            ),
            Self::ListNotRead { krate, problem, .. } => write!(
                f,
                "a `{mount_macro}!` list of `{krate}` could not be read: {problem}"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_no_function_declares_is_written_with_its_path_and_its_macro() {
        let unknown = UnknownMount::NotDeclared {
            kind: StoredNameKind::Job,
            path: "domain_shop::jobs::LapseHold".to_owned(),
            marker: "LapseHold".to_owned(),
        };
        assert_eq!(
            unknown.to_string(),
            "`domain_shop::jobs::LapseHold` in `mount_jobs!`: no `#[job]` function was found \
             that declares `LapseHold`"
        );
    }

    #[test]
    fn a_marker_declared_twice_is_written_with_both_names() {
        let unknown = UnknownMount::DeclaredTwice {
            kind: StoredNameKind::Slice,
            path: "Mine".to_owned(),
            marker: "Mine".to_owned(),
            one: "mine".to_owned(),
            other: "theirs".to_owned(),
        };
        assert_eq!(
            unknown.to_string(),
            "`Mine` in `mount_slices!`: several `#[slice]` functions declare a `Mine`, as \
             `mine` and as `theirs`"
        );
    }

    #[test]
    fn a_list_that_was_not_read_is_written_with_its_crate_and_the_problem() {
        let unknown = UnknownMount::ListNotRead {
            kind: StoredNameKind::Projection,
            krate: "www".to_owned(),
            problem: "expected `,`".to_owned(),
        };
        assert_eq!(
            unknown.to_string(),
            "a `mount_projections!` list of `www` could not be read: expected `,`"
        );
    }

    #[test]
    fn an_unknown_mount_is_of_the_kind_its_macro_mounts() {
        let unknown = UnknownMount::ListNotRead {
            kind: StoredNameKind::Slice,
            krate: "www".to_owned(),
            problem: String::new(),
        };
        assert_eq!(unknown.kind(), StoredNameKind::Slice);
    }
}
