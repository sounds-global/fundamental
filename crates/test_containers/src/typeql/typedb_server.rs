use std::time::Duration;

use fundamental_db::ephemeral::stale_cutoff;
use fundamental_typeql::test_support::{drop_stale_test_databases, test_node_config};
use fundamental_typeql::{DriverBackend, TypeqlConfig};
use tokio::sync::OnceCell;
use tracing::{info, warn};

use crate::container_name::TYPEDB;
use crate::container_recipe::ContainerRecipe;
use crate::once_per_run::once_per_run;
use crate::start_container::start_container;
use crate::test_container_error::TestContainerError;

/// The pinned TypeDB image: the server the pinned driver speaks to.
///
/// An immutable patch tag, the same version as the `typedb-driver` crate.
const IMAGE: &str = "typedb/typedb";
const TAG: &str = "3.15.0";

/// The gRPC port, inside the container.
const GRPC_PORT: u16 = 1729;

/// How long the host-side readiness poll may wait for the server to answer a driver.
const READY_BUDGET: Duration = Duration::from_secs(60);

/// What marks a database on the test server as this harness's to remove.
///
/// The sweep removes only databases with this prefix that are also old enough.
pub(super) const DATABASE_PREFIX: &str = "t_";

/// The database a connection names while none of a test's own exists yet.
///
/// Never created: listing, creating and deleting databases need no database.
const NO_DATABASE: &str = "t_none";

static SERVER: OnceCell<TypedbServer> = OnceCell::const_new();

/// The TypeDB server every suite shares.
///
/// One for all binaries: each test takes a database of its own on it, with
/// [`TypeqlDatabase`](super::TypeqlDatabase).
#[derive(Debug)]
pub struct TypedbServer {
    address: String,
}

impl TypedbServer {
    /// Brings the server up on first use and returns it.
    ///
    /// # Errors
    /// Returns [`TestContainerError::Start`] when Docker will not produce the container,
    /// and [`TestContainerError::NotReady`] when it did and the server never answered.
    pub async fn shared() -> Result<&'static Self, TestContainerError> {
        SERVER
            .get_or_try_init(|| async {
                let started = start_container(&recipe()).await?;
                let server = Self {
                    address: format!("127.0.0.1:{}", started.ports[0]),
                };
                server.wait_until_ready().await?;
                once_per_run(TYPEDB, || server.sweep()).await;
                Ok(server)
            })
            .await
    }

    /// The `host:port` the server answers on.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// A config for `database` on this server: unencrypted, with the image's credentials.
    #[must_use]
    pub fn config(&self, database: &str) -> TypeqlConfig {
        test_node_config(self.address.clone(), database)
    }

    /// A connection that names no database of a test's, for creating one.
    pub(super) fn admin_config(&self) -> TypeqlConfig {
        self.config(NO_DATABASE)
    }

    /// Removes the databases earlier runs left behind, by the age in their names.
    #[expect(
        clippy::cognitive_complexity,
        reason = "one match with a log event per arm; the macros' expansion is what is counted"
    )]
    async fn sweep(&self) {
        let cutoff = stale_cutoff(DATABASE_PREFIX);
        let swept = drop_stale_test_databases(&self.admin_config(), DATABASE_PREFIX, &cutoff).await;
        match swept {
            Ok(removed) => info!(
                removed,
                "test containers: swept the TypeDB databases earlier runs left"
            ),
            Err(error) => warn!(?error, "test containers: could not sweep TypeDB databases"),
        }
    }

    /// Polls until the server answers a driver, or gives up after [`READY_BUDGET`].
    ///
    /// The image has no probe binary, and reuse applies no wait strategy anyway.
    async fn wait_until_ready(&self) -> Result<(), TestContainerError> {
        let deadline = tokio::time::Instant::now() + READY_BUDGET;
        let mut last = String::from("never attempted");
        while tokio::time::Instant::now() < deadline {
            match self.list_databases().await {
                Ok(()) => return Ok(()),
                Err(detail) => last = detail,
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Err(TestContainerError::NotReady {
            engine: IMAGE,
            endpoint: self.address.clone(),
            waited_secs: READY_BUDGET.as_secs(),
            detail: last,
        })
    }

    /// One authenticated round trip: the listing of the server's databases.
    async fn list_databases(&self) -> Result<(), String> {
        let backend = DriverBackend::connect(&self.admin_config())
            .await
            .map_err(|error| format!("{error:?}"))?;
        backend
            .database_names()
            .await
            .map(|_| ())
            .map_err(|error| format!("{error:?}"))
    }
}

/// What the server runs.
///
/// The arguments follow the image's entry point. Both reports are off: a test server tells
/// nobody that it ran.
fn recipe() -> ContainerRecipe {
    ContainerRecipe {
        name: TYPEDB.to_owned(),
        image: IMAGE,
        tag: TAG,
        ports: vec![GRPC_PORT],
        cmd: vec![
            "--diagnostics.reporting.metrics=false",
            "--diagnostics.reporting.errors=false",
        ],
        healthcheck: Vec::new(),
        startup_timeout: Duration::from_secs(120),
        files: Vec::new(),
        host_network: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_tag_is_immutable() {
        assert!(
            TAG.matches('.').count() >= 2,
            "{TAG} is a series tag, not a patch version; it moves under us"
        );
    }

    #[test]
    fn the_server_reports_nothing_about_a_test_run() {
        let cmd = recipe().cmd;
        assert!(cmd.contains(&"--diagnostics.reporting.metrics=false"));
        assert!(cmd.contains(&"--diagnostics.reporting.errors=false"));
    }

    #[test]
    fn only_the_grpc_port_is_published() {
        assert_eq!(recipe().ports, [GRPC_PORT]);
        assert_eq!(recipe().name, TYPEDB);
    }

    #[test]
    fn the_placeholder_database_is_one_the_sweep_never_takes_for_a_minted_name() {
        // A minted name carries a stamp after the prefix; this one does not sort before any.
        assert!(NO_DATABASE.starts_with(DATABASE_PREFIX));
        assert!(NO_DATABASE > stale_cutoff(DATABASE_PREFIX).as_str());
    }
}
