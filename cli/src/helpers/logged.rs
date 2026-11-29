//! [`logged`]: what a closure answers, with everything it logged, for a unit test to read.

use fundamental_observability::testing::CapturedLogs;
use tracing::subscriber::with_default;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry;

/// What `run` answered, with every event and span it emitted while running.
pub(crate) fn logged<T>(run: impl FnOnce() -> T) -> (T, String) {
    let captured = CapturedLogs::default();
    let subscriber = registry().with(captured.layer());
    let answer = with_default(subscriber, run);
    (answer, captured.text())
}

#[cfg(test)]
mod tests {
    use tracing::info;

    use super::*;

    #[test]
    fn the_answer_comes_back_with_what_was_logged() {
        let (answer, logs) = logged(|| {
            info!(step = 7, "ran");
            "done"
        });
        assert_eq!(answer, "done");
        assert!(logs.contains("ran") && logs.contains("step=7"), "{logs}");
    }
}
