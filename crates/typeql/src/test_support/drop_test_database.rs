//! [`drop_test_database`]: removing a test's database from inside a `Drop`.

use std::time::Duration;

use crate::{DriverBackend, TypeqlConfig, TypeqlError};

/// How long a teardown may spend removing a database before it gives up and says so.
///
/// Finite: an unbounded teardown inside a `Drop` that `join`s its thread can hang the suite.
const TEARDOWN_BUDGET: Duration = Duration::from_secs(30);

/// Deletes a test's database, from inside a `Drop` impl, without deadlocking the test.
///
/// It takes a config, not a pool: the test's runtime may be a current-thread one, parked
/// while `Drop` joins. It connects inside its own runtime, is bounded, and never panics, as a
/// `Drop` may run while a test is already unwinding.
///
/// ```no_run
/// # use fundamental_typeql::TypeqlConfig;
/// # use fundamental_typeql::test_support::drop_test_database;
/// struct TestDatabase {
///     config: TypeqlConfig,
/// }
///
/// impl Drop for TestDatabase {
///     fn drop(&mut self) {
///         drop_test_database(&self.config, &self.config.database);
///     }
/// }
/// ```
pub fn drop_test_database(config: &TypeqlConfig, database: &str) {
    let config = config.clone();
    let name = database.to_owned();
    let teardown = std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            eprintln!(
                "teardown: runtime build failed, so the database {name} was never deleted; \
                 the acquire-time sweep reclaims it on its age bound"
            );
            return;
        };
        runtime.block_on(async {
            let dropped = tokio::time::timeout(TEARDOWN_BUDGET, async {
                let backend = DriverBackend::connect(&config).await?;
                backend.drop_database(&name).await?;
                Ok::<_, TypeqlError>(())
            })
            .await;
            match dropped {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    eprintln!("teardown: deleting the database {name} failed: {error:?}")
                }
                Err(_) => eprintln!(
                    "teardown: deleting the database {name} had not finished within {}s; \
                     the acquire-time sweep reclaims it if the server did not",
                    TEARDOWN_BUDGET.as_secs()
                ),
            }
        });
    });
    if teardown.join().is_err() {
        eprintln!(
            "teardown: thread panicked while deleting {database}; \
             the acquire-time sweep reclaims it on its age bound"
        );
    }
}
