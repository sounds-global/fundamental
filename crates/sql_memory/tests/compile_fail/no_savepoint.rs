//! A savepoint on the memory database must not compile: it keeps none.

use fundamental_db::{DatabaseResult, IsolationLevel, Savepoints as _, Transactional as _};
use fundamental_sql_memory::MemoryDatabase;

async fn open_a_savepoint(database: &MemoryDatabase) -> DatabaseResult<()> {
    let mut tx = database.begin(IsolationLevel::Serializable).await?;
    tx.savepoint("before").await
}

fn main() {
    let _ = open_a_savepoint;
}
