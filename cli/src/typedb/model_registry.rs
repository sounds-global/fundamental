//! [`ModelRegistry`]: a crate's `models/typedb.rs`, where its TypeDB models are registered.

use std::path::Path;

use tracing::debug;

use super::{ModelKind, layout_chain};
use crate::{CliError, CliResult};

/// The registry as `fun` first writes it, with no model registered.
const EMPTY: &str = "\
//! The TypeDB schema of this crate's models: every entity and relation, registered once.
//!
//! `fun generate model --db typeql` adds each model it writes to [`register`]; add a model
//! written by hand the same way. An app builds its schema, and from it its migrations, on
//! [`register`]; a test defines the models in a database of its own with [`define`].

use fundamental::typeql::TypeqlPool;
use fundamental::typeql::migration::{
    MigrationFile, SchemaModel, TypeqlMigrationError, TypeqlMigrator, TypeqlSchema,
};

/// `schema` with every TypeDB model of this crate registered.
pub fn register(schema: TypeqlSchema) -> TypeqlSchema {
    schema
}

/// The schema of this crate's models alone.
pub fn schema() -> TypeqlSchema {
    register(TypeqlSchema::new())
}

/// Defines this crate's models in the database of `pool`, as its migrations would: for a test,
/// whose database starts empty.
///
/// # Errors
/// What the schema refuses of the models, or the database of their definitions.
pub async fn define(pool: &TypeqlPool) -> Result<(), TypeqlMigrationError> {
    let steps = schema().steps_from(&SchemaModel::default())?;
    let text: String = steps
        .iter()
        .map(|step| format!(\"{}\\n\", step.statement()))
        .collect();
    let file = MigrationFile::new(\"0001_models\", text)?;
    TypeqlMigrator::new(pool.clone()).apply_all(&[file]).await?;
    Ok(())
}
";

/// The line that opens the function the models are registered in.
const REGISTER: &str = "pub fn register(schema: TypeqlSchema) -> TypeqlSchema {\n";

/// The source of a crate's `models/typedb.rs`: the one place its TypeDB models are listed, which
/// the app's schema and the crate's tests are both built on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModelRegistry {
    text: String,
}

impl ModelRegistry {
    /// The module of `models/` that holds the registry.
    pub(crate) const MODULE: &'static str = "typedb";

    /// The crate feature the registry is compiled with: the models themselves need none.
    pub(crate) const FEATURE: &'static str = "typeql";

    /// The line that declares the registry in `models/mod.rs`, without its gate.
    pub(crate) const DECLARATION: &'static str = "pub mod typedb;";

    /// The lines that declare the registry in a `models/mod.rs` written with it, behind
    /// [`Self::FEATURE`].
    pub(crate) fn declaration() -> String {
        format!(
            "\n#[cfg(feature = \"{}\")]\n{}\n",
            Self::FEATURE,
            Self::DECLARATION
        )
    }

    /// The registry of a crate with no TypeDB model yet.
    pub(crate) fn empty() -> Self {
        Self {
            text: EMPTY.to_owned(),
        }
    }

    /// The registry whose source is `text`.
    pub(crate) fn parse(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    /// The registry's source.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Registers the model `type_name` of the sibling module `module`: its import, and its call
    /// in `register`, laid out as `rustfmt` would. `false` when it is registered already, and
    /// nothing changes. `path` is the file the source was read from, named in a refusal.
    ///
    /// # Errors
    /// [`CliError::RegistryShape`] when the source has no import to put the model's beside, or no
    /// `register` function as `fun` writes it.
    pub(crate) fn register(
        &mut self,
        kind: ModelKind,
        module: &str,
        type_name: &str,
        path: &Path,
    ) -> CliResult<bool> {
        let added = !self.text.contains(&format!("::<{type_name}>()"));
        if added {
            let call = format!(".{}::<{type_name}>()", kind.method());
            let import = format!("use super::{module}::{type_name};\n");
            self.text = self.with_model(&call, &import, path)?;
        }
        debug!(path = %path.display(), model = type_name, added, "the registry holds the model");
        Ok(added)
    }

    /// The source with `call` in `register` and the line `import` among its imports.
    fn with_model(&self, call: &str, import: &str, path: &Path) -> CliResult<String> {
        let shape = |reason: &str| CliError::RegistryShape {
            path: path.display().to_string(),
            reason: reason.to_owned(),
            entry: call.to_owned(),
        };
        let registered = with_call(&self.text, call)
            .ok_or_else(|| shape("it has no `pub fn register(schema: TypeqlSchema)` body"))?;
        with_import(&registered, import)
            .ok_or_else(|| shape("it has no `use` line to import the model beside"))
    }
}

/// `source` with `call` added to the chain `register` answers, or `None` when `source` has no
/// such function. A body with a comment in it is not laid out again: the call goes on a line
/// of its own at its end.
fn with_call(source: &str, call: &str) -> Option<String> {
    let body_start = source.find(REGISTER)? + REGISTER.len();
    let body_len = source.get(body_start..)?.find("\n}")? + 1;
    let body = source.get(body_start..body_start + body_len)?;
    let laid_out = if body.contains("//") {
        format!("{}\n        {call}\n", body.trim_end())
    } else {
        let chain: String = body.lines().map(str::trim).collect();
        layout_chain(&format!("{chain}{call}"), 4)
    };
    let mut out = source.to_owned();
    out.replace_range(body_start..body_start + body_len, &laid_out);
    Some(out)
}

/// `source` with the line `import` among its `use super::` lines, in their order, which opens
/// after the other imports when it is the first; `None` when `source` imports nothing.
fn with_import(source: &str, import: &str) -> Option<String> {
    let mut offset = 0;
    let (mut after_uses, mut after_supers, mut before_greater) = (None, None, None);
    for line in source.split_inclusive('\n') {
        let end = offset + line.len();
        if line.starts_with("use super::") {
            if before_greater.is_none() && line > import {
                before_greater = Some(offset);
            }
            after_supers = Some(end);
        } else if line.starts_with("use ") || line.starts_with("};") {
            after_uses = Some(end);
        }
        offset = end;
    }
    let mut out = source.to_owned();
    match (before_greater.or(after_supers), after_uses) {
        (Some(at), _) => out.insert_str(at, import),
        (None, Some(at)) => out.insert_str(at, &format!("\n{import}")),
        (None, None) => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;

    fn path() -> &'static Path {
        Path::new("domain/acme/src/models/typedb.rs")
    }

    fn registered(models: &[(ModelKind, &str, &str)]) -> ModelRegistry {
        let mut registry = ModelRegistry::empty();
        for (kind, module, type_name) in models {
            assert!(registry.register(*kind, module, type_name, path()).unwrap());
        }
        registry
    }

    #[test]
    fn the_empty_registry_registers_nothing_and_parses_as_rust() {
        let registry = ModelRegistry::empty();
        assert!(
            registry.text().contains(
                "pub fn register(schema: TypeqlSchema) -> TypeqlSchema {\n    schema\n}\n"
            ),
            "{}",
            registry.text()
        );
        syn::parse_file(registry.text()).expect("the registry is Rust");
    }

    #[test]
    fn the_first_model_is_imported_after_the_framework_and_registered_on_one_line() {
        let registry = registered(&[(ModelKind::Entity, "person", "Person")]);
        let text = registry.text();
        assert!(
            text.contains(" TypeqlSchema,\n};\n\nuse super::person::Person;\n\n/// `schema` with"),
            "{text}"
        );
        assert!(
            text.contains("-> TypeqlSchema {\n    schema.entity::<Person>()\n}\n"),
            "{text}"
        );
        syn::parse_file(text).expect("the registry is Rust");
    }

    #[test]
    fn later_models_are_imported_in_order_and_registered_one_call_a_line() {
        let registry = registered(&[
            (ModelKind::Entity, "person", "Person"),
            (ModelKind::Relation, "employment", "Employment"),
            (ModelKind::Entity, "company", "Company"),
        ]);
        let text = registry.text();
        assert!(
            text.contains(
                "use super::company::Company;\nuse super::employment::Employment;\nuse super::person::Person;\n\n"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "    schema\n        .entity::<Person>()\n        .relation::<Employment>()\n        .entity::<Company>()\n}\n"
            ),
            "{text}"
        );
        syn::parse_file(text).expect("the registry is Rust");
    }

    #[test]
    fn registering_a_model_twice_changes_nothing() {
        let mut registry = registered(&[(ModelKind::Entity, "person", "Person")]);
        let before = registry.clone();
        assert!(
            !registry
                .register(ModelKind::Entity, "person", "Person", path())
                .unwrap()
        );
        assert_eq!(registry, before);
    }

    #[test]
    fn a_body_with_a_comment_keeps_its_lines_and_gains_the_call_at_its_end() {
        let text = ModelRegistry::empty().text().replace(
            "    schema\n}",
            "    schema\n        // People first.\n        .entity::<Person>()\n}",
        );
        let mut registry = ModelRegistry::parse(text);
        registry
            .register(ModelKind::Entity, "company", "Company", path())
            .unwrap();
        assert!(
            registry.text().contains(
                "    schema\n        // People first.\n        .entity::<Person>()\n        .entity::<Company>()\n}\n"
            ),
            "{}",
            registry.text()
        );
    }

    #[test]
    fn a_file_without_the_register_function_is_refused_naming_the_call_to_add() {
        let mut registry = ModelRegistry::parse("use fundamental::typeql::TypeqlPool;\n");
        let err = registry
            .register(ModelKind::Relation, "employment", "Employment", path())
            .unwrap_err();
        assert_eq!(err.error_code(), "CLI_116");
        assert!(
            matches!(&err, CliError::RegistryShape { entry, .. } if entry == ".relation::<Employment>()"),
            "{err:?}"
        );
        assert!(err.to_string().contains("domain/acme/src/models/typedb.rs"));
    }

    #[test]
    fn a_file_that_imports_nothing_is_refused_and_left_as_it_was() {
        let source = format!("{REGISTER}    schema\n}}\n");
        let mut registry = ModelRegistry::parse(source.clone());
        let err = registry
            .register(ModelKind::Entity, "person", "Person", path())
            .unwrap_err();
        assert_eq!(err.error_code(), "CLI_116");
        assert_eq!(registry.text(), source);
    }
}
