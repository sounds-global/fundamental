//! [`TypeqlRow`]: a struct read from one answer row.

use fundamental_core::model::typeql::RolePlayer;

use super::RowReader;
use crate::TypeqlResult;

/// A struct read from one answer row, each field from the variable of its name.
///
/// [`#[derive(TypeqlRow)]`](derive@crate::TypeqlRow) implements it. A field is any
/// [`Column`](crate::Column): a value, a model, or an `Option` of one for a variable a `try`
/// block may leave unbound.
///
/// The trait and its derive share one name, as `serde::Serialize` does, so
/// `use fundamental_typeql::TypeqlRow;` brings both: the derive writes this trait and, for
/// every selection that holds each variable the fields read, [`RowOf`](crate::RowOf).
///
/// ```no_run
/// use fundamental_macros::Entity;
/// use fundamental_typeql::{TypeqlError, TypeqlPool, TypeqlRow, typeql};
///
/// #[derive(Entity, Debug, PartialEq)]
/// struct Person {
///     #[entity(id)]
///     id: String,
///     name: String,
///     age: Option<i64>,
/// }
///
/// #[derive(TypeqlRow, Debug)]
/// struct Named {
///     p: Person,
///     n: String,
///     #[row(variable = "a")]
///     age: Option<i64>,
/// }
///
/// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
/// let query = typeql! {
///     match $p isa {Person}, has {Person::name} $n; try { $p has {Person::age} $a; };
///     select $p, $n, $a;
/// };
/// let named: Vec<Named> = pool.query(&query).rows().await?;
/// # let _ = named;
/// # Ok(())
/// # }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not read from a TypeDB row",
    label = "missing `#[derive(TypeqlRow)]`",
    note = "derive `TypeqlRow` on a struct whose fields are named as the query's variables; \
            a tuple is read with `.tuples()`"
)]
pub trait TypeqlRow: Sized {
    /// Calls `visit` with each variable this row reads as a model, and who plays the model's
    /// roles: the instances are read before the rows are.
    fn each_model(visit: &mut dyn FnMut(&'static str, &'static [RolePlayer]));

    /// The row `reader` holds.
    ///
    /// # Errors
    /// [`TypeqlError::Column`](crate::TypeqlError::Column) when the answer does not hold a
    /// variable or holds something else in it, and
    /// [`TypeqlError::Decode`](crate::TypeqlError::Decode) when an instance is not its model.
    fn read(reader: &RowReader<'_>) -> TypeqlResult<Self>;
}
