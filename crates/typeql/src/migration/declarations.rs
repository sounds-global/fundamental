//! [`Declarations`]: what the models say about names that changed or went away.

use std::collections::BTreeSet;

/// The renames and retirements declared beside the models. They are never part of a schema:
/// they only tell the diff what a difference means.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Declarations {
    /// Types that were renamed: the old label, then the new one.
    pub(crate) renamed: Vec<(String, String)>,
    /// Roles that were renamed: the relation's label now, the old name, the new name.
    pub(crate) renamed_roles: Vec<(String, String, String)>,
    /// Types that may be dropped.
    pub(crate) retired: BTreeSet<String>,
    /// Ownerships that may be dropped: the owner's label, then the attribute type's.
    pub(crate) retired_owns: BTreeSet<(String, String)>,
    /// Roles that may be dropped: the relation's label, then the role's name.
    pub(crate) retired_roles: BTreeSet<(String, String)>,
    /// Functions that may be undefined, by name.
    pub(crate) retired_functions: BTreeSet<String>,
}
