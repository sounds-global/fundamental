//! An app whose settings name Vault dynamic credentials for its TypeDB pool serves over a pool
//! opened on a leased credential, moves it onto the next credential while it serves, and shows
//! the pool's metrics on its admin port. A pool a binary beside the app opens with `typeql_pool`
//! is moved the same way for as long as it is held.
//!
//! Starts the shared TypeDB server, so it runs only under the release profile. No secrets
//! engine mints a TypeDB user, so the vault here is a scripted one: it leases two logins made
//! on the server beforehand, in order, and deletes a login when its lease is revoked, as a
//! database secrets engine does.

use std::fs::write;
use std::panic::resume_unwind;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fundamental_app::{App, Served, typeql_pool};
use fundamental_config::AppSettings;
use fundamental_core::secrets::SecretString;
use fundamental_core::{AnyError, Environment, Error as _};
use fundamental_macros::Entity;
use fundamental_server::{Route, Router, ServerError};
use fundamental_test_containers::typeql::{TypedbServer, TypeqlDatabase};
use fundamental_typeql::{Backend as _, DriverBackend, TypeqlConfig, TypeqlPool};
use reqwest::{Client, StatusCode};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep, timeout};
use tokio::{select, spawn};
use tracing::{Instrument as _, debug};
use tracing_test::traced_test;
use uuid::Uuid;

use support::{cause_codes, free_port};

mod support;

/// The mount and role the app's pool leases from.
const MOUNT: &str = "typedb";
const ROLE: &str = "app";

#[derive(Entity, Debug, Clone, PartialEq)]
struct Book {
    #[entity(id)]
    id: String,
    title: String,
}

fn book(title: &str) -> Book {
    Book {
        id: title.to_lowercase(),
        title: title.to_owned(),
    }
}

/// A login on the server: a user and its password.
#[derive(Clone)]
struct Login {
    user: String,
    password: String,
}

impl Login {
    fn minted(which: &str) -> Self {
        let suffix = Uuid::new_v4().simple().to_string();
        Self {
            user: format!("app_{which}_{}", &suffix[..12]),
            password: Uuid::new_v4().simple().to_string(),
        }
    }
}

/// What the scripted vault leases and what it was asked to revoke.
struct Script {
    admin: DriverBackend,
    /// The logins it leases, in order; the first lease lasts two seconds and cannot be renewed.
    logins: Vec<Login>,
    leased: Mutex<usize>,
    revoked: Mutex<Vec<usize>>,
}

impl Script {
    /// The answer to one request: a lease of the next login, or the revocation of one.
    async fn answer(&self, request: &str) -> (u16, String) {
        let path = request.split_whitespace().nth(1).unwrap_or_default();
        if path == format!("/v1/{MOUNT}/creds/{ROLE}") {
            return self.lease();
        }
        let revoke = format!("/v1/sys/leases/revoke/{MOUNT}/creds/{ROLE}/");
        match path.strip_prefix(&revoke).map(str::parse::<usize>) {
            Some(Ok(lease)) => self.revoke(lease).await,
            _ => (404, r#"{"errors":["no such path"]}"#.to_owned()),
        }
    }

    fn lease(&self) -> (u16, String) {
        let mut leased = self.leased.lock().expect("the lease count");
        let Some(login) = self.logins.get(*leased) else {
            return (
                400,
                r#"{"errors":["no login is left to lease"]}"#.to_owned(),
            );
        };
        let lease_duration = if *leased == 0 { 2 } else { 3600 };
        let body = format!(
            r#"{{"lease_id":"{MOUNT}/creds/{ROLE}/{leased}","lease_duration":{lease_duration},"renewable":false,"data":{{"username":"{}","password":"{}"}}}}"#,
            login.user, login.password
        );
        *leased += 1;
        (200, body)
    }

    /// Deletes the login `lease` leased, as revoking a database lease drops its user.
    async fn revoke(&self, lease: usize) -> (u16, String) {
        if let Some(login) = self.logins.get(lease) {
            self.admin
                .delete_user(&login.user)
                .await
                .expect("the revoked login is deleted");
        }
        self.revoked.lock().expect("the revocations").push(lease);
        (200, "{}".to_owned())
    }

    fn revoked(&self) -> Vec<usize> {
        self.revoked.lock().expect("the revocations").clone()
    }
}

/// Serves `script` as a vault on a loopback port, which it returns.
async fn scripted_vault(script: Arc<Script>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().expect("an address").port();
    spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            spawn(answer(stream, Arc::clone(&script)));
        }
    });
    port
}

async fn answer(mut stream: TcpStream, script: Arc<Script>) {
    let mut request = [0_u8; 4096];
    let read = stream.read(&mut request).await.unwrap_or_default();
    let request = String::from_utf8_lossy(&request[..read]).into_owned();
    let (status, body) = script.answer(&request).await;
    let reply = format!(
        "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes()).await;
}

/// A database of its own on the shared server, two logins on it, and the vault leasing them.
struct Fixture {
    database: TypeqlDatabase,
    script: Arc<Script>,
    vault: u16,
}

impl Fixture {
    async fn up() -> Self {
        let server = TypedbServer::shared().await.expect("a TypeDB server");
        let database = TypeqlDatabase::mint(server).await.expect("a test database");
        database.pool().define::<Book>().await.expect("the schema");
        let admin = DriverBackend::connect(database.config())
            .await
            .expect("the administrator connects");
        let logins = vec![Login::minted("first"), Login::minted("second")];
        for login in &logins {
            admin
                .create_user(&login.user, &SecretString::new(login.password.clone()))
                .await
                .expect("a login");
        }
        let script = Arc::new(Script {
            admin,
            logins,
            leased: Mutex::new(0),
            revoked: Mutex::new(Vec::new()),
        });
        let vault = scripted_vault(Arc::clone(&script)).await;
        Self {
            database,
            script,
            vault,
        }
    }

    /// Deletes the logins the case left, so no run leaves one on the shared server.
    async fn down(&self) {
        for login in &self.script.logins {
            // One whose lease was revoked is already gone.
            let _ = self.script.admin.delete_user(&login.user).await;
        }
        self.script.admin.close().await;
    }

    /// The app `www` on `web` and `admin`, its default TypeDB pool leasing from the vault.
    fn settings(&self, web: u16, admin: u16) -> AppSettings {
        let dir = tempdir().expect("a directory");
        let manifest = dir.path().join(AppSettings::MANIFEST);
        write(
            &manifest,
            format!(
                "[server]\ntls = \"terminated_upstream\"\n\
                 [vault]\nenabled = true\naddress = \"http://127.0.0.1:{vault}\"\n\
                 [vault.auth]\nmethod = \"token\"\ntoken = \"root\"\n\
                 [apps.www]\nweb = {{ host = \"127.0.0.1\", port = {web} }}\n\
                 admin = {{ host = \"127.0.0.1\", port = {admin} }}\n\
                 [apps.www.database.typeql]\naddress = \"{address}\"\ndatabase = \"{database}\"\n\
                 [apps.www.database.typeql.credentials]\nsource = \"vault_dynamic\"\nmount = \"{MOUNT}\"\nrole = \"{ROLE}\"\n",
                vault = self.vault,
                address = self.database.config().address,
                database = self.database.name(),
            ),
        )
        .expect("written");
        AppSettings::load_in("www", &manifest, Environment::Development)
            .expect("the manifest loads")
    }

    /// How the first login would connect, once its lease is revoked.
    fn first_login(&self) -> TypeqlConfig {
        let first = &self.script.logins[0];
        let mut config = self.database.config().clone();
        config.username = Some(SecretString::new(first.user.clone()));
        config.password = Some(SecretString::new(first.password.clone()));
        config
    }
}

fn register_pages(router: Router<()>) -> Result<Router<()>, ServerError> {
    router.route(Route::html("/", |_| async { Ok("<p>www</p>".to_owned()) }))
}

/// The status and body of `path` on `port`, once a listener answers it.
async fn fetch(port: u16, path: &str) -> (StatusCode, String) {
    let client = Client::new();
    for _ in 0..200 {
        if let Ok(response) = client
            .get(format!("http://127.0.0.1:{port}{path}"))
            .send()
            .await
        {
            let status = response.status();
            return (status, response.text().await.expect("a body"));
        }
        sleep(Duration::from_millis(50)).await;
    }
    panic!("the listener on {port} never answered");
}

/// Completes when `stopped` is sent to or its sender dropped.
async fn stop_on(stopped: oneshot::Receiver<()>) {
    if stopped.await.is_err() {
        debug!("the stop sender was dropped, so the app stops");
    }
}

/// Waits until the vault was asked to revoke the first lease: the rotation is over.
async fn rotated(script: &Script) {
    for _ in 0..600 {
        if script.revoked().contains(&0) {
            return;
        }
        sleep(Duration::from_millis(100)).await;
    }
    panic!("the first lease was never revoked");
}

/// What one serve of the app showed: its `/metrics`, once the pool was rotated under a
/// repository taken before the rotation.
async fn served_through_a_rotation(fixture: &Fixture) -> String {
    let (web, admin) = (free_port(), free_port());
    let (pools, mut opened) = mpsc::unbounded_channel::<TypeqlPool>();
    let app = App::new("www")
        .pages(register_pages)
        .async_state(move |served: Served| {
            let pools = pools.clone();
            async move {
                let pool = served.typeql_pool("default")?;
                pools.send(pool).expect("the test waits for the pool");
                Ok::<_, AnyError>(())
            }
        });
    let settings = fixture.settings(web, admin);
    let (stop, stopped) = oneshot::channel::<()>();
    let mut serving =
        spawn(async move { app.serve_until(&settings, stop_on(stopped)).await }.in_current_span());

    let pool = select! {
        pool = timeout(Duration::from_secs(60), opened.recv()) => {
            pool.expect("the state is built in time").expect("the state sends its pool")
        }
        outcome = &mut serving => {
            let error = outcome.expect("the app's task ends").expect_err("it stopped early");
            panic!("the app stopped before its state was built: {:?} {error:?}", cause_codes(&error));
        }
    };
    let early = pool.repository::<Book>();
    early
        .insert(&book("Before"))
        .await
        .expect("a write on the first credential");

    rotated(&fixture.script).await;
    early
        .insert(&book("After"))
        .await
        .expect("a write through the repository taken before the rotation");
    assert_eq!(early.count().await.expect("counted"), 2);
    let refused = DriverBackend::connect(&fixture.first_login())
        .await
        .expect_err("the credential the rotation replaced is revoked");
    assert_eq!(refused.error_code(), "TYPEQL_008", "{refused:?}");

    let (status, metrics) = fetch(admin, "/metrics").await;
    assert_eq!(status, StatusCode::OK, "{metrics}");
    stop.send(()).expect("the app is still serving");
    serving
        .await
        .expect("the app's task ends")
        .unwrap_or_else(|error| panic!("{error:?}"));
    metrics
}

/// The pool a binary beside the app opens with `typeql_pool`, held with nothing else, through a
/// rotation; then closed.
async fn held_through_a_rotation(fixture: &Fixture) {
    let settings = fixture.settings(free_port(), free_port());
    let pool = typeql_pool(&settings, "default")
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));
    let books = pool.repository::<Book>();
    books
        .insert(&book("Before"))
        .await
        .expect("a write on the first credential");

    rotated(&fixture.script).await;
    books
        .insert(&book("After"))
        .await
        .expect("a write on the pool after its credential was rotated");
    assert_eq!(books.count().await.expect("counted"), 2);
    let refused = DriverBackend::connect(&fixture.first_login())
        .await
        .expect_err("the credential the rotation replaced is revoked");
    assert_eq!(refused.error_code(), "TYPEQL_008", "{refused:?}");

    pool.close().await;
    assert_eq!(
        fixture.script.revoked(),
        [0, 1],
        "closing the pool revokes the lease it ran on"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pool_opened_beside_the_app_is_rotated_for_as_long_as_it_is_held() {
    let fixture = Arc::new(Fixture::up().await);

    // On a task of its own, so the logins are deleted whether the case passes or panics.
    let case = Arc::clone(&fixture);
    let outcome = spawn(async move { held_through_a_rotation(&case).await }).await;
    fixture.down().await;
    outcome.unwrap_or_else(|panic| resume_unwind(panic.into_panic()));

    assert_eq!(*fixture.script.leased.lock().expect("the lease count"), 2);
}

#[tokio::test(flavor = "multi_thread")]
#[traced_test]
async fn an_app_serves_over_a_typedb_pool_on_a_leased_credential_and_rotates_it() {
    let fixture = Arc::new(Fixture::up().await);

    // On a task of its own, so the logins are deleted whether the case passes or panics.
    let case = Arc::clone(&fixture);
    let outcome =
        spawn(async move { served_through_a_rotation(&case).await }.in_current_span()).await;
    fixture.down().await;
    let metrics = outcome.unwrap_or_else(|panic| resume_unwind(panic.into_panic()));

    assert_eq!(*fixture.script.leased.lock().expect("the lease count"), 2);
    assert!(
        metrics.contains("fundamental_typeql_queries_total"),
        "{metrics}"
    );
    assert!(logs_contain(
        "TypeDB pools lease their credential, so the credential source is opened"
    ));
    assert!(logs_contain("the default TypeDB pool is probed as typeql"));
}
