//! [`TypeqlResult`]: this crate's result alias.

use crate::TypeqlError;

/// The result of a TypeDB operation.
pub type TypeqlResult<T> = Result<T, TypeqlError>;
