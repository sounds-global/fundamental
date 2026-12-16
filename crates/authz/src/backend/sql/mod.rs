//! SQL-wire storage backend for relation tuples.

mod delete_tuples;
mod in_key_order;
mod relation_tuple_row;
mod sql_read_scope;
mod sql_transaction_scope;
mod sql_transaction_view;
mod sql_tuple_migrations;
mod sql_tuple_store;
// How a read of the tuple model is keyed and decoded, shared by every store that holds its rows.
pub(crate) mod tuple_reads;
mod tuple_table_problems;
mod write_tuples;

pub use delete_tuples::delete_tuples;
// The memory store holds its tuples as these rows, so both stores key a tuple alike.
#[cfg(feature = "sql-memory")]
pub(crate) use relation_tuple_row::RelationTupleRow;
pub use sql_read_scope::SqlReadScope;
pub(crate) use sql_transaction_view::SqlTransactionView;
pub use sql_tuple_migrations::SQL_TUPLE_MIGRATIONS;
pub use sql_tuple_store::SqlTupleStore;
pub use write_tuples::write_tuples;
