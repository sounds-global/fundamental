//! The guide's worked example holds: the models of `examples/people_and_companies` are their
//! migrations, and its tour runs on a real TypeDB server those migrations were applied to.
//!
//! The samples of `fundamental_typeql::guide` are excerpts of that example, so this binary is
//! what keeps the guide true.

/// The example's models, functions and schema.
#[path = "../examples/people_and_companies/domain.rs"]
mod domain;
/// The example's tour.
#[path = "../examples/people_and_companies/tour.rs"]
mod tour;

use fundamental_test_containers::typeql::{TypedbServer, TypeqlDatabase};

/// Checks the example's migration files against its models; under
/// `FUNDAMENTAL_MIGRATION=<name>` it writes the next file instead, as `fun migrate generate`
/// has an app's own `tests/migrations.rs` do.
#[test]
fn the_models_are_their_migrations() {
    domain::migrations().the_models_are_their_migrations();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tour_runs_on_a_database_its_migrations_made() {
    let server = TypedbServer::shared().await.expect("a TypeDB server");
    let database = TypeqlDatabase::mint(server).await.expect("a test database");
    let pool = database.pool();

    let applied = domain::migrations().apply(pool).await.expect("applied");
    assert_eq!(applied, ["0001_init"]);
    let again = domain::migrations().apply(pool).await.expect("asked again");
    assert_eq!(again, Vec::<String>::new(), "a file runs exactly once");
    let drift = domain::migrations().drift(pool).await.expect("compared");
    assert!(drift.is_empty(), "the database is what the models declare");

    tour::tour(pool)
        .await
        .expect("every page of the guide holds");
}
