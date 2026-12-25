//! Reading a live CQL keyspace back into the diff engine's vocabulary, and the records its
//! migrator keeps of what the catalog cannot say.

mod introspector;
mod seal_records;

pub use introspector::CqlIntrospector;
pub use seal_records::SealRecords;
