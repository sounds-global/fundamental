use std::time::Duration;

use fundamental_core::secrets::SecretString;
use reqwest::{Client, Method};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

use crate::container_name::MEILISEARCH;
use crate::container_recipe::ContainerRecipe;
use crate::start_container::start_container;
use crate::test_container_error::TestContainerError;

const IMAGE: &str = "getmeili/meilisearch";
const TAG: &str = "v1.60.2";
const API_PORT: u16 = 7700;

/// The master key; the server is never reachable off loopback.
const MASTER_KEY: &str = "fundamental-test-master-key";

const READY_BUDGET: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(100);

/// A Meilisearch server whose indexes stay from one run to the next.
#[derive(Debug)]
pub struct MeilisearchServer {
    address: String,
}

impl MeilisearchServer {
    /// Starts the server, or finds it running, and waits until it answers.
    ///
    /// # Errors
    /// [`TestContainerError::Start`] when Docker will not produce the container, and
    /// [`TestContainerError::NotReady`] when it did and the server never reported healthy.
    pub async fn shared() -> Result<Self, TestContainerError> {
        let started = start_container(&recipe()).await?;
        let server = Self {
            address: format!("http://127.0.0.1:{}", started.ports[0]),
        };
        server.wait_until_ready().await?;
        Ok(server)
    }

    /// The server's address, `http://127.0.0.1:<port>`.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Makes a key for `actions` on every index; answers its uid and the key.
    ///
    /// # Errors
    /// [`TestContainerError::Provision`] if the server refuses.
    pub async fn create_key(
        &self,
        actions: &[&str],
    ) -> Result<(String, SecretString), TestContainerError> {
        let key = json!({ "actions": actions, "indexes": ["*"], "expiresAt": null });
        let made = self.send(Method::POST, "/keys", Some(&key)).await?;
        match (made["uid"].as_str(), made["key"].as_str()) {
            (Some(uid), Some(key)) => Ok((uid.to_owned(), SecretString::new(key.to_owned()))),
            _ => Err(provision("a key", "no uid and key in the answer")),
        }
    }

    /// Deletes every index whose name starts with `prefix`.
    ///
    /// # Errors
    /// [`TestContainerError::Provision`] if the server refuses, or does not finish in time.
    pub async fn delete_indexes(&self, prefix: &str) -> Result<(), TestContainerError> {
        let indexes = self.send(Method::GET, "/indexes?limit=1000", None).await?;
        let names = indexes["results"].as_array().into_iter().flatten();
        for name in names.filter_map(|index| index["uid"].as_str()) {
            if name.starts_with(prefix) {
                let deletion = self
                    .send(Method::DELETE, &format!("/indexes/{name}"), None)
                    .await?;
                self.finish(&deletion["taskUid"]).await?;
            }
        }
        Ok(())
    }

    async fn finish(&self, task: &Value) -> Result<(), TestContainerError> {
        let deadline = Instant::now() + READY_BUDGET;
        while Instant::now() < deadline {
            let state = self
                .send(Method::GET, &format!("/tasks/{task}"), None)
                .await?;
            match state["status"].as_str() {
                Some("succeeded") => return Ok(()),
                Some("enqueued" | "processing") => sleep(POLL).await,
                _ => return Err(provision("a deleted index", &state.to_string())),
            }
        }
        Err(provision("a deleted index", "the task did not finish"))
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, TestContainerError> {
        let failed = |error: reqwest::Error| provision(path, &error.to_string());
        let mut request = Client::new()
            .request(method, format!("{}{path}", self.address))
            .bearer_auth(MASTER_KEY);
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(failed)?;
        let response = response.error_for_status().map_err(failed)?;
        response.json().await.map_err(failed)
    }

    async fn wait_until_ready(&self) -> Result<(), TestContainerError> {
        let deadline = Instant::now() + READY_BUDGET;
        let mut last = String::from("never attempted");
        while Instant::now() < deadline {
            match self.send(Method::GET, "/health", None).await {
                Ok(_) => return Ok(()),
                Err(error) => last = error.to_string(),
            }
            sleep(POLL).await;
        }
        Err(TestContainerError::NotReady {
            engine: IMAGE,
            endpoint: format!("{}/health", self.address),
            waited_secs: READY_BUDGET.as_secs(),
            detail: last,
        })
    }
}

fn provision(fixture: &str, detail: &str) -> TestContainerError {
    TestContainerError::Provision {
        engine: "meilisearch",
        fixture: fixture.to_owned(),
        detail: detail.to_owned(),
    }
}

fn recipe() -> ContainerRecipe {
    ContainerRecipe {
        name: MEILISEARCH.to_owned(),
        image: IMAGE,
        tag: TAG,
        ports: vec![API_PORT],
        cmd: vec![
            "/bin/meilisearch",
            "--no-analytics",
            "--master-key",
            MASTER_KEY,
        ],
        healthcheck: Vec::new(),
        startup_timeout: Duration::from_secs(90),
        files: Vec::new(),
        host_network: false,
    }
}
