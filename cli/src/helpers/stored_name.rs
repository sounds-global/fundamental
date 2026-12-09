//! [`StoredName`]: one name an app mounts, with the kind of declaration it names.

use std::fmt;

use fundamental_stored_names::names_lock;

use super::StoredNameKind;

/// The stored name of a mounted job, slice or projection, ordered by kind and then by name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct StoredName {
    pub(crate) kind: StoredNameKind,
    pub(crate) name: String,
}

impl StoredName {
    pub(crate) fn new(kind: StoredNameKind, name: impl Into<String>) -> Self {
        Self {
            kind,
            name: name.into(),
        }
    }

    /// The name as its line of `names.lock`, without the line end.
    pub(crate) fn line(&self) -> String {
        names_lock::line(self.kind, &self.name)
    }
}

impl fmt::Display for StoredName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} `{}`", self.kind, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_its_kind_and_itself_on_a_line() {
        let name = StoredName::new(StoredNameKind::Job, "lapse_hold");
        assert_eq!(name.line(), "job lapse_hold");
        assert_eq!(name.to_string(), "job `lapse_hold`");
    }

    #[test]
    fn names_are_ordered_by_kind_then_by_name() {
        let mut names = [
            StoredName::new(StoredNameKind::Slice, "mine"),
            StoredName::new(StoredNameKind::Job, "send_reminder"),
            StoredName::new(StoredNameKind::Job, "lapse_hold"),
        ];
        names.sort();
        let lines: Vec<String> = names.iter().map(StoredName::line).collect();
        assert_eq!(lines, ["job lapse_hold", "job send_reminder", "slice mine"]);
    }
}
