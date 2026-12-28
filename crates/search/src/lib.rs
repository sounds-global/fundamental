//! Full-text search behind a port: a [`SearchIndex`] holds [`SearchDocument`]s of declared
//! [`SearchKind`]s, and a search needs a [`TenantKey`], which finds one tenant's documents only.
//!
//! The feature `fake` adds `MemorySearchIndex`, which keeps the port's contract in memory, and
//! `conformance` adds `Conformance`, the tests every index passes. `meilisearch` adds
//! `MeilisearchIndex`, the adapter for a Meilisearch engine. `outbox` adds `IndexRelay`, which
//! brings an index up to date with the app's data after each committed change.
//!
//! ```rust
//! use chrono::Utc;
//! use fundamental_search::{
//!     MemorySearchIndex, SearchDocument, SearchFilter, SearchGroup, SearchIndex, SearchKind,
//!     SearchWords, TenantId, TenantKeys,
//! };
//! use std::time::Duration;
//!
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let index = MemorySearchIndex::new(Utc::now());
//! let article = SearchKind::new("article", ["title", "body"])?.with_filter_fields(["status"])?;
//! index.declare(&article).await?;
//!
//! let acme = TenantId::new("acme");
//! let lamp = SearchDocument::new("article", "1", acme.clone(), Utc::now())
//!     .with_field("title", "A brass lantern")
//!     .with_filter("status", "published");
//! index.upsert(&[lamp]).await?;
//!
//! let key = index.mint(&acme, Duration::from_secs(300))?;
//! let words = SearchWords::new("brass lan")?;
//! let published =
//!     SearchGroup::new("article", 10).with_filter(SearchFilter::equals("status", "published"));
//! let groups = index.search(&key, &words, &[published]).await?;
//! assert_eq!(groups[0][0].document.id, "1");
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(feature = "conformance")]
mod conformance;
mod filter_value;
#[cfg(feature = "meilisearch")]
mod meilisearch;
#[cfg(feature = "fake")]
mod memory_search_index;
#[cfg(feature = "outbox")]
mod outbox;
mod search_document;
mod search_error;
mod search_filter;
mod search_group;
mod search_hit;
mod search_index;
mod search_kind;
mod search_words;
mod tenant_id;
mod tenant_key;
mod tenant_keys;
mod word_match;

#[cfg(feature = "conformance")]
pub use conformance::Conformance;
pub use filter_value::FilterValue;
#[cfg(feature = "meilisearch")]
pub use meilisearch::{MeilisearchClock, MeilisearchIndex, MeilisearchSettings, SystemClock};
#[cfg(feature = "fake")]
pub use memory_search_index::MemorySearchIndex;
#[cfg(feature = "outbox")]
pub use outbox::{DocumentSource, IndexChange, IndexRelay};
pub use search_document::SearchDocument;
pub use search_error::SearchError;
pub use search_filter::SearchFilter;
pub use search_group::SearchGroup;
pub use search_hit::SearchHit;
pub use search_index::SearchIndex;
pub use search_kind::SearchKind;
pub use search_words::SearchWords;
pub use tenant_id::TenantId;
pub use tenant_key::TenantKey;
pub use tenant_keys::TenantKeys;
pub use word_match::WordMatch;
