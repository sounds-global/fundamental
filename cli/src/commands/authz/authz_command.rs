//! [`AuthzCommand`]: the subcommands of `fun authz`.

use clap::Subcommand;

use super::SchemaValidateArgs;
use super::check::CheckArgs;
use super::delete::DeleteArgs;
use super::expand::ExpandArgs;
use super::list_objects::ListObjectsArgs;
use super::write::WriteArgs;

#[derive(Debug, Subcommand)]
pub(crate) enum AuthzCommand {
    /// Validate a schema definition file (offline; no database or service needed)
    SchemaValidate(SchemaValidateArgs),
    /// Ask a running service whether a subject holds a relation on an object
    Check(CheckArgs),
    /// Grant a relationship tuple through a running service
    Write(WriteArgs),
    /// Revoke a relationship tuple through a running service
    Delete(DeleteArgs),
    /// List who holds a relation on an object, via a running service
    Expand(ExpandArgs),
    /// List the objects a subject holds a relation on, via a running service
    ListObjects(ListObjectsArgs),
}
