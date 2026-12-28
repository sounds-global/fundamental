//! The port's contract, checked against an adapter.

use crate::{
    PushMessage, PushOutcome, PushSender, PushServiceHosts, PushSubscription, PushTopic,
    PushUrgency,
};
use std::time::Duration;

/// A browser's subscription with the keys of RFC 8291's example, so an adapter can encrypt for it.
const SUBSCRIPTION: &str = r#"{
    "endpoint": "https://fcm.googleapis.com/fcm/send/conformance",
    "keys": {
        "p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
        "auth": "BTBZMqHH6r4Tts7J_aSIgg"
    }
}"#;

/// The suite every [`PushSender`] runs against itself; it asserts rather than returns errors.
pub struct Conformance;

impl Conformance {
    /// Checks a sender against the port's contract. `answering` gives a sender whose push service
    /// answers every message with the outcome it is handed, so no network is needed.
    ///
    /// # Panics
    /// When the sender breaks the contract: that is the assertion.
    pub async fn check<S: PushSender>(answering: impl Fn(PushOutcome) -> S) {
        let subscription = PushSubscription::from_json(SUBSCRIPTION, &PushServiceHosts::default())
            .expect("the suite's subscription parses");
        for outcome in [
            PushOutcome::Delivered,
            PushOutcome::Gone,
            PushOutcome::Refused,
            PushOutcome::TryAgain { after: None },
            PushOutcome::TryAgain {
                after: Some(Duration::from_secs(120)),
            },
        ] {
            let sender = answering(outcome);
            for message in messages() {
                let answer = sender
                    .send(&subscription, &message)
                    .await
                    .expect("what a push service answers is an outcome, not an error");
                assert_eq!(answer, outcome, "the answer to {message:?}");
            }
        }
    }
}

/// The smallest message, the largest, and one of each urgency under a topic.
fn messages() -> Vec<PushMessage> {
    let message = |len, ttl| {
        PushMessage::new(vec![b'a'; len], Duration::from_secs(ttl)).expect("a payload that fits")
    };
    let topic = PushTopic::new("conformance").expect("a topic");
    let mut messages = vec![message(0, 0), message(PushMessage::MAX_PAYLOAD_LEN, 3600)];
    messages.extend(
        [
            PushUrgency::VeryLow,
            PushUrgency::Low,
            PushUrgency::Normal,
            PushUrgency::High,
        ]
        .map(|urgency| {
            message(5, 60)
                .with_urgency(urgency)
                .with_topic(topic.clone())
        }),
    );
    messages
}
