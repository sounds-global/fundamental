//! A connection rotated onto a new credential moves every handle with it, and nothing keeps
//! the credential it replaced.
//!
//! The rotation is driven here rather than by a lease: no secrets engine mints a TypeDB user.

use std::panic::{AssertUnwindSafe, resume_unwind};
use std::time::Duration;

use fundamental_core::Error as _;
use fundamental_core::secrets::SecretString;
use fundamental_test_containers::typeql::{TypedbServer, TypeqlDatabase};
use fundamental_typeql::{
    Backend as _, DriverBackend, TransactionKind, TypeqlConfig, TypeqlPool, TypeqlRepository,
};
use futures::FutureExt as _;
use tokio::time::timeout;
use uuid::Uuid;

use crate::support::{Person, plain};

/// A login on the server: a user and its password.
struct Login {
    user: String,
    password: SecretString,
}

impl Login {
    fn minted(which: &str) -> Self {
        let suffix = Uuid::new_v4().simple().to_string();
        Self {
            user: format!("rot_{which}_{}", &suffix[..12]),
            password: SecretString::new(Uuid::new_v4().simple().to_string()),
        }
    }

    fn user(&self) -> SecretString {
        SecretString::new(self.user.clone())
    }
}

/// A database of its own, and two logins on the server it is on.
struct Fixture {
    database: TypeqlDatabase,
    admin: DriverBackend,
    first: Login,
    second: Login,
}

impl Fixture {
    async fn up() -> Self {
        let server = TypedbServer::shared().await.expect("a TypeDB server");
        let database = TypeqlDatabase::mint(server).await.expect("a test database");
        let admin = DriverBackend::connect(database.config())
            .await
            .expect("the administrator connects");
        let fixture = Self {
            database,
            admin,
            first: Login::minted("first"),
            second: Login::minted("second"),
        };
        for login in [&fixture.first, &fixture.second] {
            fixture
                .admin
                .create_user(&login.user, &login.password)
                .await
                .expect("a login");
        }
        fixture
    }

    /// Deletes `login`'s user, as revoking its lease does.
    async fn revoke(&self, login: &Login) {
        self.admin
            .delete_user(&login.user)
            .await
            .expect("the user is deleted");
    }

    /// Deletes the users the case left, so no run leaves a login on the shared server.
    async fn down(self) {
        for login in [&self.first, &self.second] {
            // One the case revoked is already gone.
            let _ = self.admin.delete_user(&login.user).await;
        }
        self.admin.close().await;
    }

    fn config(&self, login: &Login) -> TypeqlConfig {
        let mut config = self.database.config().clone();
        config.username = Some(login.user());
        config.password = Some(login.password.clone());
        config
    }

    /// A backend signed in as `login`, and a pool over it with the schema defined.
    async fn connect(&self, login: &Login) -> (DriverBackend, TypeqlPool) {
        let config = self.config(login);
        let backend = DriverBackend::connect(&config)
            .await
            .expect("the login connects");
        let pool = TypeqlPool::from_backend(backend.clone()).configured(&config);
        pool.define::<Person>().await.expect("the schema");
        (backend, pool)
    }
}

/// Runs `case` on two fresh logins, and deletes them whether it passes or panics.
async fn with_logins<C: AsyncFnOnce(&Fixture)>(case: C) {
    let fixture = Fixture::up().await;
    let outcome = AssertUnwindSafe(case(&fixture)).catch_unwind().await;
    fixture.down().await;
    if let Err(panic) = outcome {
        resume_unwind(panic);
    }
}

async fn stored(people: &TypeqlRepository<'_, Person>) -> u64 {
    people.count().await.expect("counted")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_taken_before_the_rotation_serves_on_the_new_credential() {
    with_logins(async |fixture| {
        let (backend, pool) = fixture.connect(&fixture.first).await;
        let early = pool.repository::<Person>();
        early
            .insert(&plain("Before"))
            .await
            .expect("a write on the first credential");

        backend
            .rotate_credentials(&fixture.second.user(), &fixture.second.password)
            .await
            .expect("rotated onto the second credential");
        fixture.revoke(&fixture.first).await;

        early
            .insert(&plain("After"))
            .await
            .expect("a write through the handle taken before the rotation");
        assert_eq!(stored(&early).await, 2);
        pool.health_check().await.expect("the pool answers");

        let refused = DriverBackend::connect(&fixture.config(&fixture.first))
            .await
            .expect_err("the credential the rotation replaced is gone");
        assert_eq!(refused.error_code(), "TYPEQL_008", "{refused:?}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transaction_open_at_the_rotation_commits_on_the_connection_it_began_on() {
    with_logins(async |fixture| {
        let (backend, pool) = fixture.connect(&fixture.first).await;
        let open = pool.begin(TransactionKind::Write).await.expect("begun");
        open.repository::<Person>()
            .insert(&plain("Held"))
            .await
            .expect("written, not committed");

        let second = (fixture.second.user(), fixture.second.password.clone());
        let mut rotation =
            tokio::spawn(async move { backend.rotate_credentials(&second.0, &second.1).await });
        // The rotation swaps at once and then waits for the open transaction: it is not done.
        timeout(Duration::from_secs(2), &mut rotation)
            .await
            .expect_err("the rotation waits for the transaction that is still open");

        let people = pool.repository::<Person>();
        people
            .insert(&plain("Fresh"))
            .await
            .expect("new work runs on the new connection meanwhile");
        open.commit()
            .await
            .expect("the open transaction commits where it began");

        timeout(Duration::from_secs(10), rotation)
            .await
            .expect("the rotation ends once nothing holds the old connection")
            .expect("the rotation task")
            .expect("rotated");
        fixture.revoke(&fixture.first).await;
        assert_eq!(stored(&people).await, 2);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rotation_onto_a_refused_credential_keeps_the_connection_in_use() {
    with_logins(async |fixture| {
        let (backend, pool) = fixture.connect(&fixture.first).await;
        let people = pool.repository::<Person>();
        let wrong = SecretString::new("not-the-password".to_owned());

        let refused = backend
            .rotate_credentials(&fixture.second.user(), &wrong)
            .await
            .expect_err("a wrong password is refused");

        assert_eq!(refused.error_code(), "TYPEQL_008", "{refused:?}");
        people
            .insert(&plain("Still"))
            .await
            .expect("the first credential still serves");
        assert_eq!(stored(&people).await, 1);
    })
    .await;
}
