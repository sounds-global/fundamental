//! [`logged`]: what a unit test runs, and the text it logged, for asserting spans and events.

use fundamental_observability::testing::CapturedLogs;
use tracing::subscriber::with_default;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry;

/// What `run` answers, and the text it logged, each new span included.
pub(crate) fn logged<T>(run: impl FnOnce() -> T) -> (T, String) {
    let captured = CapturedLogs::default();
    let subscriber = registry().with(captured.layer());
    let answer = with_default(subscriber, run);
    (answer, captured.text())
}
