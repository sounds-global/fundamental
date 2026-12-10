//! The key manager a test pool seals its outbox rows with.

use std::sync::Arc;

use fundamental_encryption::{KeyManager, SharedKeyManager};

/// A key manager holding a fixed local outbox seal key.
pub fn sealing() -> SharedKeyManager {
    Arc::new(
        KeyManager::builder()
            .with_local_key(KeyManager::OUTBOX_SEAL_KEY, &[0x51; 32])
            .build()
            .expect("an outbox seal key"),
    )
}
