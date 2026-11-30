//! [`GenerateCommand`]: the subcommands of `fun generate`.

use clap::Subcommand;

use super::{
    GenerateActionArgs, GenerateEventArgs, GenerateMessageArgs, GenerateModelArgs,
    GenerateNamespaceArgs, GenerateProjectionArgs, GenerateSliceArgs,
};

#[derive(Debug, Subcommand)]
pub(crate) enum GenerateCommand {
    /// Scaffold a domain model and its migration.
    Model(GenerateModelArgs),

    /// Scaffold a domain action (an HTTP handler) and its request/response types.
    Action(GenerateActionArgs),

    /// Scaffold a domain slice (an offline-sync query) and its syncable base model.
    Slice(GenerateSliceArgs),

    /// Scaffold a domain projection (a read model the sync server keeps fresh) and its
    /// recompute handler.
    Projection(GenerateProjectionArgs),

    /// Scaffold a domain event: a message type bound to its subject, which a worker subscribes to.
    Event(GenerateEventArgs),

    /// Scaffold a domain namespace: an authorization object type an app's schema assembles.
    Namespace(GenerateNamespaceArgs),

    /// Add a localized message to the domain's source-language file, typed by the next build.
    Message(GenerateMessageArgs),
}
