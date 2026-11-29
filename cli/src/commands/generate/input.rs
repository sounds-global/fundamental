//! Arguments of the `fun generate` family.

use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub(crate) struct GenerateArgs {
    #[command(subcommand)]
    pub command: GenerateCommand,
}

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

#[derive(Debug, Args)]
pub(crate) struct GenerateMessageArgs {
    /// The message id, dotted parts of lowercase snake case such as `panel.save_for_owner`; it
    /// is called as `m::panel::save_for_owner` after the next build
    pub name: String,

    /// The message in the source language, one line of MessageFormat 2 such as
    /// `--text 'Hello {$name}'` (default: the id's last part as words, `Save for owner`)
    #[arg(long)]
    pub text: Option<String>,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct GenerateNamespaceArgs {
    /// The namespace name, a Rust identifier such as `document`; its PascalCase names the type
    pub name: String,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,

    /// The apps whose assembled schema gains the new namespace, e.g. `--app main,web` (prompted
    /// for when omitted, among the apps that depend on the domain; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
}

#[derive(Debug, Args)]
pub(crate) struct GenerateEventArgs {
    /// The event name, a Rust identifier such as `order_placed`; its PascalCase names the message
    /// type
    pub name: String,

    /// The NATS subject the message is published on, e.g. `--subject shop.orders.placed`
    /// (default: `events.<name>`)
    #[arg(long)]
    pub subject: Option<String>,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,

    /// The apps whose mount lists gain the new event, e.g. `--app main,jobs` (prompted for when
    /// omitted, among the apps that run a worker and depend on the domain; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
}

#[derive(Debug, Args)]
pub(crate) struct GenerateProjectionArgs {
    /// The projection name, a Rust identifier such as `channel_summary`; its PascalCase names the
    /// marker and the model
    pub name: String,

    /// The source models whose changes recompute the projection, each a syncable model by its
    /// path in the domain crate, e.g. `--source slices::MineRow,models::message::Message`
    #[arg(long, value_name = "MODELS", value_delimiter = ',', required = true)]
    pub source: Vec<String>,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,

    /// The apps whose mount lists gain the new projection, e.g. `--app main,web` (prompted for
    /// when omitted, among the apps that serve sync and depend on the domain; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
}

#[derive(Debug, Args)]
pub(crate) struct GenerateSliceArgs {
    /// The slice name, a Rust identifier such as `mine`; its PascalCase names the marker and model
    pub name: String,

    /// The backend the example model targets, `sql` or `cql` (default: from `fun.toml`)
    #[arg(long)]
    pub db: Option<String>,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,

    /// The apps whose mount lists gain the new slice, e.g. `--app main,web` (prompted for when
    /// omitted, among the apps that serve sync and depend on the domain; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
}

#[derive(Debug, Args)]
pub(crate) struct GenerateActionArgs {
    /// The action name, a Rust identifier such as `greet`; its PascalCase prefixes the types
    pub name: String,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,

    /// The apps whose mount lists gain the new action, e.g. `--app main,web` (prompted for when
    /// omitted, among the apps that serve actions and depend on the domain; unattended, none)
    #[arg(long, value_name = "APPS", value_delimiter = ',')]
    pub app: Option<Vec<String>>,
}

#[derive(Debug, Args)]
pub(crate) struct GenerateModelArgs {
    /// The model name in PascalCase (a valid Rust type identifier), e.g. `BlogPost`.
    pub name: String,

    /// A field, as `name:type`, repeatable: `-f title:String -f views:i64`
    #[arg(short = 'f', long = "field")]
    pub fields: Vec<String>,

    /// The app the migration belongs to (the model goes into a domain crate)
    #[arg(long, default_value = "main")]
    pub app: String,

    /// The database backend to target: `sql` or `cql`.
    #[arg(long, default_value = "sql")]
    pub db: String,

    /// The domain to scaffold into, when the project has several
    #[arg(long)]
    pub domain: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        args: GenerateModelArgs,
    }

    #[test]
    fn defaults_to_main_and_sql_with_no_fields() {
        let probe = Probe::try_parse_from(["fun", "Post"]).expect("name only is valid");
        assert_eq!(probe.args.name, "Post");
        assert_eq!(probe.args.app, "main");
        assert_eq!(probe.args.db, "sql");
        assert!(probe.args.fields.is_empty());
    }

    #[test]
    fn collects_repeated_field_flags() {
        let probe = Probe::try_parse_from([
            "fun",
            "Post",
            "-f",
            "title:String",
            "-f",
            "views:i64",
            "--db",
            "cql",
        ])
        .expect("flags are valid");
        assert_eq!(probe.args.fields, vec!["title:String", "views:i64"]);
        assert_eq!(probe.args.db, "cql");
    }
}
