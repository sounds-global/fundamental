//! The in-memory storage backend for relation tuples, for an app's tests.

mod memory_read_scope;
mod memory_tuple_store;

pub use memory_read_scope::MemoryReadScope;
pub use memory_tuple_store::MemoryTupleStore;
