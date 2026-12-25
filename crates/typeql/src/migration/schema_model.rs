//! [`SchemaModel`]: a whole TypeDB schema, owned and comparable.

use std::collections::BTreeMap;
use std::fmt;

use super::attribute_model::AttributeModel;
use super::dialect::Dialect;
use super::object_kind::ObjectKind;
use super::object_model::ObjectModel;
use super::parse_schema::parse_schema;
use super::{RESERVED_PREFIX, TypeqlMigrationError};

/// One TypeDB schema: its attribute, entity and relation types with everything they declare,
/// and its functions.
///
/// The same value is built three ways, so the three can be compared and diffed: from the
/// registered models ([`TypeqlSchema::model`](super::TypeqlSchema::model)), from schema text
/// ([`parse`](Self::parse): the snapshot file; [`parse_live`](Self::parse_live): what a
/// database answers), and from the live database ([`live_schema`](super::live_schema)).
///
/// Its [`Display`](fmt::Display) is one `define` query declaring all of it, which
/// [`parse`](Self::parse) reads back to an equal model:
///
/// ```
/// use fundamental_typeql::migration::SchemaModel;
///
/// let text = "define\n  attribute name, value string;\n  entity person, owns name @card(0..1);\n";
/// let model = SchemaModel::parse(text)?;
/// assert_eq!(model.to_string(), text);
/// assert_eq!(model.labels().collect::<Vec<_>>(), ["name", "person"]);
/// # Ok::<(), fundamental_typeql::migration::TypeqlMigrationError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SchemaModel {
    /// The attribute types, by label.
    pub(crate) attributes: BTreeMap<String, AttributeModel>,
    /// The entity and relation types, by label. They share one namespace with each other and
    /// with the attribute types.
    pub(crate) objects: BTreeMap<String, ObjectModel>,
    /// The functions, each by its name and as its whole `fun` text, as TypeDB's grammar
    /// writes it back: two definitions are the same function when their texts are equal.
    pub(crate) functions: BTreeMap<String, String>,
}

impl SchemaModel {
    /// The model of schema `text`: one `define` query written for TypeDB to read, as the
    /// snapshot file holds it. Lines starting with `#` are comments; empty text is the empty
    /// schema.
    ///
    /// An ownership or a role with no `@card` gets TypeDB's default, `@card(0..1)`. A value
    /// a constraint names is held in one spelling, the server's, however the text spells it:
    /// `1e3` is `1000.0`, and `'draft'` is `"draft"`.
    ///
    /// For the schema a database answers, use [`parse_live`](Self::parse_live): TypeDB does
    /// not print a string the way it reads one.
    ///
    /// # Errors
    /// [`TypeqlMigrationError::Unparsable`] when the text is not TypeQL, is not a `define`,
    /// or declares what the model does not hold (a struct, a list ownership, `@cascade`, …).
    pub fn parse(text: &str) -> Result<Self, TypeqlMigrationError> {
        parse_schema(text, Dialect::Written)
    }

    /// The model of schema `text` as a TypeDB server printed it: what
    /// [`TypeqlPool::schema`](crate::TypeqlPool::schema) answers.
    ///
    /// The server prints a string of a `@values` or a `@range` with each double quote
    /// escaped and nothing else, so a backslash and a line break in it stand for themselves;
    /// [`parse`](Self::parse) would read `"a\b"` as an `a` and a backspace. Nothing in the
    /// text is a comment.
    ///
    /// ```
    /// use fundamental_typeql::migration::SchemaModel;
    ///
    /// let printed = r#"define attribute path, value string @values("C:\temp");"#;
    /// let written = r#"define attribute path, value string @values("C:\\temp");"#;
    /// assert_eq!(SchemaModel::parse_live(printed)?, SchemaModel::parse(written)?);
    /// # Ok::<(), fundamental_typeql::migration::TypeqlMigrationError>(())
    /// ```
    ///
    /// # Errors
    /// As [`parse`](Self::parse).
    pub fn parse_live(text: &str) -> Result<Self, TypeqlMigrationError> {
        parse_schema(text, Dialect::Printed)
    }

    /// Whether it declares nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.attributes.is_empty() && self.objects.is_empty() && self.functions.is_empty()
    }

    /// The label of every type: attribute types, then entity and relation types, each group
    /// in label order.
    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.attributes
            .keys()
            .chain(self.objects.keys())
            .map(String::as_str)
    }

    /// The same schema without the types Fundamental keeps for itself, such as the migration
    /// ledger: what the application's models are compared with.
    #[must_use]
    pub fn without_reserved(mut self) -> Self {
        self.attributes
            .retain(|label, _| !label.starts_with(RESERVED_PREFIX));
        self.objects
            .retain(|label, _| !label.starts_with(RESERVED_PREFIX));
        self
    }

    /// Whether any type is labelled `label`.
    pub(crate) fn declares(&self, label: &str) -> bool {
        self.attributes.contains_key(label) || self.objects.contains_key(label)
    }

    /// The objects of `kind`, by label.
    fn of_kind(&self, kind: ObjectKind) -> impl Iterator<Item = (&String, &ObjectModel)> {
        self.objects
            .iter()
            .filter(move |(_, object)| object.kind == kind)
    }
}

impl fmt::Display for SchemaModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_empty() {
            return Ok(());
        }
        f.write_str("define\n")?;
        for (label, attribute) in &self.attributes {
            writeln!(f, "  {}", attribute.written(label))?;
        }
        for kind in [ObjectKind::Entity, ObjectKind::Relation] {
            for (label, object) in self.of_kind(kind) {
                writeln!(f, "  {}", object.written(label))?;
            }
        }
        for function in self.functions.values() {
            writeln!(f, "  {function}")?;
        }
        Ok(())
    }
}
