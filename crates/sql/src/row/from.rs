//! Constructing model types from YSQL rows.

use sqlx::postgres::PgRow;

use fundamental_encryption::{KeyManager, RowParts};

use crate::SqlResult;

/// Types that can be constructed from a database row, usually via `#[derive(Model)]`.
///
/// # Examples
///
/// ```rust
/// use fundamental_sql::{SqlResult, FromRow};
/// // `PgRow` is sqlx's Postgres row; `Row` brings `try_get` into scope.
/// use sqlx::Row;
/// use sqlx::postgres::PgRow;
/// use uuid::Uuid;
///
/// struct User {
///     id: Uuid,
///     email: String,
///     name: String,
/// }
///
/// impl FromRow for User {
///     fn from_row(row: &PgRow) -> SqlResult<Self> {
///         Ok(Self {
///             id: row.try_get("id")?,
///             email: row.try_get("email")?,
///             name: row.try_get("name")?,
///         })
///     }
/// }
/// ```
pub trait FromRow: Sized {
    /// Constructs an instance from a database row.
    #[expect(clippy::missing_errors_doc, reason = "readability baseline")]
    fn from_row(row: &PgRow) -> SqlResult<Self>;

    /// Constructs an instance from a database row, returning None if the row is null.
    #[expect(clippy::missing_errors_doc, reason = "readability baseline")]
    fn from_row_optional(row: &PgRow) -> SqlResult<Option<Self>> {
        Self::from_row(row).map(Some)
    }

    /// Constructs an instance from a row, decrypting any `Secret` columns with `enc`.
    ///
    /// # Errors
    ///
    /// Returns an error if a `Secret` column needs decryption but `enc` is `None`,
    /// or if decryption fails.
    fn from_row_encrypted(row: &PgRow, enc: Option<&KeyManager>) -> SqlResult<Self> {
        let _ = enc;
        Self::from_row(row)
    }

    /// What the `Secret` columns of `row` are bound to: the name and the bytes of each
    /// row-bound column, `None` for a `NULL`. It reads the bound columns alone and opens no
    /// secret, so it answers for a row whose key is not held: what a reseal authenticates a
    /// stored envelope with. Empty for a model with no `Secret` column.
    ///
    /// # Errors
    ///
    /// Returns an error if a bound column cannot be read.
    fn row_bound_parts(row: &PgRow) -> SqlResult<RowParts> {
        let _ = row;
        Ok(Vec::new())
    }

    /// What the `Secret` columns of `row` were bound to before the model changed it
    /// (`#[model(rebinding)]`): the binding a stored envelope without the new binding's mark
    /// opens with. As [`row_bound_parts`](Self::row_bound_parts) for a model that is not
    /// rebinding.
    ///
    /// # Errors
    ///
    /// Returns an error if a column of that binding cannot be read.
    fn row_bound_parts_before(row: &PgRow) -> SqlResult<RowParts> {
        Self::row_bound_parts(row)
    }
}
