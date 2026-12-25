use crate::{InstanceFacts, LocalError, LocalService, TypedbStore};

/// What `up` did, and what is still missing for a browser to reach the instance.
#[derive(Debug)]
pub struct UpReport {
    /// The instance, as it now stands.
    pub facts: InstanceFacts,
    /// Whether this run issued a new leaf.
    pub issued: bool,
    /// Whether this run minted the project's root.
    pub minted: bool,
    /// The TypeDB databases the machine's node now holds for the project; empty when the project
    /// does not use TypeDB.
    pub typedb: Vec<TypedbStore>,
    /// The services of `[local.services]` whose containers now run for the instance, each
    /// ready; empty when the project declares none, and on a machine that runs no containers.
    pub services: Vec<LocalService>,
    /// What a browser still lacks: the route (`LOCAL_004`), the trust (`LOCAL_005`), or why the stores could not be asked.
    pub warnings: Vec<LocalError>,
}
