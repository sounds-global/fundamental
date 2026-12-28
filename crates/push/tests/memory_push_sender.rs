//! The fake keeps the port's contract and records what it is given, so an app's tests need no
//! network.

use fundamental_push::{
    Conformance, MemoryPushSender, PushMessage, PushOutcome, PushSender, PushServiceHosts,
    PushSubscription,
};
use std::time::Duration;

fn subscription(path: &str) -> PushSubscription {
    let json = format!(
        r#"{{"endpoint":"https://updates.push.services.mozilla.com/wpush/v2/{path}","keys":{{"p256dh":"BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4","auth":"BTBZMqHH6r4Tts7J_aSIgg"}}}}"#
    );
    PushSubscription::from_json(&json, &PushServiceHosts::default()).expect("a subscription")
}

fn message(text: &str) -> PushMessage {
    PushMessage::new(text.into(), Duration::from_secs(60)).expect("a message")
}

#[tokio::test]
async fn the_memory_sender_passes_the_conformance_suite() {
    Conformance::check(|outcome| {
        let sender = MemoryPushSender::new();
        sender.set_answer(outcome);
        sender
    })
    .await;
}

#[tokio::test]
async fn it_records_every_message_in_order_whatever_it_answers() {
    let sender = MemoryPushSender::new();
    assert!(sender.sent().is_empty());

    let steps = [
        (PushOutcome::Delivered, "ada", "one"),
        (PushOutcome::Gone, "bob", "two"),
        (PushOutcome::Refused, "ada", "three"),
        (PushOutcome::TryAgain { after: None }, "ada", "three"),
        (
            PushOutcome::TryAgain {
                after: Some(Duration::from_secs(30)),
            },
            "bob",
            "four",
        ),
    ];
    for (outcome, to, text) in steps {
        sender.set_answer(outcome);
        let answer = sender.send(&subscription(to), &message(text)).await;
        assert_eq!(answer.expect("an outcome"), outcome);
    }

    let expected = steps.map(|(_, to, text)| (subscription(to), message(text)));
    assert_eq!(sender.sent(), expected);
}

#[tokio::test]
async fn it_delivers_until_told_otherwise_and_clones_share_one_record() {
    let sender = MemoryPushSender::new();
    let answer = sender
        .clone()
        .send(&subscription("ada"), &message("one"))
        .await;
    assert_eq!(answer.expect("an outcome"), PushOutcome::Delivered);
    assert_eq!(sender.sent().len(), 1);
}
