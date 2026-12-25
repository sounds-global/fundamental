/// What a transaction may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransactionKind {
    /// Reads only: a write or a schema query is refused and the transaction stays open.
    Read,
    /// Reads and data writes.
    Write,
    /// Reads, data writes and schema queries (`define`, `redefine`, `undefine`).
    Schema,
}
