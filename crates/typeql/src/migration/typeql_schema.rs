//! [`TypeqlSchema`]: the models of an application, collected into one schema.

use fundamental_core::model::typeql::{
    AttributeType, EntityType, RelationType, TypeChanges, check_label,
};
use fundamental_core::model::{TypeqlAttribute, TypeqlEntity, TypeqlRelation};

use super::attribute_model::AttributeModel;
use super::declarations::Declarations;
use super::diff::diff;
use super::object_kind::ObjectKind;
use super::object_model::ObjectModel;
use super::resealing::Resealing;
use super::{MigrationStep, RESERVED_PREFIX, SchemaModel, SealedModel, TypeqlMigrationError};
use crate::TypeqlFunction;

/// The registry of an application's TypeDB models: the source of truth its migrations are
/// generated from.
///
/// List every model once. An entity or a relation brings the attribute types of its fields
/// with it, and the supertypes of each; [`attribute`](Self::attribute) is for one no
/// registered model owns.
///
/// ```
/// use fundamental_macros::{Attribute, Entity};
/// use fundamental_typeql::migration::TypeqlSchema;
///
/// #[derive(Attribute, Debug, Clone, PartialEq)]
/// struct Email(String);
///
/// #[derive(Entity, Debug, PartialEq)]
/// struct Person {
///     #[entity(id)]
///     id: String,
///     email: Email,
/// }
///
/// let schema = TypeqlSchema::new().entity::<Person>();
/// let model = schema.model()?;
/// assert_eq!(model.labels().collect::<Vec<_>>(), ["email", "person-id", "person"]);
/// # Ok::<(), fundamental_typeql::migration::TypeqlMigrationError>(())
/// ```
///
/// # Renames and removals
///
/// A label that disappears from the models is never dropped on that evidence alone: the
/// generator refuses until the registry says what happened to it.
///
/// - [`renamed`](Self::renamed) and [`renamed_role`](Self::renamed_role): the type or role
///   was this one before. Its instances keep their data under the new label.
/// - [`retired`](Self::retired), [`retired_owns`](Self::retired_owns) and
///   [`retired_role`](Self::retired_role): it is gone on purpose and may be dropped.
///
/// A model says most of these itself, beside what changed, and registering it forwards them:
/// `was = "…"` on the struct, on a field or on a role, and
/// `retired(owns = […], roles = […])` on the struct. A whole type that is gone has no model
/// left to say so, and is [`retired`](Self::retired) here.
///
/// ```
/// use fundamental_macros::Entity;
/// use fundamental_typeql::migration::TypeqlSchema;
///
/// #[derive(Entity)]
/// #[entity(was = "user", retired(owns = ["user-fax"]))]
/// struct Person {
///     #[entity(id, was = "user-id")]
///     id: String,
/// }
///
/// // As `.renamed("user", "person").renamed("user-id", "person-id")
/// //     .retired_owns("person", "user-fax")` beside the model would.
/// let schema = TypeqlSchema::new().entity::<Person>();
/// assert!(schema.model().is_ok());
/// ```
///
/// A declaration stays in the registry after its migration is written: it does nothing once
/// the snapshot has caught up, and it keeps a database that is several migrations behind
/// explained.
///
/// # Functions
///
/// [`function`](Self::function) registers a `#[typeql::function]`. A new one is defined, one
/// whose signature or body changed is redefined, and one that is gone is undefined once
/// [`retired_function`](Self::retired_function) names it: all after the types they use.
#[derive(Debug, Clone, Default)]
#[must_use]
pub struct TypeqlSchema {
    attributes: Vec<AttributeType>,
    entities: Vec<EntityType>,
    relations: Vec<RelationType>,
    /// The functions, each by its name and as its `fun` text.
    functions: Vec<(&'static str, String)>,
    declared: Declarations,
    /// The labels ciphertexts are bound to: each type with an encrypted field, and the
    /// attribute type of each such field. None is renamed.
    sealed: Vec<&'static str>,
    /// The entities and relations that hold an encrypted field, in registration order.
    sealed_models: Vec<SealedModel>,
}

impl TypeqlSchema {
    /// A registry with no model.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers the attribute type `A` stands for, its supertypes, and what it says it was
    /// called.
    pub fn attribute<A: TypeqlAttribute>(mut self) -> Self {
        self.attributes.extend_from_slice(A::ANCESTORS);
        if let Some(was) = A::WAS {
            self.rename(was, A::TYPE.label);
        }
        self.attribute_type(A::TYPE)
    }

    /// Registers the entity type of `E`, the attribute types of its fields with their
    /// supertypes, and what the model says was renamed or retired.
    pub fn entity<E: TypeqlEntity>(mut self) -> Self {
        self.attributes.extend_from_slice(E::ATTRIBUTES);
        for ancestors in E::ATTRIBUTE_ANCESTORS {
            self.attributes.extend_from_slice(ancestors);
        }
        self.changed(E::TYPE.label, E::ATTRIBUTES, &E::CHANGES);
        E::each_sealed_label(&mut |label| self.seals(label));
        self.holds_sealed(SealedModel::of_entity::<E>());
        self.entity_type(E::TYPE)
    }

    /// Registers the relation type of `R`, the attribute types of its fields with their
    /// supertypes, and what the model says was renamed or retired.
    pub fn relation<R: TypeqlRelation>(mut self) -> Self {
        self.attributes.extend_from_slice(R::ATTRIBUTES);
        for ancestors in R::ATTRIBUTE_ANCESTORS {
            self.attributes.extend_from_slice(ancestors);
        }
        self.changed(R::TYPE.label, R::ATTRIBUTES, &R::CHANGES);
        R::each_sealed_label(&mut |label| self.seals(label));
        self.holds_sealed(SealedModel::of_relation::<R>());
        self.relation_type(R::TYPE)
    }

    /// Declares what the model labelled `label`, whose fields are stored under `attributes`,
    /// says was renamed or retired.
    fn changed(&mut self, label: &str, attributes: &[AttributeType], changes: &TypeChanges) {
        if let Some(was) = changes.was {
            self.rename(was, label);
        }
        for (attribute, was) in attributes.iter().zip(changes.attributes_were) {
            if let Some(was) = was {
                self.rename(was, attribute.label);
            }
        }
        for (old, new) in changes.roles_were {
            let renamed = (label.to_owned(), (*old).to_owned(), (*new).to_owned());
            if !self.declared.renamed_roles.contains(&renamed) {
                self.declared.renamed_roles.push(renamed);
            }
        }
        for attribute in changes.retired_owns {
            self.declared
                .retired_owns
                .insert((label.to_owned(), (*attribute).to_owned()));
        }
        for role in changes.retired_roles {
            self.declared
                .retired_roles
                .insert((label.to_owned(), (*role).to_owned()));
        }
    }

    /// Notes that ciphertexts are bound to `label`: a type with an encrypted field, or the
    /// attribute type of one.
    fn seals(&mut self, label: &'static str) {
        if !self.sealed.contains(&label) {
            self.sealed.push(label);
        }
    }

    /// Lists `model` once among those a key rotation reseals, when it holds an encrypted field.
    fn holds_sealed(&mut self, model: Option<SealedModel>) {
        let listed = |model: &SealedModel| {
            self.sealed_models
                .iter()
                .any(|known| known.label() == model.label())
        };
        if let Some(model) = model.filter(|model| !listed(model)) {
            self.sealed_models.push(model);
        }
    }

    /// The registered entities and relations that hold an encrypted field, their own or an
    /// inherited one, in registration order: every model a key rotation has to reseal, and
    /// what an app's migrate binary runs `stale` and `reseal` over.
    ///
    /// A model registered by hand ([`entity_type`](Self::entity_type),
    /// [`relation_type`](Self::relation_type)) has no Rust type to say what it seals, and is
    /// never listed.
    ///
    /// ```
    /// use fundamental_core::secrets::SecretString;
    /// use fundamental_macros::Entity;
    /// use fundamental_typeql::migration::TypeqlSchema;
    ///
    /// #[derive(Entity)]
    /// struct Patient {
    ///     #[entity(id)]
    ///     id: String,
    ///     #[entity(encrypted = "pii")]
    ///     diagnosis: SecretString,
    /// }
    ///
    /// #[derive(Entity)]
    /// struct Ward {
    ///     #[entity(id)]
    ///     id: String,
    /// }
    ///
    /// let schema = TypeqlSchema::new().entity::<Ward>().entity::<Patient>();
    /// let sealed: Vec<_> = schema
    ///     .sealed_models()
    ///     .iter()
    ///     .map(|model| (model.label(), model.type_name()))
    ///     .collect();
    /// assert_eq!(sealed, [("patient", "Patient")]);
    /// ```
    #[must_use]
    pub fn sealed_models(&self) -> &[SealedModel] {
        &self.sealed_models
    }

    /// Declares once that the type labelled `new` was labelled `old`: several models share an
    /// attribute type, and each says what it was.
    fn rename(&mut self, old: &str, new: &str) {
        let renamed = (old.to_owned(), new.to_owned());
        if !self.declared.renamed.contains(&renamed) {
            self.declared.renamed.push(renamed);
        }
    }

    /// Registers an attribute type written out by hand, for one no Rust type stands for.
    pub fn attribute_type(mut self, declared: AttributeType) -> Self {
        self.attributes.push(declared);
        self
    }

    /// Registers an entity type written out by hand. Its attribute types are registered
    /// with [`attribute_type`](Self::attribute_type).
    pub fn entity_type(mut self, declared: EntityType) -> Self {
        self.entities.push(declared);
        self
    }

    /// Registers a relation type written out by hand. Its attribute types are registered
    /// with [`attribute_type`](Self::attribute_type).
    pub fn relation_type(mut self, declared: RelationType) -> Self {
        self.relations.push(declared);
        self
    }

    /// Registers the function `F`, a `#[typeql::function]`.
    ///
    /// ```
    /// use fundamental_macros::Entity;
    /// use fundamental_typeql::migration::{SchemaModel, TypeqlSchema};
    /// use fundamental_typeql::{function, typeql};
    ///
    /// #[derive(Entity, Debug, PartialEq)]
    /// struct Person {
    ///     #[entity(id)]
    ///     id: String,
    /// }
    ///
    /// #[function]
    /// fn head_count() -> i64 {
    ///     typeql! { match $p isa {Person}; return count; }
    /// }
    ///
    /// let schema = TypeqlSchema::new().entity::<Person>().function::<head_count>();
    /// let steps = schema.steps_from(&SchemaModel::default())?;
    /// let last = steps.last().map(|step| step.statement().to_owned());
    /// assert_eq!(
    ///     last.as_deref(),
    ///     Some("define\n  fun head_count() -> integer: match $p isa person; return count;")
    /// );
    /// # Ok::<(), fundamental_typeql::migration::TypeqlMigrationError>(())
    /// ```
    pub fn function<F: TypeqlFunction>(mut self) -> Self {
        self.functions.push((F::NAME, F::definition()));
        self
    }

    /// Says the function `name` is gone on purpose: the next migration undefines it.
    pub fn retired_function(mut self, name: impl Into<String>) -> Self {
        self.declared.retired_functions.insert(name.into());
        self
    }

    /// Says the type now labelled `new` was labelled `old`: the next migration renames it
    /// and its instances keep their data.
    ///
    /// A type with an encrypted field, and the attribute type of one, cannot be renamed:
    /// a ciphertext is bound to both labels, so [`model`](Self::model) refuses it.
    pub fn renamed(mut self, old: impl Into<String>, new: impl Into<String>) -> Self {
        self.declared.renamed.push((old.into(), new.into()));
        self
    }

    /// Says the role `new` of the relation type `relation` (its label now) was named `old`.
    pub fn renamed_role(
        mut self,
        relation: impl Into<String>,
        old: impl Into<String>,
        new: impl Into<String>,
    ) -> Self {
        self.declared
            .renamed_roles
            .push((relation.into(), old.into(), new.into()));
        self
    }

    /// Says the type labelled `label` is gone on purpose: the next migration drops it.
    /// TypeDB refuses while it has instances.
    pub fn retired(mut self, label: impl Into<String>) -> Self {
        self.declared.retired.insert(label.into());
        self
    }

    /// Says `owner` no longer owns `attribute` on purpose: the next migration drops the
    /// ownership. TypeDB refuses while an instance still owns one.
    pub fn retired_owns(mut self, owner: impl Into<String>, attribute: impl Into<String>) -> Self {
        self.declared
            .retired_owns
            .insert((owner.into(), attribute.into()));
        self
    }

    /// Says the role `role` of `relation` is gone on purpose: the next migration drops it.
    pub fn retired_role(mut self, relation: impl Into<String>, role: impl Into<String>) -> Self {
        self.declared
            .retired_roles
            .insert((relation.into(), role.into()));
        self
    }

    /// The one schema the registered models make.
    ///
    /// # Errors
    /// [`TypeqlMigrationError::Reserved`] for a label under
    /// [`RESERVED_PREFIX`], and [`TypeqlMigrationError::InvalidSchema`] when a label cannot
    /// be one, one label is declared two ways, a `@regex` is one its literal cannot hold, a string a `@values` or a `@range` names is
    /// one TypeDB cannot print back, a type names one that is not registered (its
    /// supertype, an attribute it owns, a role it plays or specialises), supertypes form a
    /// cycle, a relation has no role, a label is both declared and retired or renamed
    /// away, a label ciphertexts are bound to is renamed, or a function's definition is not TypeQL, is registered twice under one name, or
    /// is both registered and retired.
    pub fn model(&self) -> Result<SchemaModel, TypeqlMigrationError> {
        let mut model = SchemaModel::default();
        for attribute in &self.attributes {
            let declared = AttributeModel::of(attribute)
                .map_err(|wrong| invalid(attribute.label, format!("it {wrong}")))?;
            usable(attribute.label, model.objects.contains_key(attribute.label))?;
            let known = model
                .attributes
                .entry(attribute.label.to_owned())
                .or_insert_with(|| declared.clone());
            if *known != declared {
                return Err(twice(attribute.label));
            }
        }
        let entities = self.entities.iter().map(|entity| {
            let declared = ObjectModel::of_entity(entity);
            (entity.label, declared)
        });
        let relations = self.relations.iter().map(|relation| {
            let declared = ObjectModel::of_relation(relation);
            (relation.label, declared)
        });
        for (label, declared) in entities.chain(relations) {
            let declared = declared.map_err(|reason| invalid(label, reason))?;
            usable(label, model.attributes.contains_key(label))?;
            let known = model
                .objects
                .entry(label.to_owned())
                .or_insert_with(|| declared.clone());
            if *known != declared {
                return Err(twice(label));
            }
        }
        references_hold(&model)?;
        self.declare_functions(&mut model)?;
        self.declarations_hold(&model)?;
        Ok(model)
    }

    /// Adds each registered function to `model`, as TypeDB's grammar writes it back: the
    /// same text a schema read from the database holds for it.
    fn declare_functions(&self, model: &mut SchemaModel) -> Result<(), TypeqlMigrationError> {
        for (name, definition) in &self.functions {
            let parsed = typeql::parse_definition_function(definition)
                .map_err(|error| invalid(name, format!("its definition is not TypeQL: {error}")))?;
            let written = parsed.to_string();
            let known = model
                .functions
                .entry((*name).to_owned())
                .or_insert_with(|| written.clone());
            if *known != written {
                return Err(invalid(
                    name,
                    "two functions are registered under it; one name is one function",
                ));
            }
        }
        Ok(())
    }

    /// The steps that turn the schema `current` into the one the models make, in an order
    /// TypeDB accepts, each one schema query.
    ///
    /// # Errors
    /// What [`model`](Self::model) refuses, and [`TypeqlMigrationError::Refused`] when
    /// `current` holds a type, an ownership, a role or a function the models no longer
    /// declare and the registry neither retires it nor says what it was renamed to, and
    /// [`TypeqlMigrationError::Resealed`] when a field `current` stores became encrypted, or
    /// stopped being encrypted, under the label it had and without the transition that
    /// converts it in place (`sealing`, `unsealing`).
    pub fn steps_from(
        &self,
        current: &SchemaModel,
    ) -> Result<Vec<MigrationStep>, TypeqlMigrationError> {
        diff(current, &self.model()?, &self.declared, Resealing::Refused)
    }

    /// What `current`, the schema a database holds, is short of the models: the steps of
    /// [`steps_from`](Self::steps_from), to be shown and never run as they stand.
    ///
    /// Where `steps_from` refuses a field that changed whether it is encrypted, this reports
    /// it, as the step that gives its attribute type the marker of an encrypted field (a
    /// `@regex` only a ciphertext envelope matches) or takes it away.
    ///
    /// # Errors
    /// What [`steps_from`](Self::steps_from) refuses, apart from
    /// [`TypeqlMigrationError::Resealed`].
    pub fn drift_from(
        &self,
        current: &SchemaModel,
    ) -> Result<Vec<MigrationStep>, TypeqlMigrationError> {
        diff(current, &self.model()?, &self.declared, Resealing::Reported)
    }

    fn declarations_hold(&self, model: &SchemaModel) -> Result<(), TypeqlMigrationError> {
        let retired = &self.declared.retired_functions;
        if let Some(name) = retired.iter().find(|n| model.functions.contains_key(*n)) {
            return Err(invalid(
                name,
                "the function is both registered and retired; keep one",
            ));
        }
        if let Some(label) = self.declared.retired.iter().find(|l| model.declares(l)) {
            return Err(invalid(label, "it is both declared and retired; keep one"));
        }
        for (old, new) in &self.declared.renamed {
            if model.declares(old) {
                return Err(invalid(
                    old,
                    format!("it is both declared and renamed to `{new}`; keep one"),
                ));
            }
            if !model.declares(new) {
                return Err(invalid(
                    new,
                    format!("`{old}` is renamed to it, and it is not registered"),
                ));
            }
            if self.sealed.contains(&new.as_str()) {
                return Err(invalid(
                    new,
                    format!(
                        "`{old}` is renamed to it, and the ciphertexts of its encrypted fields \
                         are bound to the label `{old}`: none would decrypt. Keep the label \
                         `{old}`, or move the data to a new type"
                    ),
                ));
            }
        }
        for (relation, old, new) in &self.declared.renamed_roles {
            let roles = model.objects.get(relation).map(|object| &object.relates);
            if !roles.is_some_and(|roles| roles.contains_key(new) && !roles.contains_key(old)) {
                return Err(invalid(
                    relation,
                    format!(
                        "its role `{old}` is renamed to `{new}`: it must relate `{new}` and \
                         no longer `{old}`"
                    ),
                ));
            }
        }
        Ok(())
    }
}

fn invalid(label: &str, reason: impl Into<String>) -> TypeqlMigrationError {
    TypeqlMigrationError::InvalidSchema {
        label: label.to_owned(),
        reason: reason.into(),
    }
}

fn twice(label: &str) -> TypeqlMigrationError {
    invalid(
        label,
        "two models declare it differently; one label is one type, declared one way",
    )
}

/// Whether `label` can label a model's type; `other_kind` says a type of another kind
/// already has it.
fn usable(label: &str, other_kind: bool) -> Result<(), TypeqlMigrationError> {
    if label.starts_with(RESERVED_PREFIX) {
        return Err(TypeqlMigrationError::Reserved {
            label: label.to_owned(),
        });
    }
    check_label(label)
        .map_err(|refusal| invalid(label, format!("it cannot be a label: {refusal}")))?;
    if other_kind {
        return Err(invalid(
            label,
            "it labels both an attribute type and an entity or relation type",
        ));
    }
    Ok(())
}

/// Whether every type a type of `model` names is in `model`, and is what it must be.
fn references_hold(model: &SchemaModel) -> Result<(), TypeqlMigrationError> {
    for (label, attribute) in &model.attributes {
        let parent = |at: &str| model.attributes.get(at).map(|a| a.sub.as_deref());
        supertypes_end(label, model.attributes.len(), parent)?;
        if let Some(parent) = &attribute.sub
            && !model.attributes.contains_key(parent)
        {
            return Err(unregistered(label, "its supertype", parent, "attribute"));
        }
    }
    for (label, object) in &model.objects {
        let parent = |at: &str| model.objects.get(at).map(|o| o.sub.as_deref());
        supertypes_end(label, model.objects.len(), parent)?;
        if let Some(parent) = &object.sub
            && model.objects.get(parent).map(|o| o.kind) != Some(object.kind)
        {
            let kind = object.kind.to_string();
            return Err(unregistered(label, "its supertype", parent, &kind));
        }
        if let Some(attribute) = object
            .owns
            .keys()
            .find(|a| !model.attributes.contains_key(*a))
        {
            return Err(unregistered(label, "it owns", attribute, "attribute"));
        }
        roles_hold(model, label, object)?;
    }
    Ok(())
}

fn unregistered(label: &str, what: &str, named: &str, kind: &str) -> TypeqlMigrationError {
    invalid(
        label,
        format!("{what} `{named}`, which is not a registered {kind} type"),
    )
}

/// Whether the chain of supertypes above `label` ends; `parent` answers a label's supertype,
/// or `None` for a label that is not registered.
fn supertypes_end<'m>(
    label: &str,
    types: usize,
    parent: impl Fn(&str) -> Option<Option<&'m str>>,
) -> Result<(), TypeqlMigrationError> {
    let mut at = parent(label).flatten();
    for _ in 0..types {
        match at {
            Some(here) => at = parent(here).flatten(),
            None => return Ok(()),
        }
    }
    Err(invalid(label, "its supertypes form a cycle"))
}

/// Whether `relation` or one of its supertypes relates the role `role`.
fn relates(model: &SchemaModel, relation: &str, role: &str) -> bool {
    let mut at = model.objects.get(relation);
    for _ in 0..=model.objects.len() {
        match at {
            Some(here) if here.relates.contains_key(role) => return true,
            Some(here) => at = here.sub.as_ref().and_then(|sub| model.objects.get(sub)),
            None => return false,
        }
    }
    false
}

/// Whether the roles `object` plays, relates and specialises exist.
fn roles_hold(
    model: &SchemaModel,
    label: &str,
    object: &ObjectModel,
) -> Result<(), TypeqlMigrationError> {
    for (relation, role) in &object.plays {
        let is_relation = model
            .objects
            .get(relation)
            .is_some_and(|played| played.kind == ObjectKind::Relation);
        if !is_relation {
            return Err(unregistered(
                label,
                "it plays a role of",
                relation,
                "relation",
            ));
        }
        if !relates(model, relation, role) {
            return Err(invalid(
                label,
                format!("it plays `{relation}:{role}`, and `{relation}` relates no `{role}`"),
            ));
        }
    }
    if object.kind == ObjectKind::Entity {
        return Ok(());
    }
    for (name, role) in &object.relates {
        check_label(name).map_err(|refusal| {
            invalid(
                label,
                format!("its role `{name}` cannot be a label: {refusal}"),
            )
        })?;
        let Some(specialised) = &role.specialises else {
            continue;
        };
        let inherited = object
            .sub
            .as_deref()
            .is_some_and(|parent| relates(model, parent, specialised));
        if !inherited {
            return Err(invalid(
                label,
                format!(
                    "its role `{name}` specialises `{specialised}`, which no supertype relates"
                ),
            ));
        }
    }
    let inherits = object.sub.as_deref().is_some_and(|parent| {
        model
            .objects
            .get(parent)
            .is_some_and(|p| has_role(model, p))
    });
    if object.relates.is_empty() && !inherits {
        return Err(invalid(
            label,
            "a relation type must relate at least one role",
        ));
    }
    Ok(())
}

/// Whether `object` or one of its supertypes relates any role.
fn has_role(model: &SchemaModel, object: &ObjectModel) -> bool {
    let mut at = Some(object);
    for _ in 0..=model.objects.len() {
        match at {
            Some(here) if !here.relates.is_empty() => return true,
            Some(here) => at = here.sub.as_ref().and_then(|sub| model.objects.get(sub)),
            None => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;
    use fundamental_core::model::typeql::{
        Cardinality, Owns, Plays, Role, ValueConstraint, ValueType,
    };

    use super::*;

    const NAME: AttributeType = AttributeType {
        label: "name",
        sub: None,
        is_abstract: false,
        value: ValueType::String,
        constraints: &[],
        independent: false,
    };

    const OWNS_NAME: Owns = Owns {
        attribute: "name",
        cardinality: Cardinality::ONE,
        key: true,
        unique: true,
        constraints: &[],
    };

    const PERSON: EntityType = EntityType {
        label: "person",
        sub: None,
        is_abstract: false,
        owns: &[OWNS_NAME],
        plays: &[Plays {
            relation: "employment",
            role: "employee",
        }],
    };

    const EMPLOYEE: Role = Role {
        name: "employee",
        specialises: None,
        is_abstract: false,
        cardinality: Cardinality::ONE,
    };

    const EMPLOYMENT: RelationType = RelationType {
        label: "employment",
        sub: None,
        is_abstract: false,
        relates: &[EMPLOYEE],
        owns: &[],
        plays: &[],
    };

    fn schema() -> TypeqlSchema {
        TypeqlSchema::new()
            .attribute_type(NAME)
            .entity_type(PERSON)
            .relation_type(EMPLOYMENT)
    }

    /// The label and the reason `schema` is refused with.
    fn invalid_in(schema: &TypeqlSchema) -> (String, String) {
        match schema.model() {
            Err(error @ TypeqlMigrationError::InvalidSchema { .. }) => {
                assert_eq!(error.error_code(), "TYPEQL_MIG_001");
                let TypeqlMigrationError::InvalidSchema { label, reason } = error else {
                    unreachable!()
                };
                (label, reason)
            }
            other => panic!("not refused as invalid: {other:?}"),
        }
    }

    #[test]
    fn the_registered_models_make_one_schema() {
        let model = schema().model().expect("one schema");
        assert_eq!(
            model.to_string(),
            "define\n  attribute name, value string;\n  entity person, owns name @key, plays \
             employment:employee;\n  relation employment, relates employee @card(1..1);\n"
        );
    }

    #[test]
    fn a_label_ciphertexts_are_bound_to_is_not_renamed() {
        let mut sealed = schema();
        sealed.seals("person");
        sealed.seals("name");

        let (label, reason) = invalid_in(&sealed.clone().renamed("user", "person"));
        assert_eq!(label, "person");
        assert!(reason.contains("bound to the label `user`"), "{reason}");
        let (label, _) = invalid_in(&sealed.clone().renamed("title", "name"));
        assert_eq!(label, "name");
        let other = sealed.renamed("job", "employment");
        assert!(other.model().is_ok());
    }

    #[test]
    fn a_type_registered_twice_the_same_way_is_one_type() {
        let twice = schema().attribute_type(NAME).entity_type(PERSON);
        assert_eq!(twice.model().expect("one"), schema().model().expect("one"));
    }

    #[test]
    fn one_label_declared_with_two_value_types_is_refused() {
        let other = AttributeType {
            value: ValueType::Integer,
            ..NAME
        };
        let (label, reason) = invalid_in(&schema().attribute_type(other));
        assert_eq!(label, "name");
        assert!(
            reason.contains("two models declare it differently"),
            "{reason}"
        );
    }

    #[test]
    fn one_label_for_an_attribute_and_an_entity_type_is_refused() {
        let clash = EntityType {
            label: "name",
            owns: &[],
            plays: &[],
            ..PERSON
        };
        let (label, reason) = invalid_in(&schema().entity_type(clash));
        assert_eq!(label, "name");
        assert!(reason.contains("both an attribute type and"), "{reason}");
    }

    #[test]
    fn a_reserved_label_is_refused() {
        let ledger = EntityType {
            label: "fundamental-migration",
            owns: &[],
            plays: &[],
            ..PERSON
        };
        let refused = schema().entity_type(ledger).model().expect_err("refused");
        assert!(
            matches!(&refused, TypeqlMigrationError::Reserved { label } if label == "fundamental-migration"),
            "{refused:?}"
        );
        assert_eq!(refused.error_code(), "TYPEQL_MIG_002");
    }

    #[test]
    fn a_label_typeql_cannot_name_is_refused() {
        let spaced = AttributeType {
            label: "full name",
            ..NAME
        };
        let (label, reason) = invalid_in(&schema().attribute_type(spaced));
        assert_eq!(label, "full name");
        assert!(reason.contains("cannot be a label"), "{reason}");
    }

    #[test]
    fn an_owned_attribute_type_that_is_not_registered_is_refused() {
        let unowned = TypeqlSchema::new()
            .entity_type(PERSON)
            .relation_type(EMPLOYMENT);
        let (label, reason) = invalid_in(&unowned);
        assert_eq!(label, "person");
        assert!(
            reason.contains("it owns `name`, which is not a registered attribute type"),
            "{reason}"
        );
    }

    #[test]
    fn a_played_relation_or_role_that_is_not_registered_is_refused() {
        let alone = TypeqlSchema::new().attribute_type(NAME).entity_type(PERSON);
        let (_, reason) = invalid_in(&alone);
        assert!(
            reason.contains("`employment`, which is not a registered relation type"),
            "{reason}"
        );

        let other_role = RelationType {
            relates: &[Role {
                name: "employer",
                ..EMPLOYEE
            }],
            ..EMPLOYMENT
        };
        let wrong = TypeqlSchema::new()
            .attribute_type(NAME)
            .entity_type(PERSON)
            .relation_type(other_role);
        let (_, reason) = invalid_in(&wrong);
        assert!(
            reason.contains("`employment` relates no `employee`"),
            "{reason}"
        );
    }

    #[test]
    fn a_supertype_that_is_not_registered_or_of_another_kind_is_refused() {
        let student = EntityType {
            label: "student",
            sub: Some("being"),
            owns: &[],
            plays: &[],
            ..PERSON
        };
        let (label, reason) = invalid_in(&schema().entity_type(student));
        assert_eq!(label, "student");
        assert!(
            reason.contains("its supertype `being`, which is not a registered entity type"),
            "{reason}"
        );

        let of_relation = EntityType {
            sub: Some("employment"),
            ..student
        };
        let (_, reason) = invalid_in(&schema().entity_type(of_relation));
        assert!(reason.contains("not a registered entity type"), "{reason}");
    }

    #[test]
    fn supertypes_that_form_a_cycle_are_refused() {
        let a = EntityType {
            label: "a",
            sub: Some("b"),
            owns: &[],
            plays: &[],
            ..PERSON
        };
        let b = EntityType {
            label: "b",
            sub: Some("a"),
            ..a
        };
        let (_, reason) = invalid_in(&TypeqlSchema::new().entity_type(a).entity_type(b));
        assert!(reason.contains("cycle"), "{reason}");
    }

    #[test]
    fn a_role_played_or_specialised_may_be_a_supertypes() {
        let internship = RelationType {
            label: "internship",
            sub: Some("employment"),
            relates: &[Role {
                name: "intern",
                specialises: Some("employee"),
                ..EMPLOYEE
            }],
            ..EMPLOYMENT
        };
        let trainee = EntityType {
            label: "trainee",
            owns: &[],
            plays: &[Plays {
                relation: "internship",
                role: "intern",
            }],
            ..PERSON
        };
        let model = schema()
            .relation_type(internship)
            .entity_type(trainee)
            .model();
        assert!(model.is_ok(), "{model:?}");

        let stray = RelationType {
            relates: &[Role {
                name: "intern",
                specialises: Some("boss"),
                ..EMPLOYEE
            }],
            ..internship
        };
        let (label, reason) = invalid_in(&schema().relation_type(stray));
        assert_eq!(label, "internship");
        assert!(
            reason.contains("specialises `boss`, which no supertype relates"),
            "{reason}"
        );
    }

    #[test]
    fn a_relation_with_no_role_of_its_own_or_inherited_is_refused() {
        let empty = RelationType {
            label: "nothing",
            relates: &[],
            ..EMPLOYMENT
        };
        let (label, reason) = invalid_in(&schema().relation_type(empty));
        assert_eq!(label, "nothing");
        assert!(reason.contains("at least one role"), "{reason}");
    }

    #[test]
    fn a_constraint_category_declared_twice_is_refused() {
        let twice = AttributeType {
            label: "code",
            constraints: &[ValueConstraint::Regex("a"), ValueConstraint::Regex("b")],
            ..NAME
        };
        let (label, reason) = invalid_in(&schema().attribute_type(twice));
        assert_eq!(label, "code");
        assert!(reason.contains("@regex twice"), "{reason}");
    }

    #[test]
    fn a_regex_registered_by_hand_that_typeql_cannot_write_is_refused() {
        let escaped = AttributeType {
            label: "code",
            constraints: &[ValueConstraint::Regex(r#"^\"\d+\"$"#)],
            ..NAME
        };
        let refused = schema()
            .attribute_type(escaped)
            .model()
            .expect_err("refused");
        assert_eq!(refused.error_code(), "TYPEQL_MIG_001");
        let (label, reason) = invalid_in(&schema().attribute_type(escaped));
        assert_eq!(label, "code");
        assert!(
            reason.starts_with("it declares a `@regex` that cannot be written"),
            "{reason}"
        );
    }

    #[test]
    fn a_listed_value_registered_by_hand_that_typedb_cannot_print_back_is_refused() {
        let trailing = AttributeType {
            label: "code",
            constraints: &[ValueConstraint::Values(&[r#""C:\\""#])],
            ..NAME
        };
        let refused = schema()
            .attribute_type(trailing)
            .model()
            .expect_err("refused");
        assert_eq!(refused.error_code(), "TYPEQL_MIG_001");
        let (label, reason) = invalid_in(&schema().attribute_type(trailing));
        assert_eq!(label, "code");
        assert!(
            reason.starts_with(r#"it declares the value "C:\\": "#),
            "{reason}"
        );
    }

    #[test]
    fn a_label_both_declared_and_retired_or_renamed_away_is_refused() {
        let (label, reason) = invalid_in(&schema().retired("person"));
        assert_eq!(label, "person");
        assert!(reason.contains("both declared and retired"), "{reason}");
        let (_, reason) = invalid_in(&schema().renamed("person", "employment"));
        assert!(reason.contains("both declared and renamed"), "{reason}");
        let (label, reason) = invalid_in(&schema().renamed("human", "being"));
        assert_eq!(label, "being");
        assert!(reason.contains("not registered"), "{reason}");
        let (_, reason) = invalid_in(&schema().renamed_role("employment", "employee", "worker"));
        assert!(reason.contains("must relate `worker`"), "{reason}");
    }

    #[test]
    fn the_steps_from_an_empty_schema_declare_every_model() {
        let steps = schema().steps_from(&SchemaModel::default()).expect("steps");
        let statements: Vec<&str> = steps.iter().map(MigrationStep::statement).collect();
        assert_eq!(
            statements,
            [
                "define attribute name, value string;",
                "define relation employment, relates employee @card(1..1);",
                "define entity person;",
                "define person owns name @key;",
                "define person plays employment:employee;",
            ]
        );
        let now = schema().model().expect("one schema");
        assert!(schema().steps_from(&now).expect("steps").is_empty());
    }

    #[test]
    fn a_retired_type_is_dropped_and_an_undeclared_one_refused() {
        let current = SchemaModel::parse(
            "define attribute name, value string; attribute nick, value string; entity person, \
             owns name @key, plays employment:employee; relation employment, relates employee \
             @card(1..1);",
        )
        .expect("parsed");
        let refused = schema().steps_from(&current).expect_err("refused");
        assert!(
            matches!(refused, TypeqlMigrationError::Refused { .. }),
            "{refused:?}"
        );
        let steps = schema()
            .retired("nick")
            .steps_from(&current)
            .expect("steps");
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].statement(), "undefine nick;");
        assert_eq!(
            steps[0].safety(),
            fundamental_db::migration::SafetyTier::Destructive
        );
    }

    mod declared_on_the_model {
        use fundamental_macros::{Attribute, Entity, Relation};

        use super::super::TypeqlSchema;

        #[derive(Attribute)]
        #[attribute(abstract)]
        struct Contact(String);

        #[derive(Attribute, Debug, Clone, PartialEq)]
        #[attribute(sub(Contact), was = "mail")]
        struct Email(String);

        #[derive(Entity)]
        #[entity(was = "user", retired(owns = ["user-fax"]), plays(Job::worker))]
        struct Person {
            #[entity(id, was = "user-id")]
            id: String,
            email: Email,
        }

        #[derive(Relation)]
        #[relation(was = "employment", retired(owns = ["job-grade"], roles = ["witness"]))]
        struct Job {
            #[relation(role(Person), was = "employee")]
            worker: String,
            #[relation(was = "job-from")]
            since: i64,
        }

        fn pair(old: &str, new: &str) -> (String, String) {
            (old.to_owned(), new.to_owned())
        }

        #[test]
        fn a_model_forwards_what_it_says_was_renamed_and_retired() {
            let schema = TypeqlSchema::new().entity::<Person>().relation::<Job>();
            assert_eq!(
                schema.declared.renamed,
                [
                    pair("user", "person"),
                    pair("user-id", "person-id"),
                    pair("mail", "email"),
                    pair("employment", "job"),
                    pair("job-from", "job-since"),
                ]
            );
            assert_eq!(
                schema.declared.renamed_roles,
                [("job".to_owned(), "employee".to_owned(), "worker".to_owned())]
            );
            assert!(
                schema
                    .declared
                    .retired_owns
                    .contains(&pair("person", "user-fax"))
            );
            assert!(
                schema
                    .declared
                    .retired_owns
                    .contains(&pair("job", "job-grade"))
            );
            assert!(
                schema
                    .declared
                    .retired_roles
                    .contains(&pair("job", "witness"))
            );
        }

        #[test]
        fn a_models_declarations_are_those_the_builder_calls_make() {
            let declared = TypeqlSchema::new().entity::<Person>().relation::<Job>();
            let by_hand = TypeqlSchema::new()
                .renamed("user", "person")
                .renamed("user-id", "person-id")
                .renamed("mail", "email")
                .renamed("employment", "job")
                .renamed("job-from", "job-since")
                .renamed_role("job", "employee", "worker")
                .retired_owns("person", "user-fax")
                .retired_owns("job", "job-grade")
                .retired_role("job", "witness");
            assert_eq!(
                format!("{:?}", declared.declared),
                format!("{:?}", by_hand.declared)
            );
        }

        #[test]
        fn an_attribute_brings_its_supertype_and_says_what_it_was_once() {
            let schema = TypeqlSchema::new()
                .attribute::<Email>()
                .entity::<Person>()
                .relation::<Job>();
            assert_eq!(
                schema
                    .declared
                    .renamed
                    .iter()
                    .filter(|(old, _)| old == "mail")
                    .count(),
                1
            );
            let model = schema
                .model()
                .expect("the supertype is registered with its subtype");
            assert!(model.labels().any(|label| label == "contact"));
        }
    }
}
