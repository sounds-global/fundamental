//! [`GenerateModelArgs`]: the arguments of `fun generate model`.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct GenerateModelArgs {
    /// The model name in PascalCase (a valid Rust type identifier), e.g. `BlogPost`.
    pub name: String,

    /// A field, as `name:type`, repeatable: `-f title:String -f views:i64`. With `--db typeql`
    /// a field may be marked: `-f email:String@unique`, or `-f number:String@key` on a relation
    #[arg(short = 'f', long = "field")]
    pub fields: Vec<String>,

    /// With `--db typeql`, a role of a relation and the entity that plays it, repeatable:
    /// `--role employee:Person --role employer:Company`; `Option<Person>` and `BTreeSet<Person>`
    /// say how many play it. A model with a role is a relation, without one an entity
    #[arg(long = "role")]
    pub roles: Vec<String>,

    /// The app the migration belongs to (the model goes into a domain crate)
    #[arg(long, default_value = "main")]
    pub app: String,

    /// The database backend to target: `sql`, `cql` or `typeql`.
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
        assert!(probe.args.roles.is_empty());
    }

    #[test]
    fn collects_repeated_role_flags_for_a_typedb_relation() {
        let probe = Probe::try_parse_from([
            "fun",
            "Employment",
            "--db",
            "typeql",
            "--role",
            "employee:Person",
            "--role",
            "employer:Company",
        ])
        .expect("flags are valid");
        assert_eq!(
            probe.args.roles,
            vec!["employee:Person", "employer:Company"]
        );
        assert_eq!(probe.args.db, "typeql");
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
