/// What the sealed fields of one row are bound to: the name and the bytes of every row-bound
/// column, the bytes `None` for a `NULL`. What a [`RowBinding`](crate::RowBinding) is built
/// over.
pub type RowParts = Vec<(&'static str, Option<Vec<u8>>)>;
