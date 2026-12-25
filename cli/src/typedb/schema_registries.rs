//! [`SchemaRegistries`]: the model registries an app's `src/typedb.rs` builds its schema from.

use std::path::Path;

use tracing::debug;

use crate::{CliError, CliResult};

/// What opens the list of registries, up to its first entry.
const OPEN: &str = "const REGISTRIES: &[fn(TypeqlSchema) -> TypeqlSchema] = &[";

/// The widest list `rustfmt` keeps on one line (its `array_width`), brackets included.
const ARRAY_WIDTH: usize = 60;

/// The widest line `rustfmt` writes (its `max_width`).
const MAX_WIDTH: usize = 100;

/// The source of an app's `src/typedb.rs`, read for the `REGISTRIES` list its `schema()` folds:
/// one `register` function per crate whose TypeDB models the app stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SchemaRegistries {
    text: String,
}

impl SchemaRegistries {
    /// The list as its declaration writes it, holding `entries` in order: on one line when it
    /// is short, else one entry a line.
    pub(crate) fn declaration(entries: &[String]) -> String {
        let inline = format!("{OPEN}{}];", entries.join(", "));
        let list_width = inline.len() - OPEN.len() + 1;
        if list_width <= ARRAY_WIDTH && inline.len() <= MAX_WIDTH {
            return inline;
        }
        let lines: String = entries
            .iter()
            .map(|entry| format!("    {entry},\n"))
            .collect();
        format!("{OPEN}\n{lines}];")
    }

    /// The registries of the source `text`.
    pub(crate) fn parse(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    /// The source.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Adds the `register` function at the path `entry` to the list, last. `false` when the list
    /// holds it already, and nothing changes. `path` is the file the source was read from, named
    /// in a refusal.
    ///
    /// # Errors
    /// [`CliError::RegistryShape`] when the source has no `REGISTRIES` list as `fun` writes it.
    pub(crate) fn add(&mut self, entry: &str, path: &Path) -> CliResult<bool> {
        let Some((start, end, mut entries)) = self.list() else {
            return Err(CliError::RegistryShape {
                path: path.display().to_string(),
                reason: "it has no `const REGISTRIES: &[fn(TypeqlSchema) -> TypeqlSchema]` list"
                    .to_owned(),
                entry: entry.to_owned(),
            });
        };
        let added = !entries.iter().any(|listed| listed == entry);
        if added {
            entries.push(entry.to_owned());
            self.text
                .replace_range(start..end, &Self::declaration(&entries));
        }
        debug!(path = %path.display(), entry, added, "the schema lists the registry");
        Ok(added)
    }

    /// Where the list's declaration starts and ends in the source, and its entries.
    fn list(&self) -> Option<(usize, usize, Vec<String>)> {
        let start = self.text.find(OPEN)?;
        let inner_start = start + OPEN.len();
        let inner_len = self.text.get(inner_start..)?.find("];")?;
        let entries = self
            .text
            .get(inner_start..inner_start + inner_len)?
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(str::to_owned)
            .collect();
        Some((start, inner_start + inner_len + 2, entries))
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;

    fn path() -> &'static Path {
        Path::new("apps/main/src/typedb.rs")
    }

    fn source(entries: &[&str]) -> String {
        let entries: Vec<String> = entries.iter().map(|entry| (*entry).to_owned()).collect();
        format!(
            "use x;\n\n{}\n\nfn schema() {{}}\n",
            SchemaRegistries::declaration(&entries)
        )
    }

    #[test]
    fn no_registry_is_an_empty_list_on_one_line() {
        assert_eq!(
            SchemaRegistries::declaration(&[]),
            "const REGISTRIES: &[fn(TypeqlSchema) -> TypeqlSchema] = &[];"
        );
    }

    #[test]
    fn the_first_registry_is_listed_on_the_declarations_line() {
        let mut registries = SchemaRegistries::parse(source(&[]));
        assert!(
            registries
                .add("domain_acme::models::typedb::register", path())
                .unwrap()
        );
        assert_eq!(
            registries.text(),
            "use x;\n\nconst REGISTRIES: &[fn(TypeqlSchema) -> TypeqlSchema] = &[domain_acme::models::typedb::register];\n\nfn schema() {}\n"
        );
    }

    #[test]
    fn a_list_too_wide_for_one_line_holds_one_registry_a_line() {
        let mut registries =
            SchemaRegistries::parse(source(&["domain_acme::models::typedb::register"]));
        registries
            .add("domain_billing::models::typedb::register", path())
            .unwrap();
        assert!(
            registries.text().contains(
                "= &[\n    domain_acme::models::typedb::register,\n    domain_billing::models::typedb::register,\n];\n"
            ),
            "{}",
            registries.text()
        );
    }

    #[test]
    fn a_registry_listed_already_is_kept_whichever_way_the_list_is_written() {
        let both = source(&[
            "domain_acme::models::typedb::register",
            "domain_billing::models::typedb::register",
        ]);
        let mut registries = SchemaRegistries::parse(both.clone());
        assert!(
            !registries
                .add("domain_billing::models::typedb::register", path())
                .unwrap()
        );
        assert_eq!(registries.text(), both);
    }

    #[test]
    fn a_file_without_the_list_is_refused_naming_the_registry_to_add() {
        let mut registries = SchemaRegistries::parse("fn schema() {}\n");
        let err = registries
            .add("domain_acme::models::typedb::register", path())
            .unwrap_err();
        assert_eq!(err.error_code(), "CLI_116");
        assert!(
            err.to_string()
                .contains("add `domain_acme::models::typedb::register` to it by hand"),
            "{err}"
        );
    }
}
