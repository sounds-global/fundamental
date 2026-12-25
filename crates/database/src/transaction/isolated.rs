//! [`Isolated`]: the isolation levels a database has.

use fundamental_core::model::{SqlDb, TestDb, TypeqlDb};

use super::{IsolationLevel, Snapshot};

/// A database whose transactions begin at one of its own isolation levels.
///
/// The levels belong to the database, not to what opens its transactions: every
/// [`Transactional<SqlDb>`](super::Transactional) begins at an [`IsolationLevel`], so code
/// written over `D: Transactional<SqlDb>` names a level without a further bound, and a level
/// an engine does not have cannot be asked of it.
pub trait Isolated: fundamental_core::model::Database {
    /// The isolation levels of this database.
    type Isolation: Send;
}

impl Isolated for SqlDb {
    type Isolation = IsolationLevel;
}

impl Isolated for TypeqlDb {
    type Isolation = Snapshot;
}

impl Isolated for TestDb {
    type Isolation = IsolationLevel;
}
