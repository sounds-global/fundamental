//! `typeql!`, `#[derive(TypeqlRow)]` and `#[typeql::function]`: hand-written TypeQL, checked
//! by TypeDB's grammar where it is written.

mod body;
mod check;
mod function;
mod hole;
mod lower;
mod paths;
mod presence;
mod query;
mod row;
mod shape;

pub(crate) use function::expand_function;
pub(crate) use query::expand_query;
pub(crate) use row::derive_row;
