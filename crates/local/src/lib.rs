//! Local origins: every project develops at its real names, on `.test`, over HTTPS.
//!
//! `fun local up` claims a checkout's instance: a loopback address, the names under each of the
//! project's apexes, a certificate, and an edge serving the origins `[local.origins]` routes to
//! the project's apps.
//!
//! # Local services
//!
//! A project adds its own containers to the instance in `[local.services]`, a mail catcher for
//! one:
//!
//! ```toml
//! [local.services.mail]
//! image = "axllent/mailpit:v1.21"
//! ports = { smtp = 1025, http = 8025 }      # name -> the port the program in the image listens on
//! env = { MP_SMTP_AUTH_ACCEPT_ANY = "1" }   # optional: passed into the container
//! volumes = { data = "/data" }              # optional: name -> where the container keeps it
//! ready = { http = "/readyz" }              # optional: what `up` waits for
//! # host = "inbox"       # served at inbox.<apex> instead of mail.<apex>
//! # apex = "acme.test"   # only this apex; default: every apex the project declares
//! ```
//!
//! - `up` runs one container per service and instance,
//!   `fundamental-local-service_<project>_<slot>_<service>`, so two checkouts never share one.
//!   A changed declaration recreates the container on the next `up`; a service taken out of
//!   the manifest is removed by it; `fun local forget` removes them all.
//! - The port named `http`, and no other, is an origin: the edge serves
//!   `https://mail.<apex>` with the instance's certificate, under every apex unless `apex`
//!   names one, and every app is given `MAIL_ORIGIN` — the one under its own apex when the
//!   service is served under several. It needs no `[local.origins]` entry, which stays about
//!   apps. Nothing is guessed from a port's number.
//! - Every other port is published on the instance's own loopback address, and every app is
//!   given `MAIL_SMTP_ADDRESS=127.0.0.2:1025`: `<SERVICE>_<PORT>_ADDRESS`. A port's number is
//!   published as it is, so no two ports of a project's services share one.
//! - A volume is a Docker volume of the instance, `<container>_<volume>`. No verb removes one:
//!   what a service keeps outlives `forget`, as the local database's data does; `docker volume
//!   rm` discards it.
//! - `ready` is `{ http = "<path>" }` (a `GET` on the port named `http` answers 2xx or 3xx),
//!   `{ port = "<name>" }` (that port accepts a connection and keeps it), or both; `up` waits
//!   60 seconds for it (`LOCAL_030`). Without it a service is ready once its container runs.
//! - An image is run as written. One without a tag or a digest is whatever `latest` is on the
//!   day it is pulled: pin it.
//!
//! [`LocalServices`] parses the table and names the variables; [`ServiceContainers`] runs it.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod apex_set;
mod apex_source;
mod caddyfile;
mod certificate_pem;
mod certificate_proof;
mod checkout;
mod corefile;
mod database_name;
mod dns_query;
mod instance_facts;
mod instance_key;
mod instance_label;
mod instance_leaf;
mod instance_names;
mod instance_role;
mod local_database;
mod local_edge;
mod local_error;
mod local_login;
mod local_machine;
mod local_origin;
mod local_origins;
mod local_project;
mod local_service;
mod local_services;
mod local_state;
mod local_typedb;
mod loopback_address;
mod loopback_pool;
mod machine_files;
mod machine_owner;
mod machine_resolver;
mod machine_setup;
mod origin_host;
mod origin_surface;
mod origin_var;
mod platform;
mod privileged;
mod project_name;
mod project_root;
mod registry;
mod registry_store;
mod root_fingerprint;
mod root_profile;
mod service_containers;
mod service_name;
mod service_ready;
mod tool;
mod trust_plan;
mod trust_report;
mod trust_store;
mod typedb_login;
mod typedb_store;
mod up_report;
pub use apex_set::ApexSet;
pub use apex_source::ApexSource;
pub use caddyfile::Caddyfile;
pub use certificate_pem::CertificatePem;
pub use certificate_proof::{CertificateProof, Probe};
pub use checkout::Checkout;
pub use corefile::Corefile;
pub use database_name::DatabaseName;
pub use dns_query::DnsAnswer;
pub use instance_facts::InstanceFacts;
pub use instance_key::InstanceKey;
pub use instance_label::InstanceLabel;
pub use instance_leaf::InstanceLeaf;
pub use instance_names::InstanceNames;
pub use instance_role::InstanceRole;
pub use local_database::LocalDatabase;
pub use local_edge::LocalEdge;
pub use local_error::LocalError;
pub use local_login::{LocalLogin, RoleName};
pub use local_machine::LocalMachine;
pub use local_origin::LocalOrigin;
pub use local_origins::LocalOrigins;
pub use local_project::LocalProject;
pub use local_service::LocalService;
pub use local_services::LocalServices;
pub use local_state::LocalState;
pub use local_typedb::LocalTypedb;
pub use loopback_address::LoopbackAddress;
pub use loopback_pool::LoopbackPool;
pub use machine_files::{LinuxTools, MachineFiles};
pub use machine_owner::MachineOwner;
pub use machine_resolver::MachineResolver;
pub use machine_setup::{MachineSetup, SetupReport};
pub use origin_host::OriginHost;
pub use origin_surface::OriginSurface;
pub use origin_var::OriginVar;
pub use platform::Platform;
pub use privileged::Privileged;
pub use project_name::ProjectName;
pub use project_root::ProjectRoot;
pub use registry::{InstanceEntry, ProjectEntry, Registry};
pub use registry_store::RegistryStore;
pub use root_fingerprint::RootFingerprint;
pub use root_profile::RootProfile;
pub use service_containers::ServiceContainers;
pub use service_name::ServiceName;
pub use service_ready::ServiceReady;
pub use trust_plan::TrustPlan;
pub use trust_report::TrustReport;
pub use trust_store::TrustStore;
pub use typedb_login::TypedbLogin;
pub use typedb_store::TypedbStore;
pub use up_report::UpReport;
