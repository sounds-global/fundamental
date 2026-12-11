//! [`MemoryReadScope`]: one evaluation's copy of the memory store's tuples.

use fundamental_sql_memory::MemoryDatabase;

use crate::tuple::{ClockScope, ReadScope, WallTime};
use crate::zookie::HybridTs;

/// The tuples as they stood when one evaluation began, and the instant it reads at.
///
/// A copy, so a write that lands during the evaluation is not seen by it, as a SQL
/// `REPEATABLE READ` snapshot does not see one.
pub struct MemoryReadScope {
    tuples: MemoryDatabase,
    clock: ClockScope,
}

impl MemoryReadScope {
    pub(crate) fn new(tuples: MemoryDatabase, clock: ClockScope) -> Self {
        Self { tuples, clock }
    }

    /// The tuples this evaluation reads.
    pub(crate) fn tuples(&self) -> &MemoryDatabase {
        &self.tuples
    }
}

impl ReadScope for MemoryReadScope {
    fn ts(&self) -> HybridTs {
        self.clock.ts()
    }

    /// The store's clock when the evaluation began: the wall clock, or the instant a test set.
    fn now(&self) -> WallTime {
        self.clock.now()
    }
}
