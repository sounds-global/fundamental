//! An app opens the TypeDB pools its settings declare, as it opens its SQL pools: checked
//! without connecting, connected before the state is built, and leased through the vault the
//! app's surfaces share. No server is started here: the pools that connect do so to nothing.

use std::collections::HashMap;
use std::fs::write;

use fundamental_app::{App, Served};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment};
use fundamental_macros::Entity;
use fundamental_server::{Route, Router, ServerError};
use fundamental_sql::SqlConnections;
use fundamental_typeql::{TypeqlPool, TypeqlRepository};
use fundamental_typeql_memory::MemoryTypedb;
use tempfile::tempdir;
use tracing::debug;
use tracing_test::traced_test;

use support::{cause_codes, free_port};

mod support;

/// A book, stored in the app's default TypeDB database.
#[derive(Entity, Debug, Clone, PartialEq)]
struct Book {
    #[entity(id)]
    id: String,
    title: String,
}

/// What the app's pages are served over: the pool its books are stored in.
#[derive(Clone)]
struct Library {
    pool: TypeqlPool,
}

impl Library {
    fn books(&self) -> TypeqlRepository<'static, Book> {
        self.pool.repository::<Book>()
    }
}

/// The app's state, as `App::state` builds it and a test builds it over memory pools.
fn library(served: &Served) -> Result<Library, AnyError> {
    Ok(Library {
        pool: served.typeql_pool("default")?,
    })
}

fn register_pages(router: Router<Library>) -> Result<Router<Library>, ServerError> {
    router.route(Route::html("/", |_| async {
        Ok("<p>library</p>".to_owned())
    }))
}

fn app() -> App<Library> {
    App::new("www").pages(register_pages).state(library)
}

fn settings(sections: &str) -> AppSettings {
    let dir = tempdir().expect("a directory");
    let manifest = dir.path().join(AppSettings::MANIFEST);
    let (web, admin) = (free_port(), free_port());
    write(
        &manifest,
        format!(
            "[server]\ntls = \"terminated_upstream\"\n[apps.www]\n\
             web = {{ host = \"127.0.0.1\", port = {web} }}\n\
             admin = {{ host = \"127.0.0.1\", port = {admin} }}\n{sections}"
        ),
    )
    .expect("written");
    AppSettings::load_in("www", &manifest, Environment::Development).expect("the manifest loads")
}

/// A TypeDB pool at an address nothing listens on, its credential in its settings.
const STATIC_POOL: &str = "[apps.www.database.typeql]\naddress = \"127.0.0.1:1\"\ndatabase = \"library\"\nusername = \"www\"\npassword = \"www\"\nrequest_timeout_secs = 1\n";

/// The same pool, leasing its credential.
const LEASED_POOL: &str = "[apps.www.database.typeql]\naddress = \"127.0.0.1:1\"\ndatabase = \"library\"\nrequest_timeout_secs = 1\n[apps.www.database.typeql.credentials]\nsource = \"vault_dynamic\"\nmount = \"database\"\nrole = \"www-typeql\"\n";

/// A vault on `port`, logged in to with a token, which asks it nothing.
fn token_vault(port: u16) -> String {
    format!(
        "[vault]\nenabled = true\naddress = \"http://127.0.0.1:{port}\"\n[vault.auth]\nmethod = \"token\"\ntoken = \"root\"\n"
    )
}

async fn start<S: Clone + Send + Sync + 'static>(
    app: App<S>,
    settings: &AppSettings,
) -> Result<(), AnyError> {
    app.serve_until(settings, async {
        debug!("the test stops the app as soon as it serves");
    })
    .await
}

#[test]
fn a_check_hands_the_state_every_declared_pool_and_connects_none() {
    app()
        .check(&settings(STATIC_POOL))
        .unwrap_or_else(|error| panic!("{error:?}"));
}

#[test]
fn a_check_refuses_a_pool_with_no_credentials_by_its_name() {
    let unsigned =
        "[apps.www.database.typeql]\naddress = \"127.0.0.1:1\"\ndatabase = \"library\"\n";

    let refused = app()
        .check(&settings(unsigned))
        .expect_err("no credentials");

    assert_eq!(refused.get().error_code(), "TYPEQL_015", "{refused:?}");
    let developer = refused.get().developer_message().unwrap_or_default();
    assert!(
        developer.contains("the `default` connection"),
        "{developer}"
    );
}

#[test]
fn a_state_that_asks_for_a_pool_the_app_does_not_declare_is_refused() {
    let refused = app().check(&settings("")).expect_err("no pool");

    assert_eq!(refused.get().error_code(), "TYPEQL_015", "{refused:?}");
    let developer = refused.get().developer_message().unwrap_or_default();
    assert!(developer.contains("'default'"), "{developer}");
}

#[tokio::test]
#[traced_test]
async fn an_app_that_declares_no_typedb_pool_opens_none() {
    let app = App::new("www")
        .pages(|router: Router<()>| {
            router.route(Route::html("/", |_| async { Ok("<p>www</p>".to_owned()) }))
        })
        .state(|served: &Served| {
            assert!(served.typeql_connections().instances().is_empty());
            Ok(())
        });

    start(app, &settings(""))
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));

    assert!(logs_contain(
        "the app declares no TypeDB pool, so none is opened"
    ));
    assert!(logs_contain(
        "the app has no default TypeDB pool, so readiness has no typeql probe"
    ));
}

/// Under nextest the process is this test's own, so nothing but the serve installed it.
#[tokio::test]
async fn an_app_that_opens_no_typedb_pool_still_serves_on_aws_lc_rs() {
    let app = App::new("www")
        .pages(|router: Router<()>| {
            router.route(Route::html("/", |_| async { Ok("<p>www</p>".to_owned()) }))
        })
        .state(|_: &Served| Ok(()));

    start(app, &settings(""))
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));

    // TypeDB's driver and the test engine compile ring into rustls beside aws-lc-rs, so a
    // configuration that names no provider is built only once one is installed.
    let unnamed = rustls::ClientConfig::builder()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
    assert!(
        unnamed
            .crypto_provider()
            .kx_groups
            .iter()
            .any(|group| group.name() == rustls::NamedGroup::X25519MLKEM768),
        "the provider of the process is not aws-lc-rs: it has no X25519MLKEM768"
    );
}

#[tokio::test]
#[traced_test]
async fn a_pool_whose_server_does_not_answer_stops_the_start_before_the_state_is_built() {
    let error = start(app(), &settings(STATIC_POOL))
        .await
        .expect_err("nothing listens there");

    assert_eq!(error.get().error_code(), "TYPEQL_008", "{error:?}");
    assert!(!logs_contain("the app's state is built"));
    assert!(logs_contain(
        "no TypeDB pool leases its credential, so no credential source is opened"
    ));
}

#[tokio::test]
#[traced_test]
async fn an_unreachable_credential_source_stops_the_start_with_a_coded_error() {
    let vault = free_port();
    let settings = settings(&format!("{}{LEASED_POOL}", token_vault(vault)));

    let error = start(app(), &settings)
        .await
        .expect_err("no credential could be leased");

    assert_eq!(error.get().error_code(), "SERVE_011", "{error:?}");
    assert_eq!(error.get().http_status_code(), 503);
    assert_eq!(
        cause_codes(&error),
        ["SERVE_011", "TYPEQL_033"],
        "the lease's refusal stays in the chain"
    );
    assert!(logs_contain(
        "TypeDB pools lease their credential, so the credential source is opened"
    ));
    logs_assert(|lines| {
        let logged_in = lines.iter().any(|line| {
            line.contains("the app logs in to the vault")
                && line.contains("surface=\"typeql_pools\"")
        });
        if logged_in {
            Ok(())
        } else {
            Err("the TypeDB pools logged in to the vault".to_owned())
        }
    });
}

#[tokio::test]
async fn a_pool_leasing_from_a_disabled_vault_is_refused_naming_its_mount_and_role() {
    let error = start(app(), &settings(LEASED_POOL))
        .await
        .expect_err("no vault to lease from");

    assert_eq!(error.get().error_code(), "TYPEQL_015", "{error:?}");
    let developer = error.get().developer_message().unwrap_or_default();
    assert!(developer.contains("mount='database'"), "{developer}");
    assert!(developer.contains("role='www-typeql'"), "{developer}");
}

#[tokio::test]
async fn a_state_is_built_over_memory_pools_and_stores_through_its_repository() {
    let connections = MemoryTypedb::connections([]).expect("an engine");
    connections
        .pool_for_domain("default")
        .expect("the default pool")
        .define::<Book>()
        .await
        .expect("the schema");
    let served = Served::new(
        settings(""),
        SqlConnections::new(None, HashMap::new()),
        Vec::new(),
    )
    .with_typeql(connections);

    let library = library(&served).expect("the state the app serves over");
    let dune = Book {
        id: "dune".to_owned(),
        title: "Dune".to_owned(),
    };
    library.books().insert(&dune).await.expect("stored");

    assert_eq!(
        library.books().find(&dune.id).await.expect("read"),
        Some(dune)
    );
}
