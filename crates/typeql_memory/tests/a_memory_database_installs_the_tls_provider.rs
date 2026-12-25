//! Opening a memory database makes aws-lc-rs the TLS provider of the process, as opening a
//! connection to a server does: the engine and the driver compile ring into rustls beside it,
//! and rustls picks between two only when told.
//!
//! One test, so the process has no provider installed when it starts.

use fundamental_typeql_memory::MemoryTypedb;
use rustls::crypto::CryptoProvider;
use rustls::{ClientConfig, NamedGroup, RootCertStore};

#[test]
fn a_configuration_that_names_no_provider_is_built_once_a_memory_database_is_open() {
    assert!(
        CryptoProvider::get_default().is_none(),
        "a provider was installed before any database was opened"
    );

    let _database = MemoryTypedb::new().expect("an engine");

    let unnamed = ClientConfig::builder()
        .with_root_certificates(RootCertStore::empty())
        .with_no_client_auth();
    assert!(
        unnamed
            .crypto_provider()
            .kx_groups
            .iter()
            .any(|group| group.name() == NamedGroup::X25519MLKEM768),
        "the provider of the process is not aws-lc-rs: it has no X25519MLKEM768"
    );
}
