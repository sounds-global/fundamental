//! [`RESERVED_PREFIX`]: the labels Fundamental keeps for itself.

/// What the label of every type Fundamental declares for itself starts with, such as the
/// migration ledger's `fundamental-migration`.
///
/// A model whose label starts with it is refused by
/// [`TypeqlSchema::model`](super::TypeqlSchema::model), and
/// [`SchemaModel::without_reserved`](super::SchemaModel::without_reserved) leaves such types
/// out of a comparison with the application's models.
pub const RESERVED_PREFIX: &str = "fundamental-";
