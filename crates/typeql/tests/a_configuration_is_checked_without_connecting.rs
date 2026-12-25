//! The registry a configuration would open is built with every setting checked and no server
//! asked, so a release is refused before anything restarts.

use fundamental_config::settings::{
    CredentialSource, DatabaseSettings, TlsPosture, TypeqlSettings,
};
use fundamental_core::Environment;
use fundamental_core::Error as _;
use fundamental_core::secrets::InMemorySecretString;
use fundamental_typeql::{TransactionKind, TypeqlConnections, TypeqlError};

/// An instance at an address nothing listens on, with its credentials in its settings.
fn instance() -> TypeqlSettings {
    TypeqlSettings {
        address: "127.0.0.1:1".to_owned(),
        database: "library".to_owned(),
        tls: TlsPosture::Enabled,
        username: Some("app".to_owned()),
        password: InMemorySecretString::new("secret".to_owned()),
        ..TypeqlSettings::default()
    }
}

fn database(default: TypeqlSettings) -> DatabaseSettings {
    DatabaseSettings {
        typeql: Some(default),
        ..DatabaseSettings::default()
    }
}

fn refused(settings: &DatabaseSettings) -> String {
    let refused = TypeqlConnections::unconnected(settings, Environment::Production)
        .expect_err("the configuration is refused");
    assert!(matches!(refused, TypeqlError::Config { .. }), "{refused:?}");
    assert_eq!(refused.error_code(), "TYPEQL_015");
    refused.developer_message().unwrap_or_default().into_owned()
}

#[tokio::test]
async fn every_pool_is_handed_out_and_none_connects() {
    let mut settings = database(instance());
    settings
        .named
        .get_or_insert_with(Default::default)
        .typeql
        .insert("graph".to_owned(), instance());

    let connections = TypeqlConnections::unconnected(&settings, Environment::Production)
        .expect("the configuration is accepted");

    let domains: Vec<String> = connections
        .instances()
        .into_iter()
        .map(|(domain, _)| domain)
        .collect();
    assert_eq!(domains, ["default", "graph"]);
    let pool = connections.pool_for_domain("default").expect("handed out");
    assert_eq!(pool.database_name(), "library");
    let unanswered = pool.health_check().await.expect_err("nothing is connected");
    assert_eq!(unanswered.error_code(), "TYPEQL_034", "{unanswered:?}");
    let begun = pool
        .begin(TransactionKind::Read)
        .await
        .expect_err("no transaction is opened");
    assert_eq!(begun.error_code(), "TYPEQL_034", "{begun:?}");
    let developer = begun.developer_message().unwrap_or_default();
    assert!(developer.contains("never connects"), "{developer}");
}

#[test]
fn a_configuration_that_declares_no_instance_holds_no_pool() {
    let connections =
        TypeqlConnections::unconnected(&DatabaseSettings::default(), Environment::Production)
            .expect("nothing to refuse");

    assert!(connections.instances().is_empty());
}

#[test]
fn an_instance_with_no_credentials_is_refused_by_its_name() {
    let mut settings = database(instance());
    settings
        .named
        .get_or_insert_with(Default::default)
        .typeql
        .insert(
            "graph".to_owned(),
            TypeqlSettings {
                username: None,
                ..instance()
            },
        );

    let reason = refused(&settings);

    assert!(reason.contains("the `graph` connection"), "{reason}");
    assert!(reason.contains("a username and a password"), "{reason}");
}

#[test]
fn a_ca_certificate_that_cannot_be_read_is_refused() {
    let dir = tempfile::tempdir().expect("a directory");
    let ca = dir.path().join("typedb-ca.pem");
    let settings = database(TypeqlSettings {
        tls_ca_cert_path: Some(ca.display().to_string()),
        ..instance()
    });

    let reason = refused(&settings);

    assert!(reason.contains("the `default` connection"), "{reason}");
    assert!(reason.contains("CA certificate"), "{reason}");
}

#[test]
fn an_instance_on_a_leased_credential_is_refused() {
    let settings = database(TypeqlSettings {
        credentials: CredentialSource::VaultDynamic {
            mount: "database".to_owned(),
            role: "app-typeql".to_owned(),
        },
        ..instance()
    });

    let reason = refused(&settings);

    assert!(reason.contains("leased from Vault"), "{reason}");
    assert!(reason.contains("role='app-typeql'"), "{reason}");
}
