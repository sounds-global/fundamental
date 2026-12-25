//! [`TypeChanges`]: what a model says about names of its type that changed or went away.

/// The renames and retirements a model declares beside its type, which a migration reads.
///
/// They are never part of a schema: they tell the next migration what a difference between the
/// recorded schema and the models means. `#[entity(was = "…")]`, a field's `was`, and
/// `retired(owns = […], roles = […])` fill it in; a schema registry forwards it when the model
/// is registered.
///
/// ```
/// use fundamental_core::model::typeql::TypeChanges;
///
/// let changes = TypeChanges {
///     was: Some("user"),
///     ..TypeChanges::NONE
/// };
/// assert!(!changes.is_none());
/// assert!(TypeChanges::NONE.is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeChanges {
    /// The label the type had before it was renamed.
    pub was: Option<&'static str>,
    /// The label each of the model's attribute types had before it was renamed, in the order of
    /// the model's `ATTRIBUTES`; `None` for one that was not. Shorter than `ATTRIBUTES` when
    /// the last ones were not renamed.
    pub attributes_were: &'static [Option<&'static str>],
    /// The roles of a relation that were renamed: the name before, then the name now.
    pub roles_were: &'static [(&'static str, &'static str)],
    /// The labels of the attribute types the type owned and no longer does, on purpose.
    pub retired_owns: &'static [&'static str],
    /// The names of the roles a relation related and no longer does, on purpose.
    pub retired_roles: &'static [&'static str],
}

impl TypeChanges {
    /// Nothing was renamed and nothing retired.
    pub const NONE: Self = Self {
        was: None,
        attributes_were: &[],
        roles_were: &[],
        retired_owns: &[],
        retired_roles: &[],
    };

    /// Whether it declares nothing.
    #[must_use]
    pub const fn is_none(&self) -> bool {
        let mut at = 0;
        while at < self.attributes_were.len() {
            if self.attributes_were[at].is_some() {
                return false;
            }
            at += 1;
        }
        self.was.is_none()
            && self.roles_were.is_empty()
            && self.retired_owns.is_empty()
            && self.retired_roles.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_attributes_none_of_which_was_renamed_declares_nothing() {
        let changes = TypeChanges {
            attributes_were: &[None, None],
            ..TypeChanges::NONE
        };
        assert!(changes.is_none());
    }

    #[test]
    fn each_kind_of_declaration_is_something() {
        let renamed = TypeChanges {
            attributes_were: &[None, Some("old")],
            ..TypeChanges::NONE
        };
        assert!(!renamed.is_none());
        let role = TypeChanges {
            roles_were: &[("boss", "employer")],
            ..TypeChanges::NONE
        };
        assert!(!role.is_none());
        let retired = TypeChanges {
            retired_owns: &["person-fax"],
            ..TypeChanges::NONE
        };
        assert!(!retired.is_none());
        let dropped = TypeChanges {
            retired_roles: &["witness"],
            ..TypeChanges::NONE
        };
        assert!(!dropped.is_none());
    }
}
