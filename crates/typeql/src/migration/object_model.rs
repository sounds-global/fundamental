//! [`ObjectModel`]: one entity or relation type of a [`SchemaModel`](super::SchemaModel).

use std::collections::{BTreeMap, BTreeSet};

use fundamental_core::model::typeql::{EntityType, Owns, Plays, RelationType};

use super::object_kind::ObjectKind;
use super::owns_model::OwnsModel;
use super::role_model::RoleModel;

/// An entity or relation type, owned and comparable, without its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ObjectModel {
    /// Entity or relation.
    pub(crate) kind: ObjectKind,
    /// The label of its supertype, if any.
    pub(crate) sub: Option<String>,
    /// Whether it is `@abstract`.
    pub(crate) is_abstract: bool,
    /// The roles it relates itself, by name. Empty for an entity type.
    pub(crate) relates: BTreeMap<String, RoleModel>,
    /// What it owns itself, by the attribute type's label.
    pub(crate) owns: BTreeMap<String, OwnsModel>,
    /// The roles it plays itself: the relation type's label, then the role's name.
    pub(crate) plays: BTreeSet<(String, String)>,
}

impl ObjectModel {
    /// A type of `kind` that declares nothing yet.
    pub(crate) const fn bare(kind: ObjectKind) -> Self {
        Self {
            kind,
            sub: None,
            is_abstract: false,
            relates: BTreeMap::new(),
            owns: BTreeMap::new(),
            plays: BTreeSet::new(),
        }
    }

    /// The entity type a model declares; refused by what is wrong with it.
    pub(crate) fn of_entity(declared: &EntityType) -> Result<Self, String> {
        let mut model = Self::bare(ObjectKind::Entity);
        model.sub = declared.sub.map(str::to_owned);
        model.is_abstract = declared.is_abstract;
        model.declare(declared.owns, declared.plays)?;
        Ok(model)
    }

    /// The relation type a model declares; refused by what is wrong with it.
    pub(crate) fn of_relation(declared: &RelationType) -> Result<Self, String> {
        let mut model = Self::bare(ObjectKind::Relation);
        model.sub = declared.sub.map(str::to_owned);
        model.is_abstract = declared.is_abstract;
        for role in declared.relates {
            let taken = model
                .relates
                .insert(role.name.to_owned(), RoleModel::of(role));
            if taken.is_some() {
                return Err(format!("it relates `{}` twice", role.name));
            }
        }
        model.declare(declared.owns, declared.plays)?;
        Ok(model)
    }

    fn declare(&mut self, owns: &[Owns], plays: &[Plays]) -> Result<(), String> {
        for owned in owns {
            let model = OwnsModel::of(owned).map_err(|category| {
                format!("its `owns {}` declares {category} twice", owned.attribute)
            })?;
            if self
                .owns
                .insert(owned.attribute.to_owned(), model)
                .is_some()
            {
                return Err(format!("it owns `{}` twice", owned.attribute));
            }
        }
        for played in plays {
            self.plays
                .insert((played.relation.to_owned(), played.role.to_owned()));
        }
        Ok(())
    }

    /// The statement declaring it under `label` with everything it declares, without the
    /// `define` keyword.
    pub(crate) fn written(&self, label: &str) -> String {
        let mut text = self.head_written(label);
        text.pop();
        for (attribute, owns) in &self.owns {
            text.push_str(", ");
            text.push_str(&owns.written(attribute));
        }
        for (relation, role) in &self.plays {
            text.push_str(&format!(", plays {relation}:{role}"));
        }
        text.push(';');
        text
    }

    /// The statement declaring the type itself under `label`: its kind, `@abstract`, its
    /// supertype and its roles, and nothing that names another type.
    pub(crate) fn head_written(&self, label: &str) -> String {
        let mut text = format!("{} {label}", self.kind);
        if self.is_abstract {
            text.push_str(" @abstract");
        }
        if let Some(parent) = &self.sub {
            text.push_str(", sub ");
            text.push_str(parent);
        }
        for (name, role) in &self.relates {
            text.push_str(", ");
            text.push_str(&role.written(name));
        }
        text.push(';');
        text
    }
}
