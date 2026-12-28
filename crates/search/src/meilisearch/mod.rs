//! The adapter for a Meilisearch engine.

mod engine;
mod index_settings;
mod meilisearch_clock;
mod meilisearch_index;
mod meilisearch_settings;
mod record;
mod tenant_token;

pub use meilisearch_clock::{MeilisearchClock, SystemClock};
pub use meilisearch_index::MeilisearchIndex;
pub use meilisearch_settings::MeilisearchSettings;
