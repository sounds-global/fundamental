//! The limiter's one question, asked over the in-memory store at given moments.

use std::sync::{Barrier, Mutex};
use std::thread;
use std::time::Duration;

use chrono::{DateTime, Utc};
use fundamental_core::secrets::InMemorySecretString;
use fundamental_core::{AnyError, Error as _};
use fundamental_encryption::{
    KeyPurpose as _, Keyring, KeyringError, KeyringKeySettings, KeyringSettings,
};
use fundamental_limiter::{
    LimitAnswer, LimitCounter, LimitRule, LimitStore, LimitSubjectKey, Limiter, LimiterError,
    MemoryLimitStore,
};
use fundamental_macros::Error;
use tracing::debug;
use tracing_test::traced_test;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);
const ADA: &str = "ada@example.com";

/// A store that keeps everything it was given.
#[derive(Default)]
struct RecordingStore(Mutex<Vec<LimitCounter>>);

impl LimitStore for &RecordingStore {
    async fn count(&self, counter: &LimitCounter) -> Result<u64, AnyError> {
        self.0.lock().expect("not poisoned").push(*counter);
        Ok(1)
    }

    async fn remove_ended(&self, _moment: i64, _at_most: u32) -> Result<u64, AnyError> {
        Ok(0)
    }
}

impl RecordingStore {
    fn given(&self) -> Vec<LimitCounter> {
        self.0.lock().expect("not poisoned").clone()
    }
}

#[derive(Debug, Error)]
enum AppError {
    #[error(code = "APP_001", message = "The table is gone", status = 500)]
    TableGone,
}

struct FailingStore;

impl LimitStore for FailingStore {
    async fn count(&self, _counter: &LimitCounter) -> Result<u64, AnyError> {
        debug!("the app's own store");
        Err(AppError::TableGone.into())
    }

    async fn remove_ended(&self, _moment: i64, _at_most: u32) -> Result<u64, AnyError> {
        Err(AppError::TableGone.into())
    }
}

/// A keyring of one version, whose key is `hex`.
fn keyring(hex: &str) -> Result<Keyring<LimitSubjectKey>, KeyringError> {
    Keyring::from_settings(&KeyringSettings {
        current: 1,
        versions: vec![KeyringKeySettings {
            version: 1,
            material: InMemorySecretString::new(format!("{}:1:{hex}", LimitSubjectKey::NAME)),
        }],
    })
}

fn keys() -> Keyring<LimitSubjectKey> {
    keyring(&"5a".repeat(32)).expect("a test keyring")
}

fn limiter() -> Limiter<MemoryLimitStore> {
    Limiter::new(MemoryLimitStore::default(), keys())
}

fn rule(name: &'static str, highest: u64, window: Duration) -> LimitRule {
    LimitRule::new(name, highest, window).expect("a valid rule")
}

fn at(moment: &str) -> DateTime<Utc> {
    moment.parse().expect("a test moment")
}

fn wait(retry_after_secs: u64) -> LimitAnswer {
    LimitAnswer::Refused { retry_after_secs }
}

async fn ask<S: LimitStore>(
    limiter: &Limiter<S>,
    asks: &[(&LimitRule, &str)],
    moment: &str,
) -> LimitAnswer {
    limiter.ask(asks, at(moment)).await.expect("counted")
}

#[tokio::test]
async fn the_call_past_the_highest_count_waits_for_the_window_to_end() {
    let limiter = limiter();
    let codes = rule("codes", 5, HOUR);
    for call in 1..=5 {
        let answer = ask(&limiter, &[(&codes, ADA)], "2026-12-23T10:15:00Z").await;
        assert_eq!(answer, LimitAnswer::Allowed, "call {call}");
    }
    let sixth = ask(&limiter, &[(&codes, ADA)], "2026-12-23T10:15:00Z").await;
    assert_eq!(sixth, wait(2700));
}

#[tokio::test]
async fn the_first_call_of_the_next_window_is_allowed_again() {
    let limiter = limiter();
    let codes = rule("codes", 1, HOUR);
    let asks = [(&codes, ADA)];
    assert_eq!(
        ask(&limiter, &asks, "2026-12-23T10:00:00Z").await,
        LimitAnswer::Allowed
    );
    assert_eq!(
        ask(&limiter, &asks, "2026-12-23T10:59:59.999Z").await,
        wait(1),
        "part of a second left is a whole second to wait"
    );
    assert_eq!(
        ask(&limiter, &asks, "2026-12-23T11:00:00Z").await,
        LimitAnswer::Allowed
    );
}

#[tokio::test]
async fn two_subjects_under_one_rule_do_not_count_together() {
    let limiter = limiter();
    let codes = rule("codes", 1, HOUR);
    let now = "2026-12-23T10:15:00Z";
    for subject in [ADA, "grace@example.com"] {
        let answer = ask(&limiter, &[(&codes, subject)], now).await;
        assert_eq!(answer, LimitAnswer::Allowed, "{subject}");
    }
}

#[tokio::test]
async fn one_subject_under_two_rules_does_not_count_together() {
    let limiter = limiter();
    let now = "2026-12-23T10:15:00Z";
    for name in ["codes", "invites"] {
        let answer = ask(&limiter, &[(&rule(name, 1, HOUR), ADA)], now).await;
        assert_eq!(answer, LimitAnswer::Allowed, "{name}");
    }
}

#[tokio::test]
async fn two_rules_that_refuse_answer_the_longer_wait() {
    let limiter = limiter();
    let short = rule("codes-by-network", 1, MINUTE);
    let long = rule("codes-by-address", 1, HOUR);
    let now = "2026-12-23T10:15:00Z";
    for asks in [
        [(&short, "192.0.2.7"), (&long, ADA)],
        [(&long, "grace@example.com"), (&short, "192.0.2.8")],
    ] {
        assert_eq!(ask(&limiter, &asks, now).await, LimitAnswer::Allowed);
        assert_eq!(ask(&limiter, &asks, now).await, wait(2700));
    }
}

#[tokio::test]
async fn a_rule_is_counted_after_another_has_refused() {
    let limiter = limiter();
    let network = rule("codes-by-network", 1, MINUTE);
    let address = rule("codes-by-address", 2, HOUR);
    let now = "2026-12-23T10:15:00Z";
    let both = [(&network, "192.0.2.7"), (&address, ADA)];
    let _ = ask(&limiter, &both, now).await;
    let _ = ask(&limiter, &both, now).await;
    assert_eq!(ask(&limiter, &[(&address, ADA)], now).await, wait(2700));
}

#[tokio::test]
async fn the_wait_covers_a_rule_this_call_has_just_filled() {
    let limiter = limiter();
    let network = rule("codes-by-network", 1, MINUTE);
    let address = rule("codes-by-address", 2, HOUR);
    let asks = [(&network, "192.0.2.7"), (&address, ADA)];
    let now = "2026-12-23T10:15:00Z";
    assert_eq!(ask(&limiter, &asks, now).await, LimitAnswer::Allowed);
    assert_eq!(
        ask(&limiter, &asks, now).await,
        wait(2700),
        "after the minute the address's rule would refuse, so the minute is not the answer"
    );
}

#[test]
fn two_calls_at_one_moment_from_two_threads_are_counted_as_two() {
    let limiter = limiter();
    let codes = rule("codes", 1, HOUR);
    let together = Barrier::new(2);
    let call = || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime");
        together.wait();
        runtime.block_on(ask(&limiter, &[(&codes, ADA)], "2026-12-23T10:15:00Z"))
    };
    let answers = thread::scope(|scope| {
        [scope.spawn(call), scope.spawn(call)].map(|thread| thread.join().expect("no panic"))
    });
    assert!(answers.contains(&LimitAnswer::Allowed), "{answers:?}");
    assert!(answers.contains(&wait(2700)), "{answers:?}");
}

#[traced_test]
#[tokio::test]
async fn a_store_that_fails_is_an_error_and_never_allowed() {
    let limiter = Limiter::new(FailingStore, keys());
    let error = limiter
        .ask(
            &[(&rule("codes", 5, HOUR), ADA)],
            at("2026-12-23T10:15:00Z"),
        )
        .await
        .expect_err("nothing was counted");
    assert_eq!(error.error_code(), "LIMITER_003");
    assert_eq!(error.http_status_code(), 503);
    assert!(error.is_retryable());
    let LimiterError::StoreFailed { rule, cause } = error else {
        panic!("another error: {error:?}");
    };
    assert_eq!(rule, "codes");
    assert!(matches!(
        cause.downcast_ref::<AppError>(),
        Some(AppError::TableGone)
    ));
    assert!(logs_contain(
        "fundamental.limiter.count{rule=\"codes\" window_ends_at=1798023600}"
    ));
    assert!(logs_contain("outcome=\"store_failed\""));
    assert!(logs_contain("error=StoreFailed"));
}

#[traced_test]
#[tokio::test]
async fn asking_no_rule_is_an_error_and_never_allowed() {
    let error = limiter()
        .ask(&[], at("2026-12-23T10:15:00Z"))
        .await
        .expect_err("no rule to allow it");
    assert!(matches!(error, LimiterError::NoRules));
    assert_eq!(error.error_code(), "LIMITER_002");
    assert_eq!(error.http_status_code(), 500);
    assert!(logs_contain("outcome=\"no_rules\""));
}

#[traced_test]
#[tokio::test]
async fn a_clean_up_keeps_the_open_window_and_logs_how_many_went() {
    let limiter = limiter();
    let codes = rule("codes", 1, HOUR);
    let asks = [(&codes, ADA)];
    let _ = ask(&limiter, &asks, "2026-12-23T09:15:00Z").await;
    let _ = ask(&limiter, &asks, "2026-12-23T10:15:00Z").await;

    let removed = limiter.remove_ended(at("2026-12-23T10:15:00Z"), 100).await;
    assert_eq!(removed.expect("removed"), 1);
    assert_eq!(
        ask(&limiter, &asks, "2026-12-23T10:15:00Z").await,
        wait(2700)
    );
    assert!(logs_contain("ended limit counters removed removed=1"));
}

#[traced_test]
#[tokio::test]
async fn a_clean_up_that_fails_in_the_store_is_an_error_and_logged() {
    let error = Limiter::new(FailingStore, keys())
        .remove_ended(at("2026-12-23T10:15:00Z"), 100)
        .await
        .expect_err("nothing was removed");
    assert_eq!(error.error_code(), "LIMITER_004");
    assert_eq!(error.http_status_code(), 503);
    assert!(error.is_retryable());
    let LimiterError::CleanUpFailed { cause } = error else {
        panic!("another error: {error:?}");
    };
    assert!(matches!(
        cause.downcast_ref::<AppError>(),
        Some(AppError::TableGone)
    ));
    assert!(logs_contain(
        "fundamental.limiter.remove_ended{moment=2026-12-23 10:15:00 UTC at_most=100}"
    ));
    assert!(logs_contain("error=CleanUpFailed"));
}

#[tokio::test]
async fn the_store_never_sees_the_subject() {
    let store = RecordingStore::default();
    let limiter = Limiter::new(&store, keys());
    let codes = rule("codes", 5, HOUR);
    let invites = rule("invites", 5, HOUR);
    let _ = ask(
        &limiter,
        &[(&codes, ADA), (&invites, ADA)],
        "2026-12-23T10:15:00Z",
    )
    .await;

    let given = store.given();
    assert_eq!(given.len(), 2);
    for counter in &given {
        let LimitCounter {
            rule,
            subject,
            window_ends_at,
        } = counter;
        assert!(!rule.contains(ADA));
        assert!(
            !subject
                .as_bytes()
                .windows(3)
                .any(|part| ADA.as_bytes().windows(3).any(|w| w == part))
        );
        assert_eq!(*window_ends_at, 1_798_023_600, "2026-12-23T11:00:00Z");
    }
    assert_ne!(
        given[0].subject, given[1].subject,
        "one subject has unrelated digests under two rules"
    );
}

#[tokio::test]
async fn the_digest_needs_the_key() {
    let store = RecordingStore::default();
    let codes = rule("codes", 5, HOUR);
    for hex in ["5a", "5b"] {
        let limiter = Limiter::new(&store, keyring(&hex.repeat(32)).expect("a keyring"));
        let _ = ask(&limiter, &[(&codes, ADA)], "2026-12-23T10:15:00Z").await;
    }
    let given = store.given();
    assert_ne!(given[0].subject, given[1].subject);
}

#[tokio::test]
async fn an_empty_and_a_very_long_subject_cost_the_store_what_a_short_one_does() {
    let store = RecordingStore::default();
    let limiter = Limiter::new(&store, keys());
    let codes = rule("codes", 5, HOUR);
    let long = "a".repeat(1 << 20);
    let longer = format!("{long}b");
    for subject in ["", "a", &long, &longer] {
        let answer = ask(&limiter, &[(&codes, subject)], "2026-12-23T10:15:00Z").await;
        assert_eq!(answer, LimitAnswer::Allowed);
    }
    let mut digests: Vec<[u8; 32]> = store
        .given()
        .iter()
        .map(|given| *given.subject.as_bytes())
        .collect();
    assert_eq!(digests.len(), 4, "one count and 32 bytes each");
    digests.sort_unstable();
    digests.dedup();
    assert_eq!(
        digests.len(),
        4,
        "a long subject is not cut to a shared start"
    );
}

#[test]
fn an_empty_or_short_key_makes_no_limiter() {
    for hex in ["", "5a", &"5a".repeat(31)] {
        let refused = keyring(hex).expect_err("not a whole key");
        assert!(matches!(refused, KeyringError::InvalidSettings { .. }));
        assert_eq!(refused.error_code(), "KEYRING_001");
    }
}

#[traced_test]
#[tokio::test]
async fn the_logs_name_the_rule_and_the_outcome_but_never_the_subject() {
    let limiter = limiter();
    let codes = rule("codes", 1, HOUR);
    for _ in 0..2 {
        let _ = ask(&limiter, &[(&codes, ADA)], "2026-12-23T10:15:00Z").await;
    }
    assert!(logs_contain(
        "limit counted rule=\"codes\" count=2 highest=1"
    ));
    assert!(logs_contain("outcome=\"allowed\""));
    assert!(logs_contain("outcome=\"refused\""));
    assert!(logs_contain(
        "limit answered answer=Refused { retry_after_secs: 2700 }"
    ));
    assert!(!logs_contain(ADA));
}
