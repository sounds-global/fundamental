//! The engine's answers as this crate's: a row's concepts, and a `fetch` document as JSON.

use serde_json::{Map, Value as Json, json};
use typedb_answer::{Concept as EngineConcept, Thing, Type, variable_value::VariableValue};
use typedb_compiler::VariablePosition;
use typedb_concept::{thing::thing_manager::ThingManager, type_::type_manager::TypeManager};
use typedb_encoding::{graph::type_::Kind, value::value_type::ValueType};
use typedb_executor::{
    document::{ConceptDocument, DocumentLeaf, DocumentMap, DocumentNode},
    row::MaybeOwnedRow,
};
use typedb_ir::{pattern::ParameterID, pipeline::ParameterRegistry};
use typedb_resource::profile::StorageCounters;
use typedb_storage::snapshot::ReadableSnapshot;

use super::{Concept, MemoryError, Row, values};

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
    ) -> Result<Row, MemoryError> {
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
    ) -> Result<Json, MemoryError> {
        self.node(document.root, parameters)
    }

    fn entry(&self, value: &VariableValue<'_>) -> Result<Concept, MemoryError> {
        match value {
            VariableValue::None => Ok(Concept::None),
            VariableValue::Type(type_) => self.type_(type_),
            VariableValue::Thing(thing) => self.thing(thing),
            VariableValue::Value(value) => Ok(Concept::Value(values::from_engine(value)?)),
            VariableValue::ThingList(things) => Ok(Concept::List(
                things
                    .iter()
                    .map(|thing| self.thing(thing))
                    .collect::<Result<_, _>>()?,
            )),
            VariableValue::ValueList(list) => Ok(Concept::List(
                list.iter()
                    .map(|value| values::from_engine(value).map(Concept::Value))
                    .collect::<Result<_, _>>()?,
            )),
        }
    }

    fn label(&self, type_: &Type) -> Result<String, MemoryError> {
        let label = type_
            .get_label(self.snapshot, self.types)
            .map_err(|error| MemoryError::engine(&error))?;
        Ok(label.scoped_name().as_str().to_owned())
    }

    fn type_(&self, type_: &Type) -> Result<Concept, MemoryError> {
        let label = self.label(type_)?;
        Ok(match type_ {
            Type::Entity(_) => Concept::EntityType { label },
            Type::Relation(_) => Concept::RelationType { label },
            Type::Attribute(_) => Concept::AttributeType { label },
            Type::RoleType(_) => Concept::RoleType { label },
        })
    }

    fn thing(&self, thing: &Thing) -> Result<Concept, MemoryError> {
        let label = self.label(&thing.type_())?;
        match thing {
            Thing::Entity(_) => Ok(Concept::Entity { label }),
            Thing::Relation(_) => Ok(Concept::Relation { label }),
            Thing::Attribute(attribute) => {
                let value = attribute
                    .get_value(self.snapshot, self.things, StorageCounters::DISABLED)
                    .map_err(|error| MemoryError::engine(&error))?;
                Ok(Concept::Attribute {
                    label,
                    value: values::from_engine(&value)?,
                })
            }
        }
    }

    fn node(
        &self,
        node: DocumentNode,
        parameters: &ParameterRegistry,
    ) -> Result<Json, MemoryError> {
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
        entries: impl Iterator<Item = (Result<String, MemoryError>, DocumentNode)>,
        parameters: &ParameterRegistry,
    ) -> Result<Json, MemoryError> {
        let mut object = Map::new();
        for (name, node) in entries {
            object.insert(name?, self.node(node, parameters)?);
        }
        Ok(Json::Object(object))
    }

    fn leaf(&self, leaf: DocumentLeaf) -> Result<Json, MemoryError> {
        match leaf {
            DocumentLeaf::Empty => Ok(Json::Null),
            DocumentLeaf::Kind(kind) => Ok(Json::from(kind_name(kind))),
            DocumentLeaf::Concept(EngineConcept::Value(value)) => values::to_json(&value),
            DocumentLeaf::Concept(EngineConcept::Type(type_)) => self.type_json(&type_),
            DocumentLeaf::Concept(EngineConcept::Thing(Thing::Attribute(attribute))) => {
                let value = attribute
                    .get_value(self.snapshot, self.things, StorageCounters::DISABLED)
                    .map_err(|error| MemoryError::engine(&error))?;
                values::to_json(&value)
            }
            // The engine refuses a `fetch` of an entity or a relation before it runs.
            DocumentLeaf::Concept(EngineConcept::Thing(_)) => {
                Err(MemoryError::unsupported("entity or relation in a document"))
            }
        }
    }

    fn type_json(&self, type_: &Type) -> Result<Json, MemoryError> {
        let label = self.label(type_)?;
        let Type::Attribute(attribute) = type_ else {
            return Ok(json!({ "kind": kind_name(type_.kind()), "label": label }));
        };
        let value_type = attribute
            .get_value_type_without_source(self.snapshot, self.types)
            .map_err(|error| MemoryError::engine(&error))?;
        let value_type = match value_type {
            None => "none".to_owned(),
            Some(ValueType::Struct(_)) => return Err(MemoryError::unsupported("struct")),
            Some(value_type) => value_type.to_string(),
        };
        Ok(json!({ "kind": "attribute", "label": label, "valueType": value_type }))
    }
}

/// The name the query gave a key of its `fetch`: the engine registers every one before it runs.
fn user_key(parameters: &ParameterRegistry, key: &ParameterID) -> Result<String, MemoryError> {
    let name = parameters.fetch_key(key).cloned();
    name.ok_or_else(|| MemoryError::unsupported("fetch key the engine did not register"))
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
