//! [`install_tls_provider`]: aws-lc-rs named as the TLS provider of the process.

use rustls::crypto::aws_lc_rs::default_provider;
use tracing::debug;

/// Makes aws-lc-rs the TLS provider of the process, unless the process already has one.
///
/// A build with TypeDB has two providers compiled into rustls: aws-lc-rs, which the rest of
/// the framework is built on, and ring, which the TypeDB driver's gRPC stack turns on and no
/// feature of the driver turns off. With two, rustls picks neither by itself: a
/// `rustls::ClientConfig::builder()` that names no provider panics unless one was installed
/// for the process, and the driver builds its own TLS configuration that way.
///
/// The framework calls this wherever TypeDB starts being used: when a connection is opened
/// ([`TypeqlPool::connect`](crate::TypeqlPool::connect),
/// [`DriverBackend::connect`](crate::DriverBackend::connect),
/// [`TypeqlConnections::from_settings`](crate::TypeqlConnections::from_settings), and so the
/// migration binary), and when an app built with the `typeql` feature starts serving. A binary
/// that speaks TLS through a library that names no provider before either of those calls it
/// first, at the top of `main`.
///
/// It never replaces a provider: one the binary installed itself stays, and is then the one
/// the driver's connections use. Calling it again does nothing.
///
/// ```
/// use fundamental_typeql::install_tls_provider;
///
/// install_tls_provider();
/// // No provider is named here, and with two compiled in none would be picked.
/// let unnamed = rustls::ClientConfig::builder()
///     .with_root_certificates(rustls::RootCertStore::empty())
///     .with_no_client_auth();
/// assert!(!unnamed.crypto_provider().cipher_suites.is_empty());
/// ```
pub fn install_tls_provider() {
    // Refused when the process already has a provider, which is then kept.
    let installed = default_provider().install_default().is_ok();
    debug!(
        installed,
        "aws-lc-rs is the TLS provider of the process, unless it already had one"
    );
}

#[cfg(test)]
mod tests {
    use rustls::crypto::CryptoProvider;
    use rustls::{ClientConfig, NamedGroup, RootCertStore};

    use super::*;

    /// Whether `config` is built on aws-lc-rs: ring's provider has no post-quantum exchange.
    fn is_on_aws_lc_rs(config: &ClientConfig) -> bool {
        config
            .crypto_provider()
            .kx_groups
            .iter()
            .any(|group| group.name() == NamedGroup::X25519MLKEM768)
    }

    #[test]
    fn a_configuration_that_names_no_provider_is_built_on_aws_lc_rs_once_installed() {
        install_tls_provider();

        let unnamed = ClientConfig::builder()
            .with_root_certificates(RootCertStore::empty())
            .with_no_client_auth();

        assert!(is_on_aws_lc_rs(&unnamed));
    }

    #[test]
    fn installing_again_keeps_the_provider_the_process_has() {
        install_tls_provider();
        let first = CryptoProvider::get_default().expect("installed").clone();

        install_tls_provider();

        let second = CryptoProvider::get_default().expect("still installed");
        assert!(std::sync::Arc::ptr_eq(&first, second));
    }
}
