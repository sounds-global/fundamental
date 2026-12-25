//! [`GroupKey`]: a field a query's answers can be grouped by.

use super::Var;
use crate::model::typeql::{Value, ValueRefusal};

/// A field handle whose value can key a group: a required field, or an optional one, whose
/// instances with no value form a group of their own.
///
/// A set field is not: an instance that owns several values would be counted in several groups.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot key a group",
    label = "not a single-valued field",
    note = "`group_by` takes a reference to a required or an optional field of the handle, as \
            `|p| &p.city`. A set field cannot key a group, and neither can an encrypted field, \
            whose value TypeDB cannot read."
)]
pub trait GroupKey {
    /// What a group's key is read as: the field's type, or an `Option` of it.
    type Key;

    /// Whether an instance may own no value.
    const OPTIONAL: bool;

    /// The instance that owns the attribute.
    fn owner(&self) -> &Var;

    /// The label of the attribute type.
    fn attribute(&self) -> &'static str;

    /// The key of the value a group was answered with.
    ///
    /// # Errors
    /// [`ValueRefusal`] when the value is not what the field holds, or is missing for a
    /// required field.
    fn key(value: Option<Value>) -> Result<Self::Key, ValueRefusal>;
}
