//! People, companies and what ties them, stored in TypeDB with `fundamental_typeql`: the
//! worked example of the guide (`fundamental_typeql::guide`).
//!
//! It creates a database of its own, applies the migrations generated from the models in
//! `domain.rs`, runs the tour in `tour.rs` (repositories, transactions, typed queries,
//! hand-written TypeQL and functions) and drops the database again.
//!
//! Requires a running TypeDB 3 server at `TYPEDB_ADDRESS` (default `127.0.0.1:1729`), reached
//! unencrypted as `TYPEDB_USERNAME` (default `admin`) with `TYPEDB_PASSWORD` (default
//! `password`); without one it exits cleanly.
//!
//! ```sh
//! docker run -d -p 1729:1729 typedb/typedb:3.15.0
//! cargo run --example people_and_companies -p fundamental_typeql
//! ```

/// The models, the functions and the schema they make.
mod domain;
/// What the guide does with them.
mod tour;

use fundamental_typeql::{Backend, DriverBackend, TypeqlConfig, TypeqlPool};

/// The database the example creates, and drops when it is done.
const DATABASE: &str = "fundamental_example_people";

// Boxed, so `?` converts both `TypeqlError` and `TypeqlMigrationError`.
type Error = Box<dyn std::error::Error + Send + Sync>;

fn from_env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_owned())
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    // `development(...)` disables TLS for a local server; use `TypeqlConfig::new` against a
    // deployed one.
    let config = TypeqlConfig::development(from_env("TYPEDB_ADDRESS", "127.0.0.1:1729"), DATABASE)
        .with_credentials(
            from_env("TYPEDB_USERNAME", "admin"),
            from_env("TYPEDB_PASSWORD", "password"),
        );

    // With no reachable server, report and exit cleanly.
    let server = match DriverBackend::connect(&config).await {
        Ok(server) => server,
        Err(error) => {
            eprintln!("no TypeDB reachable ({error}); skipping live run.");
            eprintln!("start a server and set TYPEDB_ADDRESS to execute this example.");
            return Ok(());
        }
    };
    // A pool needs its database to exist. A run that was interrupted may have left one.
    if server
        .database_names()
        .await?
        .iter()
        .any(|name| name == DATABASE)
    {
        server.drop_database(DATABASE).await?;
    }
    server.create_database(DATABASE).await?;

    let pool = TypeqlPool::connect(&config).await?;
    let applied = domain::migrations().apply(&pool).await?;
    println!("applied {applied:?}");

    let toured = tour::tour(&pool).await;
    pool.close().await;
    server.drop_database(DATABASE).await?;
    server.close().await;
    toured?;
    println!("the tour ran: every assertion of the guide held");
    Ok(())
}
