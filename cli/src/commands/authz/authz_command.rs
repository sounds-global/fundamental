//! [`AuthzCommand`]: the subcommands of `fun authz`.

use clap::Subcommand;

use super::{SchemaValidateArgs, check, delete, expand, list_objects, write};

#[derive(Debug, Subcommand)]
pub(super) enum AuthzCommand {
    /// Validate a schema definition file (offline; no database or service needed)
    SchemaValidate(SchemaValidateArgs),
    /// Ask a running service whether a subject holds a relation on an object
    Check(check::CheckArgs),
    /// Grant a relationship tuple through a running service
    Write(write::WriteArgs),
    /// Revoke a relationship tuple through a running service
    Delete(delete::DeleteArgs),
    /// List who holds a relation on an object, via a running service
    Expand(expand::ExpandArgs),
    /// List the objects a subject holds a relation on, via a running service
    ListObjects(list_objects::ListObjectsArgs),
}
