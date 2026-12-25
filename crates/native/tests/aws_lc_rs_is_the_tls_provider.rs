//! aws-lc-rs is the TLS provider. Compiled into rustls alone, as in this crate's own build and
//! in every app without TypeDB, rustls picks it without being told. Compiled beside ring, as
//! in a build that links TypeDB (the whole workspace's is one), rustls picks neither until a
//! provider is installed, and the framework installs aws-lc-rs.
//!
//! Which of the two a build is, cargo decides, and cargo is asked in
//! `fundamental_db_migrator`'s `a_ysql_only_migrator_links_no_cql`: no build without the
//! `typeql` feature compiles ring into rustls, and nothing but TypeDB does in any build.
//!
//! One test, so the process has no provider installed when it starts.

use std::panic::{catch_unwind, set_hook, take_hook};

use rustls::crypto::aws_lc_rs::default_provider;
use rustls::{ClientConfig, NamedGroup, RootCertStore};

/// A client configuration that names no provider: rustls picks the one compiled in, or the
/// one installed for the process.
///
/// # Panics
/// When two providers are compiled in and none is installed.
fn unnamed() -> ClientConfig {
    ClientConfig::builder()
        .with_root_certificates(RootCertStore::empty())
        .with_no_client_auth()
}

/// [`unnamed`], or `None` where rustls refused to pick, its panic kept off the test's output.
fn unnamed_if_one_is_picked() -> Option<ClientConfig> {
    let hook = take_hook();
    set_hook(Box::new(|_| {}));
    let picked = catch_unwind(unnamed).ok();
    set_hook(hook);
    picked
}

#[test]
fn a_client_configuration_that_names_no_provider_is_built_on_aws_lc_rs() {
    let config = unnamed_if_one_is_picked().unwrap_or_else(|| {
        // Two providers are compiled in: a build that links TypeDB. What the framework does
        // there is done here, and an installed provider is the one rustls picks.
        default_provider()
            .install_default()
            .expect("no provider is installed in a process that has built no configuration");
        unnamed()
    });

    assert!(
        config
            .crypto_provider()
            .kx_groups
            .iter()
            .any(|group| group.name() == NamedGroup::X25519MLKEM768),
        "the provider rustls picked is not aws-lc-rs: it has no X25519MLKEM768"
    );
}
