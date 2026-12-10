//! The line of `names.lock` for a stored name.

use crate::StoredNameKind;

/// The line of `names.lock` for `name` of `kind`, without its line end: `<kind> <name>`.
#[must_use]
pub fn line(kind: StoredNameKind, name: &str) -> String {
    format!("{kind} {name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_its_kind_and_itself_on_a_line() {
        assert_eq!(line(StoredNameKind::Job, "lapse_hold"), "job lapse_hold");
    }
}
