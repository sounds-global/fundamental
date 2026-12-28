use crate::encrypt::encrypt;
use crate::http_transport::HttpTransport;
use crate::transport::{Reply, Transport};
use crate::vapid_signer::VapidSigner;
use crate::{
    PushError, PushMessage, PushOutcome, PushSender, PushSubscription, PushUrgency, WebPushSettings,
};
use httpdate::parse_http_date;
use p256::elliptic_curve::common::getrandom::SysRng;
use reqwest::header::{AUTHORIZATION, CONTENT_ENCODING, HeaderValue};
use reqwest::{Method, Request, StatusCode};
use std::error::Error as StdError;
use std::time::{Duration, SystemTime};
use tracing::{debug, instrument, warn};
use url::Url;

/// The [`PushSender`] that speaks Web Push to every browser's push service.
///
/// It encrypts a message for its subscription (RFC 8291), signs the request with the app's VAPID
/// key (RFC 8292) and posts it (RFC 8030), once. A push service that is not reached, or not within
/// the time limit, is [`PushOutcome::TryAgain`].
///
/// It connects to the push services itself and uses no proxy, whatever the environment says, so
/// that a host that resolves to a private or local network is always refused.
///
/// One sender serves a whole app: it keeps its connections and signatures for the next message.
#[derive(Debug)]
pub struct WebPushSender(Adapter<HttpTransport>);

impl WebPushSender {
    /// A sender with the app's settings.
    ///
    /// # Errors
    ///
    /// [`PushError::InvalidPrivateKey`] or [`PushError::InvalidContact`] when a setting is not
    /// valid, and [`PushError::HttpClient`] when the HTTP client cannot be made.
    #[instrument(name = "fundamental.push.web.new", skip_all, fields(timeout_secs = settings.timeout_secs))]
    pub fn new(settings: &WebPushSettings) -> Result<Self, PushError> {
        Ok(Self(Adapter {
            signer: VapidSigner::new(settings)?,
            transport: HttpTransport::new(Duration::from_secs(settings.timeout_secs.get()))?,
        }))
    }

    /// The public half of the app's key, in the form the browser's `pushManager.subscribe` takes
    /// as its `applicationServerKey`.
    #[must_use]
    pub fn public_key(&self) -> &str {
        self.0.signer.public_key()
    }
}

impl PushSender for WebPushSender {
    async fn send(
        &self,
        subscription: &PushSubscription,
        message: &PushMessage,
    ) -> Result<PushOutcome, PushError> {
        self.0.send(subscription, message).await
    }
}

/// The sender over any transport.
#[derive(Debug)]
struct Adapter<T> {
    signer: VapidSigner,
    transport: T,
}

impl<T: Transport> PushSender for Adapter<T> {
    #[instrument(name = "fundamental.push.web.send", skip(self))]
    async fn send(
        &self,
        subscription: &PushSubscription,
        message: &PushMessage,
    ) -> Result<PushOutcome, PushError> {
        let body = encrypt(subscription, message, &mut SysRng)?;
        let address = subscription.url();
        let origin = address.origin().ascii_serialization();

        let mut request = Request::new(Method::POST, address.clone());
        *request.body_mut() = Some(body.into());
        let headers = request.headers_mut();
        headers.insert(CONTENT_ENCODING, HeaderValue::from_static("aes128gcm"));
        headers.insert("ttl", message.ttl().as_secs().into());
        headers.insert("urgency", HeaderValue::from_static(urgency(message)));
        if let Some(topic) = message.topic() {
            let topic = HeaderValue::from_str(topic.as_str())
                .expect("a topic's characters are allowed in a header");
            headers.insert("topic", topic);
        }
        headers.insert(
            AUTHORIZATION,
            self.signer.authorization(&origin, SystemTime::now()),
        );

        match self.transport.post(request).await? {
            Reply::Unreachable => Ok(PushOutcome::TryAgain { after: None }),
            Reply::Answer {
                status,
                retry_after,
                body,
            } => {
                let outcome = outcome(status, retry_after.as_deref());
                debug!(status = status.as_u16(), ?outcome, "push service answered");
                if !matches!(outcome, PushOutcome::Delivered | PushOutcome::Gone) {
                    warn_not_taken(status, outcome, &without_secrets(&body, address));
                }
                Ok(outcome)
            }
        }
    }
}

fn urgency(message: &PushMessage) -> &'static str {
    match message.urgency() {
        PushUrgency::VeryLow => "very-low",
        PushUrgency::Low => "low",
        PushUrgency::Normal => "normal",
        PushUrgency::High => "high",
    }
}

fn outcome(status: StatusCode, retry_after: Option<&str>) -> PushOutcome {
    match status.as_u16() {
        201 | 202 => PushOutcome::Delivered,
        404 | 410 => PushOutcome::Gone,
        429 | 500..=599 => PushOutcome::TryAgain {
            after: retry_after.and_then(|value| delay(value, SystemTime::now())),
        },
        _ => PushOutcome::Refused,
    }
}

fn warn_not_taken(status: StatusCode, outcome: PushOutcome, reason: &str) {
    warn!(status = status.as_u16(), ?outcome, reason, "push not taken");
}

/// The time to wait that a `Retry-After` gives, as seconds or as a date (RFC 9110, section 10.2.3).
fn delay(retry_after: &str, now: SystemTime) -> Option<Duration> {
    if let Ok(seconds) = retry_after.parse() {
        return Some(Duration::from_secs(seconds));
    }
    match parse_http_date(retry_after) {
        // A date that has passed asks for no wait.
        Ok(date) => Some(date.duration_since(now).unwrap_or_default()),
        Err(error) => {
            warn!(
                retry_after,
                error = &error as &dyn StdError,
                "ignoring a Retry-After that is neither seconds nor a date"
            );
            None
        }
    }
}

/// `body` fit for a log line: a push service may repeat the request in it, so each word that is
/// also in the address's path, or is as long as the parts of a signature are, shows as `…`.
fn without_secrets(body: &str, address: &Url) -> String {
    let between = |c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let secret: Vec<&str> = address[url::Position::BeforePath..]
        .split(between)
        .filter(|word| !word.is_empty())
        .collect();
    body.split_inclusive(between)
        .map(|piece| {
            let word = piece.trim_end_matches(between);
            if word.len() > 24 || secret.contains(&word) {
                piece.replace(word, "…")
            } else {
                piece.to_owned()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Adapter, WebPushSender, delay};
    use crate::transport::{Reply, Transport};
    use crate::vapid_signer::VapidSigner;
    use crate::{
        Conformance, PushError, PushMessage, PushOutcome, PushSender as _, PushServiceHosts,
        PushSubscription, PushTopic, PushUrgency, WebPushSettings, generate_vapid_key,
    };
    use reqwest::{Method, Request, StatusCode};
    use std::sync::Mutex;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use tracing_test::traced_test;

    const ADDRESS: &str = "https://fcm.googleapis.com/fcm/send/the-path?token=the-token";

    /// Gives every request the same reply and keeps it.
    #[derive(Debug)]
    struct Script {
        reply: Reply,
        requests: Mutex<Vec<Request>>,
    }

    impl Transport for Script {
        async fn post(&self, request: Request) -> Result<Reply, PushError> {
            self.requests.lock().expect("the requests").push(request);
            Ok(self.reply.clone())
        }
    }

    fn settings() -> WebPushSettings {
        let key = generate_vapid_key().expect("a key");
        WebPushSettings::new(key, "mailto:push@example.com")
    }

    fn scripted(settings: &WebPushSettings, reply: Reply) -> Adapter<Script> {
        Adapter {
            signer: VapidSigner::new(settings).expect("a signer"),
            transport: Script {
                reply,
                requests: Mutex::default(),
            },
        }
    }

    fn answer(status: u16, retry_after: Option<&str>, body: &str) -> Reply {
        Reply::Answer {
            status: StatusCode::from_u16(status).expect("a status"),
            retry_after: retry_after.map(str::to_owned),
            body: body.to_owned(),
        }
    }

    fn subscription() -> PushSubscription {
        let json = format!(
            r#"{{"endpoint":"{ADDRESS}","keys":{{"p256dh":"BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4","auth":"BTBZMqHH6r4Tts7J_aSIgg"}}}}"#
        );
        PushSubscription::from_json(&json, &PushServiceHosts::default()).expect("a subscription")
    }

    fn message() -> PushMessage {
        PushMessage::new(b"hello".to_vec(), Duration::from_secs(90)).expect("a message")
    }

    async fn outcome_of(reply: Reply) -> PushOutcome {
        scripted(&settings(), reply)
            .send(&subscription(), &message())
            .await
            .expect("an outcome")
    }

    #[tokio::test]
    async fn the_request_carries_the_coding_the_options_and_the_signature() {
        let sender = scripted(&settings(), answer(201, None, ""));
        let topic = PushTopic::new("order-42").expect("a topic");
        let plain = message();
        let urgent = message()
            .with_urgency(PushUrgency::VeryLow)
            .with_topic(topic);
        for message in [&plain, &urgent] {
            let outcome = sender.send(&subscription(), message).await;
            assert_eq!(outcome.expect("an outcome"), PushOutcome::Delivered);
        }

        let requests = sender.transport.requests.lock().expect("the requests");
        let authorization = sender
            .signer
            .authorization("https://fcm.googleapis.com", SystemTime::now());
        let expected = [("normal", None), ("very-low", Some("order-42"))];
        assert_eq!(requests.len(), expected.len());
        for (request, (urgency, topic)) in requests.iter().zip(expected) {
            assert_eq!(request.method(), Method::POST);
            assert_eq!(request.url().as_str(), ADDRESS);
            let header = |name| Some(request.headers().get(name)?.to_str().expect("text"));
            assert_eq!(header("content-encoding"), Some("aes128gcm"));
            assert_eq!(header("ttl"), Some("90"));
            assert_eq!(header("urgency"), Some(urgency));
            assert_eq!(header("topic"), topic);
            assert_eq!(header("authorization"), authorization.to_str().ok());
            let body = request.body().and_then(|body| body.as_bytes());
            assert_eq!(body.expect("a body").len(), 86 + b"hello".len() + 17);
        }
    }

    #[tokio::test]
    async fn each_answer_gives_its_outcome() {
        let after = Some(Duration::from_secs(120));
        for (status, retry_after, expected) in [
            (201, None, PushOutcome::Delivered),
            (202, None, PushOutcome::Delivered),
            (404, None, PushOutcome::Gone),
            (410, None, PushOutcome::Gone),
            (429, Some("120"), PushOutcome::TryAgain { after }),
            (429, None, PushOutcome::TryAgain { after: None }),
            (500, None, PushOutcome::TryAgain { after: None }),
            (503, Some("120"), PushOutcome::TryAgain { after }),
            (503, Some("soon"), PushOutcome::TryAgain { after: None }),
            (200, None, PushOutcome::Refused),
            (307, None, PushOutcome::Refused),
            (400, Some("120"), PushOutcome::Refused),
            (403, None, PushOutcome::Refused),
            (413, None, PushOutcome::Refused),
        ] {
            let outcome = outcome_of(answer(status, retry_after, "")).await;
            assert_eq!(outcome, expected, "{status} {retry_after:?}");
        }
    }

    #[test]
    fn a_retry_after_is_read_as_seconds_and_as_a_date() {
        // Sun, 06 Nov 1994 08:49:37 GMT, the example of RFC 9110.
        let date = UNIX_EPOCH + Duration::from_secs(784_111_777);
        let minute = Duration::from_secs(60);
        let written = "Sun, 06 Nov 1994 08:49:37 GMT";
        assert_eq!(delay("120", date), Some(2 * minute));
        assert_eq!(delay(written, date - minute), Some(minute));
        assert_eq!(delay(written, date + minute), Some(Duration::ZERO));
        assert_eq!(delay("-1", date), None);
    }

    #[tokio::test]
    async fn a_push_service_that_is_not_reached_says_try_again() {
        let outcome = outcome_of(Reply::Unreachable).await;
        assert_eq!(outcome, PushOutcome::TryAgain { after: None });
    }

    #[tokio::test]
    async fn the_adapter_passes_the_conformance_suite() {
        let settings = settings();
        Conformance::check(|outcome| scripted(&settings, answer_for(outcome))).await;
    }

    fn answer_for(outcome: PushOutcome) -> Reply {
        let (status, after) = match outcome {
            PushOutcome::Delivered => (201, None),
            PushOutcome::Gone => (410, None),
            PushOutcome::Refused => (400, None),
            PushOutcome::TryAgain { after } => (503, after),
        };
        let after = after.map(|after| after.as_secs().to_string());
        answer(status, after.as_deref(), "")
    }

    #[tokio::test]
    #[traced_test]
    async fn a_refusal_is_logged_with_its_reason_and_without_a_secret() {
        let settings = settings();
        let signer = VapidSigner::new(&settings).expect("a signer");
        let header = signer.authorization("https://fcm.googleapis.com", SystemTime::now());
        let header = header.to_str().expect("text");
        let body = format!(r#"{{"error":"BadJwtToken","for":"{ADDRESS}","got":"{header}"}}"#);

        let sender = scripted(&settings, answer(403, None, &body));
        let outcome = sender.send(&subscription(), &message()).await;
        assert_eq!(outcome.expect("an outcome"), PushOutcome::Refused);

        assert!(logs_contain("push not taken"));
        assert!(logs_contain("status=403"));
        assert!(logs_contain("BadJwtToken"));
        let shown = format!("{:?}", sender.signer);
        for secret in header
            .split(['.', '=', ',', ' '])
            .filter(|part| part.len() > 24)
            .chain([settings.private_key.expose(), "the-path", "the-token"])
        {
            assert!(!logs_contain(secret), "{secret} is logged");
        }
        assert!(!shown.contains(settings.private_key.expose()), "{shown}");
        assert!(!shown.contains("vapid t="), "{shown}");
    }

    #[test]
    fn a_sender_gives_the_public_key_for_the_browser() {
        let sender = WebPushSender::new(&settings()).expect("a sender");
        // An uncompressed point is 65 bytes that begin with 4: 87 characters that begin with B.
        assert_eq!(sender.public_key().len(), 87);
        assert!(sender.public_key().starts_with('B'));
    }

    #[test]
    fn settings_that_are_not_valid_make_no_sender() {
        let mut settings = settings();
        settings.contact = "push@example.com".to_owned();
        let error = WebPushSender::new(&settings).expect_err("no contact");
        assert!(matches!(error, PushError::InvalidContact), "{error:?}");
    }
}
