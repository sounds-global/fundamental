use crate::{MeilisearchSettings, SearchError};
use fundamental_core::secrets::SecretString;
use reqwest::redirect::Policy;
use reqwest::{Client, Method, Response, StatusCode, Url};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io;
use std::net::IpAddr;
use std::time::Duration;

/// The most bytes of an answer that are read.
const MAX_ANSWER_BYTES: usize = 32 * 1024 * 1024;

/// The engine's HTTP interface: one request, one answer or a typed error.
pub(super) struct Engine {
    address: String,
    client: Client,
}

/// How the engine describes a refusal or a failed task. Its message can hold a document's text,
/// so it is not read.
#[derive(Debug, Deserialize)]
pub(super) struct EngineProblem {
    pub(super) code: String,
}

impl Engine {
    /// Refuses an address that would send a key without TLS over a network.
    pub(super) fn new(
        settings: &MeilisearchSettings,
        timeout: Duration,
    ) -> Result<Self, SearchError> {
        let invalid = |problem| SearchError::InvalidSettings { problem };
        let url = Url::parse(&settings.address).map_err(|_| invalid("the address is not a URL"))?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err(invalid("the address carries credentials"));
        }
        let https = match url.scheme() {
            "https" => true,
            "http" if is_loopback(&url) => false,
            _ => {
                return Err(invalid(
                    "the address must be https unless its host is a loopback address",
                ));
            }
        };
        let client = Client::builder()
            .user_agent("fundamental-search")
            .timeout(timeout)
            .redirect(Policy::none())
            .https_only(https)
            .build()
            .map_err(|_| invalid("no HTTP client can be built"))?;
        Ok(Self {
            address: url.as_str().trim_end_matches('/').to_owned(),
            client,
        })
    }

    pub(super) async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        key: &SecretString,
    ) -> Result<T, SearchError> {
        self.send(Method::GET, path, key, None::<&()>).await
    }

    pub(super) async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        key: &SecretString,
        body: Option<&impl Serialize>,
    ) -> Result<T, SearchError> {
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.address))
            .bearer_auth(key.expose());
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(not_answered)?;
        let status = response.status();
        let answer = read(response).await?;
        if status.is_success() {
            return serde_json::from_slice(&answer).map_err(|error| {
                // Only the place: the error's own text can quote a document.
                SearchError::UnreadableAnswer {
                    problem: format!(
                        "not the JSON expected at line {}, column {}",
                        error.line(),
                        error.column()
                    ),
                }
            });
        }
        let code = serde_json::from_slice::<EngineProblem>(&answer)
            .map_or_else(|_| "unknown".to_owned(), |problem| problem.code);
        Err(refusal(status, code))
    }
}

fn refusal(status: StatusCode, code: String) -> SearchError {
    let retryable = [StatusCode::REQUEST_TIMEOUT, StatusCode::TOO_MANY_REQUESTS];
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => SearchError::EngineKeyRefused { code },
        _ if status.is_server_error() || retryable.contains(&status) => SearchError::EngineFailed {
            http: status.as_u16(),
            code,
        },
        _ => SearchError::EngineRefused {
            http: status.as_u16(),
            code,
        },
    }
}

async fn read(mut response: Response) -> Result<Vec<u8>, SearchError> {
    let mut answer = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(not_answered)? {
        if answer.len() + chunk.len() > MAX_ANSWER_BYTES {
            return Err(SearchError::UnreadableAnswer {
                problem: format!("larger than {MAX_ANSWER_BYTES} bytes"),
            });
        }
        answer.extend_from_slice(&chunk);
    }
    Ok(answer)
}

fn not_answered(error: reqwest::Error) -> SearchError {
    if error.is_timeout() {
        SearchError::EngineTimeout
    } else {
        SearchError::EngineUnreachable {
            source: io::Error::other(error),
        }
    }
}

fn is_loopback(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}
