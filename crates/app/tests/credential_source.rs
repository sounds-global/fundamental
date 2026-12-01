//! An app whose SQL pools lease their credential from the credential source its settings name,
//! started against a source that cannot be reached, a source it never needs, and none at all.

use std::fs::write;

use fundamental_app::{App, AppError, SyncStore};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment};
use fundamental_server::{Route, Router, ServerError};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::spawn;
use tracing::debug;
use tracing_test::traced_test;

use support::{cause_codes, free_port};

mod support;

/// The app `www`, running only its admin listener, with `sections` added to its manifest.
fn settings(sections: &str) -> AppSettings {
    settings_over("", sections)
}

/// The app `www`, serving its admin port and its web listener (so its state is built), with `sections`
/// added to its manifest.
fn settings_with_state(sections: &str) -> AppSettings {
    let web = free_port();
    settings_over(
        &format!("web = {{ host = \"127.0.0.1\", port = {web} }}\n"),
        sections,
    )
}

/// The app `www` as `listeners` and `sections` of its manifest say.
fn settings_over(listeners: &str, sections: &str) -> AppSettings {
    let dir = tempdir().expect("a directory");
    let manifest = dir.path().join(AppSettings::MANIFEST);
    let admin = free_port();
    write(
        &manifest,
        format!(
            "[server]\ntls = \"terminated_upstream\"\n[apps.www]\nadmin = {{ host = \"127.0.0.1\", port = {admin} }}\n{listeners}{sections}"
        ),
    )
    .expect("written");
    AppSettings::load_in("www", &manifest, Environment::Development).expect("the manifest loads")
}

/// A vault on `port`, logged in to with a token, which asks it nothing.
fn token_vault(port: u16) -> String {
    format!(
        "[vault]\nenabled = true\naddress = \"http://127.0.0.1:{port}\"\n[vault.auth]\nmethod = \"token\"\ntoken = \"root\"\n"
    )
}

/// A vault on `port`, logged in to by AppRole, which asks it for a token.
fn approle_vault(port: u16) -> String {
    format!(
        "[vault]\nenabled = true\naddress = \"http://127.0.0.1:{port}\"\n[vault.auth]\nmethod = \"app_role\"\nrole_id = \"www\"\nsecret_id = \"www-secret\"\n"
    )
}

/// The default pool on `127.0.0.1:1`, its credential leased from the vault's `database` mount.
const LEASED_POOL: &str = "[apps.www.database.sql]\nurl = \"postgresql://127.0.0.1:1/www?sslmode=disable\"\nacquire_timeout_secs = 1\n[apps.www.database.sql.credentials]\nsource = \"vault_dynamic\"\nmount = \"database\"\nrole = \"www\"\n";

/// The default pool on `127.0.0.1:1`, its credential in its URL.
const STATIC_POOL: &str = "[apps.www.database.sql]\nurl = \"postgresql://www:www@127.0.0.1:1/www?sslmode=disable\"\nacquire_timeout_secs = 1\n";

/// How serving `app` as `settings` configure it ends, the app stopped at once if it starts.
async fn start(app: App<()>, settings: &AppSettings) -> Result<(), AnyError> {
    app.serve_until(settings, async {
        debug!("the test stops the app as soon as it serves");
    })
    .await
}

/// Asserts the logs hold exactly one `the app stopped` line, carrying `code` and `cause`.
fn stopped_once_with(lines: &[&str], code: &str, cause: &str) -> Result<(), String> {
    let stopped: Vec<_> = lines
        .iter()
        .filter(|line| line.contains("the app stopped"))
        .collect();
    match stopped.as_slice() {
        [line] if line.contains(code) && line.contains(cause) => Ok(()),
        _ => Err(format!(
            "one stop line carrying {code} and {cause}, got {stopped:?}"
        )),
    }
}

#[tokio::test]
#[traced_test]
async fn an_unreachable_credential_source_stops_the_start_with_a_coded_error() {
    let vault = free_port();
    let settings = settings(&format!("{}{LEASED_POOL}", token_vault(vault)));

    let error = start(App::new("www"), &settings)
        .await
        .expect_err("no credential could be leased");

    assert_eq!(error.get().error_code(), "SERVE_011", "{error:?}");
    assert_eq!(error.get().http_status_code(), 503);
    assert_eq!(
        cause_codes(&error),
        ["SERVE_011", "SQL_020"],
        "the lease's refusal stays in the chain"
    );
    logs_assert(|lines| stopped_once_with(lines, "SERVE_011", "Connection refused"));
}

#[tokio::test]
#[traced_test]
async fn a_credential_source_that_cannot_be_logged_in_to_stops_the_start_with_a_coded_error() {
    let vault = free_port();
    let settings = settings(&format!("{}{LEASED_POOL}", approle_vault(vault)));

    let error = start(App::new("www"), &settings)
        .await
        .expect_err("the vault could not be logged in to");

    assert_eq!(error.get().error_code(), "SERVE_011", "{error:?}");
    logs_assert(|lines| stopped_once_with(lines, "SERVE_011", "auth/approle/login"));
}

#[tokio::test]
#[traced_test]
async fn a_pool_leasing_from_a_disabled_vault_is_refused_naming_its_mount_and_role() {
    let settings = settings(LEASED_POOL);

    let error = start(App::new("www"), &settings)
        .await
        .expect_err("no vault to lease from");

    assert_eq!(error.get().error_code(), "SQL_008", "{error:?}");
    let message = error.get().display_message();
    assert!(message.contains("mount='database'"), "{message}");
    assert!(message.contains("role='www'"), "{message}");
}

#[tokio::test]
#[traced_test]
async fn an_app_whose_pools_name_no_credential_source_never_opens_the_vault() {
    let vault = free_port();
    let settings = settings(&format!("{}{STATIC_POOL}", approle_vault(vault)));

    let error = start(App::new("www"), &settings)
        .await
        .expect_err("the pool's database is not there");

    assert_ne!(error.get().error_code(), "SERVE_011", "{error:?}");
    assert!(
        !logs_contain("auth/approle/login"),
        "the vault was never logged in to"
    );
    assert!(logs_contain("no pool leases its credential"));
}

fundamental_macros::mount_workers! {}

fundamental_macros::mount_slices! {}

/// One page, so the app runs a web listener and its state is built.
fn register_pages(router: Router<()>) -> Result<Router<()>, ServerError> {
    router.route(Route::html("/", |_| async { Ok("<p>www</p>".to_owned()) }))
}

/// The number of `the app logs in to the vault` events in `lines`.
fn logins(lines: &[&str]) -> usize {
    lines
        .iter()
        .filter(|line| line.contains("the app logs in to the vault"))
        .count()
}

#[tokio::test]
#[traced_test]
async fn the_state_and_the_worker_share_one_vault_login() {
    let vault = free_port();
    // A credentials file that is not there refuses the worker's NATS config at once.
    let nats = "[messaging.nats]\nurl = \"nats://127.0.0.1:1\"\ncredentials_path = \"/nonexistent/www.creds\"\n";
    let worker = "[apps.www.worker]\n";
    let settings = settings_with_state(&format!("{}{nats}{worker}", token_vault(vault)));
    let app = App::new("www")
        .pages(register_pages)
        .worker(register_workers)
        .async_state(|served| async move {
            let first = served.vault().await?;
            let again = served.vault().await?;
            assert!(first.is_some() && again.is_some(), "the vault is enabled");
            Ok::<_, AnyError>(())
        });

    let error = start(app, &settings)
        .await
        .expect_err("the worker's NATS credentials are not there");

    assert_ne!(error.get().error_code(), "SERVE_011", "{error:?}");
    logs_assert(|lines| match logins(lines) {
        1 => Ok(()),
        count => Err(format!("one login, got {count}")),
    });
    logs_assert(|lines| {
        let shared = lines.iter().any(|line| {
            line.contains("the app's vault session is shared")
                && line.contains("surface=\"worker\"")
        });
        if shared {
            Ok(())
        } else {
            Err("the worker took the state's vault session".to_owned())
        }
    });
}

#[tokio::test]
#[traced_test]
async fn an_app_that_needs_no_vault_never_logs_in_to_it() {
    let vault = free_port();
    let settings = settings_with_state(&format!("{}{STATIC_POOL}", approle_vault(vault)));
    let app = App::new("www")
        .pages(register_pages)
        .async_state(|_| async { Ok::<_, AnyError>(()) });

    let _ = start(app, &settings).await;

    logs_assert(|lines| match logins(lines) {
        0 => Ok(()),
        count => Err(format!("no login, got {count}")),
    });
}

#[tokio::test]
#[traced_test]
async fn a_state_that_asks_for_a_vault_that_refuses_it_stops_the_start_with_serve_011() {
    let vault = free_port();
    let settings = settings_with_state(&approle_vault(vault));
    let app = App::new("www")
        .pages(register_pages)
        .async_state(|served| async move {
            served.vault().await?;
            Ok::<_, AnyError>(())
        });

    let error = start(app, &settings)
        .await
        .expect_err("the vault could not be logged in to");

    assert_eq!(error.get().error_code(), "SERVE_011", "{error:?}");
    assert_eq!(error.get().http_status_code(), 503);
    logs_assert(|lines| stopped_once_with(lines, "SERVE_011", "auth/approle/login"));
}

#[tokio::test]
#[traced_test]
async fn a_state_that_fails_for_another_reason_is_still_serve_006() {
    let settings = settings_with_state("");
    let app = App::new("www")
        .pages(register_pages)
        .async_state(|_| async { Err::<(), _>(AnyError::new(AppError::Stateless)) });

    let error = start(app, &settings).await.expect_err("the state failed");

    assert_eq!(error.get().error_code(), "SERVE_006", "{error:?}");
}

#[tokio::test]
#[traced_test]
async fn a_worker_whose_vault_login_is_refused_stops_the_start_with_serve_011() {
    let vault = free_port();
    let nats = "[messaging.nats]\nurl = \"nats://127.0.0.1:1\"\n";
    let settings = settings(&format!(
        "{}{nats}[apps.www.worker]\n",
        approle_vault(vault)
    ));
    let app = App::new("www").worker(register_workers);

    let error = start(app, &settings)
        .await
        .expect_err("the vault could not be logged in to");

    // The runtime reports a surface that fails to start as `RUN_001`, the surface's own error
    // under it.
    assert_eq!(
        cause_codes(&error).get(..2),
        Some(["RUN_001", "SERVE_011"].as_slice()),
        "{error:?}"
    );
    logs_assert(|lines| stopped_once_with(lines, "RUN_001", "auth/approle/login"));
}

#[tokio::test]
#[traced_test]
async fn a_sync_server_whose_cql_store_vault_login_is_refused_stops_the_start_with_serve_011() {
    let vault = free_port();
    let sync = free_port();
    let cql = "[apps.www.database.cql]\nhosts = [\"127.0.0.1:1\"]\nkeyspace = \"www\"\n";
    let settings = settings(&format!(
        "{}{cql}[apps.www.sync]\nport = {sync}\n",
        approle_vault(vault)
    ));
    let app = App::new("www")
        .sync(register_slices)
        .sync_store(SyncStore::Cql);

    let error = start(app, &settings)
        .await
        .expect_err("the vault could not be logged in to");

    // The runtime reports a surface that fails to start as `RUN_001`, the surface's own error
    // under it.
    assert_eq!(
        cause_codes(&error).get(..2),
        Some(["RUN_001", "SERVE_011"].as_slice()),
        "{error:?}"
    );
    logs_assert(|lines| stopped_once_with(lines, "RUN_001", "auth/approle/login"));
}

/// A vault that leases every credential it is asked for, on a port of its own.
///
/// Its answers are the shape of a database engine's lease; the pool opened over one connects
/// only to [`welcoming_database`], so nothing here needs a real database.
async fn leasing_vault() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().expect("an address").port();
    spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            spawn(lease(stream));
        }
    });
    port
}

/// Answers one request on `stream` with a lease.
async fn lease(mut stream: TcpStream) {
    let mut request = [0_u8; 4096];
    let _ = stream.read(&mut request).await;
    let body = r#"{"lease_id":"database/creds/www/1","lease_duration":3600,"renewable":true,"data":{"username":"v-www","password":"v-secret"}}"#;
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes()).await;
}

/// A database that lets every login in and answers nothing after, on a port of its own.
async fn welcoming_database() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().expect("an address").port();
    spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            spawn(welcome(stream));
        }
    });
    port
}

/// Lets one connection in, then answers each of its messages as a statement that does nothing.
async fn welcome(mut stream: TcpStream) {
    let mut startup = [0_u8; 4096];
    let _ = stream.read(&mut startup).await;
    // AuthenticationOk, then ReadyForQuery.
    if stream
        .write_all(b"R\0\0\0\x08\0\0\0\0Z\0\0\0\x05I")
        .await
        .is_err()
    {
        return;
    }
    while let Some(reply) = next_reply(&mut stream).await {
        if stream.write_all(reply).await.is_err() {
            return;
        }
    }
}

/// What the database answers to the next message on `stream`; `None` when it ends or is not one
/// the app's pool sends.
async fn next_reply(stream: &mut TcpStream) -> Option<&'static [u8]> {
    let tag = stream.read_u8().await.ok()?;
    let length = stream.read_u32().await.ok()?;
    let mut body = vec![0_u8; (length as usize).saturating_sub(4)];
    stream.read_exact(&mut body).await.ok()?;
    match tag {
        b'P' => Some(b"1\0\0\0\x04"),
        b'D' if body.first() == Some(&b'S') => Some(b"t\0\0\0\x06\0\0n\0\0\0\x04"),
        b'D' => Some(b"n\0\0\0\x04"),
        b'B' => Some(b"2\0\0\0\x04"),
        b'E' => Some(b"C\0\0\0\x08SET\0"),
        b'S' => Some(b"Z\0\0\0\x05I"),
        b'Q' => Some(b"C\0\0\0\x08SET\0Z\0\0\0\x05I"),
        b'C' => Some(b"3\0\0\0\x04"),
        b'H' => Some(b""),
        _ => None,
    }
}

#[tokio::test]
#[traced_test]
async fn a_leasing_pool_and_a_worker_share_one_vault_login() {
    let vault = leasing_vault().await;
    let database = welcoming_database().await;
    let pool = LEASED_POOL.replace("127.0.0.1:1", &format!("127.0.0.1:{database}"));
    let nats = "[messaging.nats]\nurl = \"nats://127.0.0.1:1\"\ncredentials_path = \"/nonexistent/www.creds\"\n";
    let settings = settings(&format!(
        "{}{pool}{nats}[apps.www.worker]\n",
        token_vault(vault)
    ));
    let app = App::new("www").worker(register_workers);

    let error = start(app, &settings)
        .await
        .expect_err("the worker's NATS credentials are not there");

    assert_ne!(error.get().error_code(), "SERVE_011", "{error:?}");
    logs_assert(|lines| match logins(lines) {
        1 => Ok(()),
        count => Err(format!("one login, got {count}")),
    });
    logs_assert(|lines| {
        let shared = lines.iter().any(|line| {
            line.contains("the app's vault session is shared")
                && line.contains("surface=\"worker\"")
        });
        let pools = lines.iter().any(|line| {
            line.contains("the app logs in to the vault") && line.contains("surface=\"pools\"")
        });
        if shared && pools {
            Ok(())
        } else {
            Err("the pools logged in and the worker took their session".to_owned())
        }
    });
}
