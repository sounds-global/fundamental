//! The engine's answers as the seam's: a row's concepts, and a `fetch` document as JSON.

use std::fmt::Write as _;

use fundamental_typeql::{Concept, Row, TypeqlError, TypeqlResult};
use serde_json::{Map, Value as Json, json};
use typedb_answer::{Concept as EngineConcept, Thing, Type, variable_value::VariableValue};
use typedb_compiler::VariablePosition;
use typedb_concept::{
    error::ConceptReadError,
    thing::{ThingAPI, thing_manager::ThingManager},
    type_::type_manager::TypeManager,
};
use typedb_encoding::{graph::type_::Kind, value::value_type::ValueType};
use typedb_executor::{
    document::{ConceptDocument, DocumentLeaf, DocumentMap, DocumentNode},
    pipeline::PipelineExecutionError,
    row::MaybeOwnedRow,
};
use typedb_ir::{pattern::ParameterID, pipeline::ParameterRegistry};
use typedb_resource::profile::StorageCounters;
use typedb_storage::snapshot::ReadableSnapshot;

use super::{Report, values};

/// What reading a concept back takes: the transaction's snapshot and its two managers.
pub(crate) struct Reader<'a, S> {
    pub(crate) snapshot: &'a S,
    pub(crate) types: &'a TypeManager,
    pub(crate) things: &'a ThingManager,
}

impl<S: ReadableSnapshot> Reader<'_, S> {
    /// One row, with the columns in the order given: the caller sorts them by name.
    pub(crate) fn row(
        &self,
        row: &MaybeOwnedRow<'_>,
        columns: &[(String, VariablePosition)],
    ) -> TypeqlResult<Row> {
        let mut concepts = Vec::with_capacity(columns.len());
        for (name, position) in columns {
            concepts.push((name.clone(), self.entry(row.get(*position))?));
        }
        Ok(Row::new(concepts))
    }

    /// One `fetch` document as the JSON a driver's `ConceptDocument::into_json` gives.
    pub(crate) fn document(
        &self,
        document: ConceptDocument,
        parameters: &ParameterRegistry,
    ) -> TypeqlResult<Json> {
        self.node(document.root, parameters)
    }

    fn entry(&self, value: &VariableValue<'_>) -> TypeqlResult<Concept> {
        match value {
            VariableValue::None => Ok(Concept::None),
            VariableValue::Type(type_) => Ok(Concept::Type {
                label: self.label(type_)?,
            }),
            VariableValue::Thing(thing) => self.thing(thing),
            VariableValue::Value(value) => Ok(Concept::Value(values::from_engine(value)?)),
            // TypeDB 3 answers no list yet, and no model field holds one.
            VariableValue::ThingList(_) | VariableValue::ValueList(_) => {
                Err(values::unsupported("list"))
            }
        }
    }

    /// A type's label as the server sends it: a role type's is scoped, `relation:role`.
    fn label(&self, type_: &Type) -> TypeqlResult<String> {
        let label = type_
            .get_label(self.snapshot, self.types)
            .map_err(unreadable)?;
        Ok(label.scoped_name().as_str().to_owned())
    }

    fn thing(&self, thing: &Thing) -> TypeqlResult<Concept> {
        let label = self.label(&thing.type_())?;
        match thing {
            Thing::Entity(entity) => Ok(Concept::Entity {
                label,
                instance: instance_token(&Vec::from(entity.iid())),
            }),
            Thing::Relation(relation) => Ok(Concept::Relation {
                label,
                instance: instance_token(&Vec::from(relation.iid())),
            }),
            Thing::Attribute(attribute) => {
                let value = attribute
                    .get_value(self.snapshot, self.things, StorageCounters::DISABLED)
                    .map_err(unreadable)?;
                Ok(Concept::Attribute {
                    label,
                    value: values::from_engine(&value)?,
                })
            }
        }
    }

    fn node(&self, node: DocumentNode, parameters: &ParameterRegistry) -> TypeqlResult<Json> {
        match node {
            DocumentNode::List(list) => Ok(Json::Array(
                list.list
                    .into_iter()
                    .map(|node| self.node(node, parameters))
                    .collect::<Result<_, _>>()?,
            )),
            DocumentNode::Map(DocumentMap::UserKeys(map)) => {
                let named = map
                    .into_iter()
                    .map(|(key, node)| (user_key(parameters, &key), node));
                self.object(named, parameters)
            }
            DocumentNode::Map(DocumentMap::GeneratedKeys(map)) => {
                let named = map
                    .into_iter()
                    .map(|(key, node)| (Ok(key.scoped_name().as_str().to_owned()), node));
                self.object(named, parameters)
            }
            DocumentNode::Leaf(leaf) => self.leaf(leaf),
        }
    }

    fn object(
        &self,
        entries: impl Iterator<Item = (TypeqlResult<String>, DocumentNode)>,
        parameters: &ParameterRegistry,
    ) -> TypeqlResult<Json> {
        let mut object = Map::new();
        for (name, node) in entries {
            object.insert(name?, self.node(node, parameters)?);
        }
        Ok(Json::Object(object))
    }

    fn leaf(&self, leaf: DocumentLeaf) -> TypeqlResult<Json> {
        match leaf {
            DocumentLeaf::Empty => Ok(Json::Null),
            DocumentLeaf::Kind(kind) => Ok(Json::from(kind_name(kind))),
            DocumentLeaf::Concept(EngineConcept::Value(value)) => values::to_json(&value),
            DocumentLeaf::Concept(EngineConcept::Type(type_)) => self.type_json(&type_),
            DocumentLeaf::Concept(EngineConcept::Thing(Thing::Attribute(attribute))) => {
                let value = attribute
                    .get_value(self.snapshot, self.things, StorageCounters::DISABLED)
                    .map_err(unreadable)?;
                values::to_json(&value)
            }
            // The engine refuses a `fetch` of an entity or a relation before it runs.
            DocumentLeaf::Concept(EngineConcept::Thing(_)) => Err(not_a_document(
                "an entity or a relation cannot be fetched as a document",
            )),
        }
    }

    fn type_json(&self, type_: &Type) -> TypeqlResult<Json> {
        let label = self.label(type_)?;
        let Type::Attribute(attribute) = type_ else {
            return Ok(json!({ "kind": kind_name(type_.kind()), "label": label }));
        };
        let value_type = attribute
            .get_value_type_without_source(self.snapshot, self.types)
            .map_err(unreadable)?;
        let value_type = match value_type {
            None => "none".to_owned(),
            Some(ValueType::Struct(_)) => return Err(values::unsupported("struct")),
            Some(value_type) => value_type.to_string(),
        };
        Ok(json!({ "kind": "attribute", "label": label, "valueType": value_type }))
    }
}

/// The name the query gave a key of its `fetch`: the engine registers every one before it runs.
fn user_key(parameters: &ParameterRegistry, key: &ParameterID) -> TypeqlResult<String> {
    let name = parameters.fetch_key(key).cloned();
    name.ok_or_else(|| not_a_document("the engine did not register a key of the fetch"))
}

/// The refusal of a concept the engine could not read while an answer was written out, as
/// the server sends it.
fn unreadable(error: Box<ConceptReadError>) -> TypeqlError {
    Report::of(
        &PipelineExecutionError::ConceptRead {
            typedb_source: error,
        },
        &[],
    )
    .error()
}

/// A document that cannot be written as JSON, as the driver's backend words it.
fn not_a_document(reason: &str) -> TypeqlError {
    TypeqlError::Server {
        code: String::new(),
        detail: format!("a fetched document is not JSON: {reason}"),
    }
}

/// What tells an instance from every other: its id in the engine, written as a driver
/// writes it.
fn instance_token(iid: &[u8]) -> String {
    let mut token = String::with_capacity(2 + iid.len() * 2);
    token.push_str("0x");
    for byte in iid {
        // Writing to a `String` cannot fail.
        let _ = write!(token, "{byte:02x}");
    }
    token
}

/// A kind as a driver names it.
const fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Entity => "entity",
        Kind::Attribute => "attribute",
        Kind::Relation => "relation",
        Kind::Role => "relation:role",
    }
}
