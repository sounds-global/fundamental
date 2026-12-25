//! The [`TypeqlDb`] database marker.

use super::Database;
use crate::Sealed;

/// Marker type for TypeDB, the strongly-typed graph backend queried in TypeQL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeqlDb;

impl Sealed for TypeqlDb {}

impl Database for TypeqlDb {
    const NAME: &'static str = "TypeDB";
    const SUPPORTS_TRANSACTIONS: bool = true;
    // A relation is traversed in the query that reads its players.
    const SUPPORTS_JOINS: bool = true;
    // TypeDB keeps its own indexes; a schema declares none.
    const SUPPORTS_SECONDARY_INDEXES: bool = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typedb_is_named_and_transactional() {
        assert_eq!(TypeqlDb::NAME, "TypeDB");
        const { assert!(TypeqlDb::SUPPORTS_TRANSACTIONS) };
        const { assert!(TypeqlDb::SUPPORTS_JOINS) };
        const { assert!(!TypeqlDb::SUPPORTS_SECONDARY_INDEXES) };
    }
}
