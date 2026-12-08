//! A `#[projection]` is known by its function's name, unless it gives one.

use std::collections::BTreeMap;
use std::sync::Arc;

use fundamental_macros::{Model, mount_projections, projection};
use fundamental_observability::testing::CapturedLogs;
use fundamental_sync::change::{BroadcastChangePublisher, ChangePublisher};
use fundamental_sync::{MemorySliceStore, SyncChange, SyncMeta, SyncRecord};
use fundamental_sync_server::{ProjectionRegistry, run_projection_refresh};

#[derive(Clone, Debug, Model)]
#[model(offline, syncable, table = "channel_summaries")]
struct ChannelSummary {
    #[model(id)]
    id: String,
    #[model(owner)]
    channel_id: String,
    message_count: i64,
}

#[derive(Clone, Debug, Model)]
#[model(offline, syncable, table = "messages")]
struct Message {
    #[model(id)]
    id: String,
    #[model(owner)]
    channel_id: String,
    body: String,
}

#[projection(ChannelSummary, sources(Message))]
async fn count_messages(
    _ctx: ProjectionContext,
    _change: SyncChange,
) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
    Ok(Vec::new())
}

/// Renamed from `kept_summary`; `name` keeps the name it was known by.
#[projection(ChannelSummary, sources(Message), name = "kept_summary")]
async fn renamed_summary(
    _ctx: ProjectionContext,
    _change: SyncChange,
) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
    Ok(Vec::new())
}

#[projection(ChannelSummary, sources(Message), "spelled_out")]
async fn summarize_channel(
    _ctx: ProjectionContext,
    _change: SyncChange,
) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
    Ok(Vec::new())
}

mount_projections! { CountMessages, RenamedSummary, SummarizeChannel }

fn message_change() -> SyncChange {
    let mut payload = BTreeMap::new();
    payload.insert("channel_id".to_string(), "c-1".to_string());
    payload.insert("body".to_string(), "hello".to_string());
    let record = SyncRecord::new("m-1", SyncMeta::new(1000, 1), payload);
    SyncChange::new("c-1", "messages", record, 1000)
}

/// The names the refresh loop logs for one change to the source.
async fn refreshed_names() -> Vec<String> {
    let logs = CapturedLogs::install().expect("the only subscriber");
    let registry = Arc::new(register_projections(ProjectionRegistry::new()));
    let publisher = BroadcastChangePublisher::new(32);
    let handle = tokio::spawn(run_projection_refresh(
        publisher.subscribe(),
        registry,
        Arc::new(MemorySliceStore::new()),
    ));
    publisher.publish(message_change()).await.expect("publish");
    drop(publisher);
    handle.await.expect("refresh loop joins");

    logs.text()
        .lines()
        .filter(|line| line.contains("projection refreshed"))
        .filter_map(|line| line.split("projection=").nth(1))
        .filter_map(|rest| rest.split_whitespace().next())
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn a_projection_is_known_by_its_functions_name_unless_it_gives_one() {
    let names = refreshed_names().await;
    assert_eq!(
        names,
        ["count_messages", "kept_summary", "spelled_out"],
        "inferred, overridden with `name`, and spelled out the existing way"
    );
}
