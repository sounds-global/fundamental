//! An app whose settings name Vault dynamic credentials serves over pools opened on a leased
//! credential, and its admin port's `/metrics` shows each pool.
//!
//! Starts an OpenBao server and a YSQL node with authentication on, so it runs only under the
//! release profile.

use std::error::Error as StdError;
use std::net::TcpListener;
use std::time::Duration;

use fundamental_app::{App, Served};
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, Environment};
use fundamental_server::{HttpContext, Route, Router, ServerError};
use fundamental_sql::sqlx::Row;
use fundamental_test_containers::container_name::OPENBAO_02_LEASES;
use fundamental_test_containers::openbao::OpenBaoServer;
use fundamental_test_containers::sql::SqlAuthNode;
use reqwest::StatusCode;
use serde_json::json;
use tokio::sync::oneshot;
use tracing::debug;
use tracing_test::traced_test;

/// The database role the app's state was built on.
#[derive(Clone)]
struct Role(String);

fn register_pages(router: Router<Role>) -> Result<Router<Role>, ServerError> {
    router.route(Route::html("/", |ctx: HttpContext<Role>| async move {
        Ok(format!("<p>{}</p>", ctx.state().0))
    }))
}

/// The role the default pool connects as.
async fn current_role(served: Served) -> Result<Role, AnyError> {
    let pool = served.pool("default")?;
    let rows = pool.fetch_all("SELECT current_user").await?;
    let role = rows
        .first()
        .map(|row| row.get::<String, _>(0))
        .unwrap_or_default();
    Ok(Role(role))
}

/// A database engine on the shared leases server, its `app` role minting logins on the node.
struct Engine {
    bao: &'static OpenBaoServer,
    node: &'static SqlAuthNode,
    mount: String,
}

impl Engine {
    async fn up() -> Self {
        let node = SqlAuthNode::shared().await.expect("the auth node");
        let bao = OpenBaoServer::shared(OPENBAO_02_LEASES)
            .await
            .expect("the leases server");
        let mount = format!("db-{}", uuid::Uuid::new_v4().simple());
        bao.enable_engine(&mount, "database")
            .await
            .expect("a database engine");
        let host = node.bridge_ip().expect("the node has a bridge address");
        let configured = bao
            .post(
                &format!("{mount}/config/ysql"),
                &json!({
                    "plugin_name": "postgresql-database-plugin",
                    "connection_url": format!(
                        "postgresql://{{{{username}}}}:{{{{password}}}}@{host}:5433/yugabyte?sslmode=disable"
                    ),
                    "username": "yugabyte",
                    "password": node.superuser_password(),
                    "allowed_roles": "*",
                }),
            )
            .await
            .expect("the engine is configured");
        assert!(
            configured.status().is_success(),
            "the engine reaches the node: {}",
            configured.text().await.unwrap_or_default()
        );
        let created = bao
            .post(
                &format!("{mount}/roles/app"),
                &json!({
                    "db_name": "ysql",
                    "creation_statements": [
                        "CREATE ROLE \"{{name}}\" WITH LOGIN PASSWORD '{{password}}';",
                    ],
                    "default_ttl": "1h",
                    "max_ttl": "1h",
                }),
            )
            .await
            .expect("a role");
        assert!(created.status().is_success(), "the app role is created");
        Self { bao, node, mount }
    }

    /// The app `www` on `web` and `admin`, its default pool leasing from this engine.
    fn settings(&self, web: u16, admin: u16) -> AppSettings {
        let dir = tempfile::tempdir().expect("a directory");
        let manifest = dir.path().join(AppSettings::MANIFEST);
        std::fs::write(
            &manifest,
            format!(
                "[server]\ntls = \"terminated_upstream\"\n\
                 [vault]\nenabled = true\naddress = \"{address}\"\n\
                 [vault.auth]\nmethod = \"token\"\ntoken = \"{token}\"\n\
                 [apps.www]\nweb = {{ host = \"127.0.0.1\", port = {web} }}\n\
                 admin = {{ host = \"127.0.0.1\", port = {admin} }}\n\
                 [apps.www.database.sql]\nurl = \"postgresql://127.0.0.1:{node}/yugabyte?sslmode=disable\"\n\
                 acquire_timeout_secs = 5\nmin_connections = 1\n\
                 [apps.www.database.sql.credentials]\nsource = \"vault_dynamic\"\nmount = \"{mount}\"\nrole = \"app\"\n",
                address = self.bao.address(),
                token = self.bao.root_token(),
                node = self.node.port(),
                mount = self.mount,
            ),
        )
        .expect("written");
        AppSettings::load_in("www", &manifest, Environment::Development)
            .expect("the manifest loads")
    }
}

/// A loopback port nothing listens on.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .expect("a free loopback port")
}

/// The status and body of `path` on `port`, once a listener answers it.
async fn fetch(port: u16, path: &str) -> (StatusCode, String) {
    let client = reqwest::Client::new();
    for _ in 0..200 {
        if let Ok(response) = client
            .get(format!("http://127.0.0.1:{port}{path}"))
            .send()
            .await
        {
            let status = response.status();
            return (status, response.text().await.expect("a body"));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the listener on {port} never answered");
}

/// Whether `error`, or a cause in its chain, is a listener's failure to bind its address.
fn taken(error: &AnyError) -> bool {
    let mut link: Option<&(dyn StdError + 'static)> = Some(error);
    while let Some(current) = link {
        if current
            .downcast_ref::<AnyError>()
            .is_some_and(|carried| carried.get().error_code() == "API_010")
        {
            return true;
        }
        link = current.source();
    }
    false
}

/// The front page and `/metrics` of the app served as `engine` configures it, the app stopped
/// cleanly once both answered; tried again on other ports when another test took one first.
async fn front_page_and_metrics(engine: &Engine) -> (String, String) {
    for _ in 0..5 {
        let (web, admin) = (free_port(), free_port());
        if let Some(answers) = serve_once(engine.settings(web, admin), web, admin).await {
            return answers;
        }
        debug!(
            web,
            admin, "another test took a port first, so others are picked"
        );
    }
    panic!("no free ports could be bound in five tries");
}

/// `/` on `web` and `/metrics` on `admin` from the app served as `settings` configure it, the
/// app stopped cleanly once both answered; `None` when the app could not bind a port.
async fn serve_once(settings: AppSettings, web: u16, admin: u16) -> Option<(String, String)> {
    let app = App::new("www")
        .pages(register_pages)
        .async_state(current_role);
    let (stop, stopped) = oneshot::channel::<()>();
    let mut served =
        tokio::spawn(async move { app.serve_until(&settings, stop_on(stopped)).await });
    let ((page_status, page), (metrics_status, metrics)) = tokio::select! {
        answers = async { (fetch(web, "/").await, fetch(admin, "/metrics").await) } => answers,
        outcome = &mut served => {
            bound(outcome.expect("the app's task ends"))?;
            panic!("the app stopped before it was told to");
        }
    };
    let still_serving = stop.send(()).is_ok();
    bound(served.await.expect("the app's task ends"))?;
    assert!(still_serving, "the app stopped before it was told to");
    assert_eq!(page_status, StatusCode::OK, "{page}");
    assert_eq!(metrics_status, StatusCode::OK, "{metrics}");
    Some((page, metrics))
}

/// Completes when `stopped` is sent to or its sender dropped.
async fn stop_on(stopped: oneshot::Receiver<()>) {
    if stopped.await.is_err() {
        debug!("the stop sender was dropped, so the app stops");
    }
}

/// `Some` when a serve ended cleanly, `None` when it could not bind its port.
///
/// # Panics
/// On any other failure, which the test reports.
fn bound(outcome: Result<(), AnyError>) -> Option<()> {
    match outcome {
        Ok(()) => Some(()),
        Err(error) if taken(&error) => None,
        Err(error) => panic!("{error:?}"),
    }
}

#[tokio::test]
#[traced_test]
async fn an_app_serves_over_pools_opened_on_a_leased_credential_and_shows_their_metrics() {
    let engine = Engine::up().await;

    let (page, metrics) = front_page_and_metrics(&engine).await;

    assert!(
        page.contains("<p>v-"),
        "the state was built on a login the vault minted: {page}"
    );
    assert!(
        metrics.contains("fundamental_sql_pool_connections_max{instance=\"default\"} 10"),
        "{metrics}"
    );
    let acquires = metrics
        .lines()
        .find_map(|line| line.strip_prefix("fundamental_sql_connection_acquires_total "))
        .and_then(|count| count.parse::<f64>().ok());
    assert!(
        acquires.is_some_and(|count| count >= 1.0),
        "the state's connection acquire was recorded: {metrics}"
    );
    assert!(logs_contain(
        "pools lease their credential, so the credential source is opened"
    ));
}
