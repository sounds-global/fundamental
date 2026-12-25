//! A build with TypeDB compiles two TLS providers into rustls, ring through the driver's gRPC
//! stack and the workspace's aws-lc-rs, and rustls picks between two only when told. Opening a
//! connection tells it: aws-lc-rs, for the driver's own TLS and for everything after it.
//!
//! One test, so the process has no provider installed when it starts.

use std::time::Duration;

use fundamental_typeql::{TypeqlConfig, TypeqlError, TypeqlPool, TypeqlTls};
use rustls::crypto::CryptoProvider;
use rustls::{ClientConfig, NamedGroup, RootCertStore};

#[tokio::test]
async fn an_encrypted_connection_makes_aws_lc_rs_the_provider_of_the_process() {
    assert!(
        CryptoProvider::get_default().is_none(),
        "a provider was installed before any connection was opened"
    );
    let config = TypeqlConfig::new("127.0.0.1:1", "library")
        .with_credentials("app", "app")
        .tls(TypeqlTls::SystemRoots)
        .request_timeout(Duration::from_secs(1));

    let Err(refused) = TypeqlPool::connect(&config).await else {
        panic!("nothing listens there");
    };

    assert!(
        matches!(refused, TypeqlError::Connection { .. }),
        "{refused:?}"
    );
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
