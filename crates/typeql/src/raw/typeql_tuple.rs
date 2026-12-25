//! [`TypeqlTuple`]: a tuple read from one answer row, in the order the query selects.

use fundamental_core::model::typeql::RolePlayer;

use super::column::refused;
use super::{Column, RowReader};
use crate::TypeqlResult;

/// A tuple of up to eight [`Column`]s, read from the variables a query selects, in the order
/// it selects them.
///
/// A server answers a row's variables in an order of its own, so the order is the one written
/// in the query: only a `typeql!` query that ends in a `select` or a `reduce` has one. `K` is
/// the tuple of each element's [`Column`] kind, and is always inferred.
///
/// ```no_run
/// # use fundamental_typeql::{TypeqlError, TypeqlPool, typeql};
/// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
/// let query = typeql! { match $p isa person, has name $n, has age $a; select $n, $a; };
/// let people: Vec<(String, i64)> = pool.query(&query).tuples().await?;
/// # let _ = people;
/// # Ok(())
/// # }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not read from a TypeDB row",
    label = "not a tuple of values and models",
    note = "`.tuples()` reads a tuple of one to eight elements, each a value, a model or an \
            `Option` of one"
)]
pub trait TypeqlTuple<K>: Sized {
    /// How many variables the tuple reads.
    const ARITY: usize;

    /// Calls `visit` with each of `variables` this tuple reads as a model, and who plays the
    /// model's roles.
    fn each_model(
        variables: &[&'static str],
        visit: &mut dyn FnMut(&'static str, &'static [RolePlayer]),
    );

    /// The tuple `reader` holds for `variables`, in their order.
    ///
    /// # Errors
    /// [`TypeqlError::Column`](crate::TypeqlError::Column) when the query selects another
    /// number of variables than the tuple has elements, or a variable holds something else
    /// than its element reads.
    fn read(reader: &RowReader<'_>, variables: &[&'static str]) -> TypeqlResult<Self>;
}

/// The variable at `index`, or the refusal of a tuple longer than the selection.
fn variable(variables: &[&'static str], index: usize, arity: usize) -> TypeqlResult<&'static str> {
    if variables.len() != arity {
        return Err(refused(
            &format!("#{index}"),
            format!(
                "the query selects {} variables and the tuple has {arity} elements",
                variables.len()
            ),
        ));
    }
    Ok(variables[index])
}

macro_rules! tuple {
    ($arity:literal; $($element:ident $kind:ident $index:tt),+) => {
        impl<$($element, $kind),+> TypeqlTuple<($($kind,)+)> for ($($element,)+)
        where
            $($element: Column<$kind>),+
        {
            const ARITY: usize = $arity;

            fn each_model(
                variables: &[&'static str],
                visit: &mut dyn FnMut(&'static str, &'static [RolePlayer]),
            ) {
                $(
                    if let (Some(name), Some(players)) = (variables.get($index), $element::PLAYERS) {
                        visit(name, players);
                    }
                )+
            }

            fn read(reader: &RowReader<'_>, variables: &[&'static str]) -> TypeqlResult<Self> {
                Ok(($(reader.column::<$element, $kind>(variable(variables, $index, $arity)?)?,)+))
            }
        }
    };
}

tuple!(1; A KA 0);
tuple!(2; A KA 0, B KB 1);
tuple!(3; A KA 0, B KB 1, C KC 2);
tuple!(4; A KA 0, B KB 1, C KC 2, D KD 3);
tuple!(5; A KA 0, B KB 1, C KC 2, D KD 3, E KE 4);
tuple!(6; A KA 0, B KB 1, C KC 2, D KD 3, E KE 4, F KF 5);
tuple!(7; A KA 0, B KB 1, C KC 2, D KD 3, E KE 4, F KF 5, G KG 6);
tuple!(8; A KA 0, B KB 1, C KC 2, D KD 3, E KE 4, F KF 5, G KG 6, H KH 7);
