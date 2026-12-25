//! [`Snapshot`]: TypeDB's one isolation level.

/// Snapshot isolation, the only level TypeDB has.
///
/// A transaction reads the database as it was when the transaction opened, plus its own
/// writes. At commit it fails with [`TypeqlError::Conflict`](crate::TypeqlError::Conflict) when
/// it conflicts with one that committed in between. It is the
/// [`Transactional::Isolation`](fundamental_db::Transactional::Isolation) of a
/// [`TypeqlPool`](crate::TypeqlPool): a type with one value, so no other level can be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Snapshot;
