//! [`RowReader`]: one answer row, as a typed row reads it.

use fundamental_core::model::typeql::{OwnedValues, RolePlayer, RolePlayers};

use super::Column;
use super::column::refused;
use super::instances::Instances;
use crate::{Row, TypeqlResult};

/// One answer row, with the instances read for it: what a [`TypeqlRow`](trait@crate::TypeqlRow)
/// reads its fields from.
///
/// `#[derive(TypeqlRow)]` calls [`column`](Self::column) once per field.
#[derive(Debug, Clone, Copy)]
pub struct RowReader<'a> {
    row: &'a Row,
    instances: &'a Instances,
}

impl<'a> RowReader<'a> {
    /// The reader of `row`, whose instances are among `instances`.
    pub(crate) const fn new(row: &'a Row, instances: &'a Instances) -> Self {
        Self { row, instances }
    }

    /// What the row holds for `variable`, written without its `$`, as a `T`.
    ///
    /// # Errors
    /// [`TypeqlError::Column`](crate::TypeqlError::Column) when the row holds no such variable
    /// or holds something a `T` is not read from, and
    /// [`TypeqlError::Decode`](crate::TypeqlError::Decode) when an instance is not its model.
    pub fn column<T: Column<K>, K>(&self, variable: &str) -> TypeqlResult<T> {
        let Some(concept) = self.row.get(variable) else {
            return Err(refused(variable, "the query answered no such variable"));
        };
        T::read(self, variable, concept)
    }

    /// Tells `visit` that `variable` is read as the model `T`, with who plays its roles; says
    /// nothing when `T` is a value.
    ///
    /// `#[derive(TypeqlRow)]` calls it once per field, so the instances of a row are read
    /// before the row is.
    pub fn model<T: Column<K>, K>(
        variable: &'static str,
        visit: &mut dyn FnMut(&'static str, &'static [RolePlayer]),
    ) {
        if let Some(players) = T::PLAYERS {
            visit(variable, players);
        }
    }

    /// The players and the attributes read for the `instance` that `variable` holds; none of
    /// either when nothing was read for it.
    pub(crate) fn instance(&self, variable: &str, instance: &str) -> (RolePlayers, OwnedValues) {
        self.instances.of(variable, instance)
    }
}
