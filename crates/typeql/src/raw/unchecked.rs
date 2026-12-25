//! [`Unchecked`]: the selection of a query whose variables are not known where it is written.

use super::Selects;

/// The selection of a query that may answer any variable: a plain [`Query`](crate::Query), or
/// a `typeql!` query that ends in no `select` or `reduce`.
///
/// A row read from one is checked when it is read: a variable the answer does not hold is a
/// [`TypeqlError::Column`](crate::TypeqlError::Column).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unchecked {}

impl<const VARIABLE: u64, Reads: ?Sized> Selects<VARIABLE, Reads> for Unchecked {}
