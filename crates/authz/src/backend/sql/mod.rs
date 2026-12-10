//! SQL-wire storage backend for relation tuples.

mod relation_tuple_row;
mod sql_read_scope;
mod sql_transaction_scope;
mod sql_transaction_view;
mod sql_tuple_migrations;
mod sql_tuple_store;
mod tuple_table_problems;

// The memory store holds its tuples as these rows, so both stores key a tuple alike.
#[cfg(feature = "sql-memory")]
pub(crate) use relation_tuple_row::RelationTupleRow;
pub use sql_read_scope::SqlReadScope;
pub(crate) use sql_transaction_view::SqlTransactionView;
pub use sql_tuple_migrations::SQL_TUPLE_MIGRATIONS;
pub use sql_tuple_store::SqlTupleStore;
