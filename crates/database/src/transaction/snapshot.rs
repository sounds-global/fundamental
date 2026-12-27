//! [`Snapshot`]: TypeDB's one isolation level.

/// Snapshot isolation, the only level TypeDB has.
///
/// A transaction reads the database as it was when the transaction opened, plus its own
/// writes, and fails at commit when it conflicts with one that committed in between. It is the
/// [`Isolated::Isolation`](super::Isolated::Isolation) of
/// [`TypeqlDb`](fundamental_core::model::TypeqlDb): a type with one value, so no other level
/// can be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Snapshot;
