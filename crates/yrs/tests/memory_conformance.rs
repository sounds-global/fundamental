//! The fake keeps the port's contract, so an app testing against it tests the real shape.

use fundamental_core::Identifier as _;
use fundamental_yrs::{Conformance, DocumentId, MemoryDocumentStore};
use uuid::Uuid;

#[tokio::test]
async fn the_memory_store_passes_the_conformance_suite() {
    let mut next = 0_u128;
    Conformance::check(&MemoryDocumentStore::new(), || {
        next += 1;
        DocumentId::from_inner(Uuid::from_u128(next))
    })
    .await;
}
