//! [`Selects`]: a query that answers a variable of one name.

/// Implemented by the selection of a query for each variable its rows hold, named by the
/// [`variable_hash`](crate::variable_hash) of the variable's name.
///
/// `typeql!` implements it on a type of its own for every variable of the query's last
/// `select` or `reduce`, and `#[derive(TypeqlRow)]` asks for it once per field: a row that
/// reads a variable the query does not select does not compile. A query the macro cannot see
/// through, and a plain [`Query`](crate::Query), select [`Unchecked`](crate::Unchecked), which
/// implements it for every name.
///
/// `Reads` decides nothing: it is there to be read. The derive puts a type named after the
/// variable in it, so the compiler's refusal can say which variable is missing where the
/// number alone could not; a selection implements the trait for every `Reads`.
///
/// ```
/// use fundamental_typeql::{Selects, Unchecked, variable_hash};
///
/// fn selects_name<S: Selects<{ variable_hash("name") }>>() {}
///
/// selects_name::<Unchecked>();
/// ```
#[diagnostic::on_unimplemented(
    message = "this row reads `${Reads}`, a variable the query does not select",
    label = "the query selects no variable named `${Reads}`",
    note = "each field of a `#[derive(TypeqlRow)]` struct is read from the variable of its own \
            name, or the one `#[row(variable = \"…\")]` names; the query answers only the \
            variables of its last `select` or `reduce`"
)]
pub trait Selects<const VARIABLE: u64, Reads: ?Sized = ()> {}
