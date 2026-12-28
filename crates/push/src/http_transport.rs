use crate::PushError;
use crate::public_addresses::PublicAddresses;
use crate::transport::{Reply, Transport};
use reqwest::header::RETRY_AFTER;
use reqwest::redirect::Policy;
use reqwest::{Client, Request, Response, retry};
use std::error::Error as StdError;
use std::io;
use std::iter::successors;
use std::time::Duration;
use tracing::{debug, warn};

/// The most bytes read of an answer's body.
const MAX_BODY_LEN: usize = 1024;

/// Posts over HTTP, to public addresses only.
#[derive(Debug)]
pub(crate) struct HttpTransport(Client);

impl HttpTransport {
    /// A transport that gives up on a request after `timeout`.
    pub(crate) fn new(timeout: Duration) -> Result<Self, PushError> {
        Client::builder()
            .timeout(timeout)
            .redirect(Policy::none())
            .retry(retry::never())
            // A proxy would look the host up itself, past the check of its addresses.
            .no_proxy()
            .dns_resolver(PublicAddresses)
            .build()
            .map(Self)
            .map_err(|cause| PushError::HttpClient {
                cause: io::Error::other(cause),
            })
    }
}

impl Transport for HttpTransport {
    async fn post(&self, request: Request) -> Result<Reply, PushError> {
        match self.0.execute(request).await {
            Ok(mut response) => Ok(Reply::Answer {
                status: response.status(),
                retry_after: response
                    .headers()
                    .get(RETRY_AFTER)
                    .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned()),
                body: start_of_body(&mut response).await,
            }),
            Err(error) => {
                let error = error.without_url();
                if let Some(refused) = private_address(&error) {
                    return Err(refused);
                }
                warn!(
                    timed_out = error.is_timeout(),
                    error = &error as &dyn StdError,
                    "push service not reached"
                );
                Ok(Reply::Unreachable)
            }
        }
    }
}

/// The resolver's refusal, when that is what stopped the request.
fn private_address(error: &reqwest::Error) -> Option<PushError> {
    successors(Some(error as &(dyn StdError + 'static)), |error| {
        (*error).source()
    })
    .find_map(|error| match error.downcast_ref() {
        Some(PushError::PrivateAddress { host, address }) => Some(PushError::PrivateAddress {
            host: host.clone(),
            address: *address,
        }),
        _ => None,
    })
}

async fn start_of_body(response: &mut Response) -> String {
    let mut body = Vec::new();
    while body.len() < MAX_BODY_LEN {
        match response.chunk().await {
            Ok(Some(chunk)) => body.extend_from_slice(&chunk),
            Ok(None) => break,
            Err(error) => {
                let error = error.without_url();
                debug!(
                    error = &error as &dyn StdError,
                    "the push service's answer broke off; its status counts"
                );
                break;
            }
        }
    }
    body.truncate(MAX_BODY_LEN);
    String::from_utf8_lossy(&body).into_owned()
}

#[cfg(test)]
mod tests {
    use super::{HttpTransport, MAX_BODY_LEN};
    use crate::PushError;
    use crate::transport::{Reply, Transport as _};
    use fundamental_core::Error as _;
    use reqwest::{Method, Request};
    use std::net::SocketAddr;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::{TcpListener, TcpStream};
    use tracing_test::traced_test;

    const LONG: Duration = Duration::from_secs(20);

    async fn post(to: &str, timeout: Duration) -> Result<Reply, PushError> {
        let url = to.parse().expect("a URL");
        HttpTransport::new(timeout)
            .expect("a transport")
            .post(Request::new(Method::POST, url))
            .await
    }

    /// A server on this machine that answers each request with `head`, then with `filler` for as
    /// long as it is read. An IP address in a URL is dialled without the resolver.
    async fn server(head: &'static str, filler: &'static [u8]) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("an address");
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                respond(stream, head, filler).await;
            }
        });
        address
    }

    async fn respond(mut stream: TcpStream, head: &str, filler: &[u8]) {
        let mut request = [0; 4096];
        let read = stream.read(&mut request).await.expect("a request");
        assert!(read > 0);
        stream.write_all(head.as_bytes()).await.expect("the head");
        while !filler.is_empty() && stream.write_all(filler).await.is_ok() {}
    }

    #[tokio::test]
    async fn a_redirect_is_an_answer_and_is_not_followed() {
        let address = server(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: /else\r\nRetry-After: 7\r\nContent-Length: 0\r\n\r\n",
            b"",
        )
        .await;
        let reply = post(&format!("http://{address}/"), LONG).await;
        let Ok(Reply::Answer {
            status,
            retry_after,
            ..
        }) = reply
        else {
            panic!("an answer, not {reply:?}");
        };
        assert_eq!(status, 307);
        assert_eq!(retry_after.as_deref(), Some("7"));
    }

    #[tokio::test]
    async fn a_body_without_end_is_read_up_to_the_limit() {
        let address = server("HTTP/1.1 400 Bad Request\r\n\r\n", &[b'a'; 700]).await;
        let reply = post(&format!("http://{address}/"), LONG).await;
        let Ok(Reply::Answer { status, body, .. }) = reply else {
            panic!("an answer, not {reply:?}");
        };
        assert_eq!(status, 400);
        assert_eq!(body, "a".repeat(MAX_BODY_LEN));
    }

    #[tokio::test]
    #[traced_test]
    async fn a_connection_that_fails_is_unreachable_and_its_path_is_not_logged() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("an address");
        drop(listener);
        let reply = post(&format!("http://{address}/the-path"), LONG).await;
        assert!(matches!(reply, Ok(Reply::Unreachable)), "{reply:?}");
        assert!(logs_contain("push service not reached"));
        assert!(logs_contain("timed_out=false"));
        assert!(!logs_contain("the-path"));
    }

    #[tokio::test]
    #[traced_test]
    async fn a_server_that_takes_longer_than_the_time_limit_is_unreachable() {
        // Never accepted: the system completes the connection and nothing answers.
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("an address");
        let reply = post(&format!("http://{address}/"), Duration::from_millis(100)).await;
        assert!(matches!(reply, Ok(Reply::Unreachable)), "{reply:?}");
        assert!(logs_contain("timed_out=true"));
    }

    #[tokio::test]
    async fn a_host_that_resolves_to_this_machine_is_refused() {
        let address = server("HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n", b"").await;
        let error = post(&format!("http://localhost:{}/", address.port()), LONG)
            .await
            .expect_err("a local address");
        assert!(
            matches!(&error, PushError::PrivateAddress { host, address }
                if host == "localhost" && address.is_loopback()),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "PUSH_019");
        assert_eq!(error.http_status_code(), 502);
    }
}
