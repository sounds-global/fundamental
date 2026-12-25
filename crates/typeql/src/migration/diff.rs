//! The diff: the schema queries that turn one [`SchemaModel`] into another, in an order
//! TypeDB accepts.
//!
//! The order, each group in label order unless said otherwise:
//!
//! 1. renames of types, then of roles, so every later statement uses the new labels;
//! 2. new attribute types, supertypes first;
//! 3. new entity and relation types, supertypes first, each with its roles and nothing that
//!    names another type;
//! 4. changes to attribute types that stay;
//! 5. changes to the entity and relation types that stay: `@abstract`, `sub`, roles. In 4
//!    and 5 alike `@abstract` is taken away first, subtypes before supertypes, then
//!    supertypes change, then `@abstract` is given, supertypes first: an abstract type must
//!    have an abstract supertype at every statement;
//! 6. ownerships and played roles added or changed, on new and old types alike: by now every
//!    type and role they name exists;
//! 7. functions, which may name any type and each other: the new ones in one `define`, so
//!    they may call each other; then each changed one in a `redefine`; then the retired ones
//!    in an `undefine` each, a function before the ones it calls;
//! 8. removals from the types that stay: played roles, then ownerships, then roles;
//! 9. removed types: what they play, then entity and relation types, subtypes first, then
//!    attribute types, subtypes first.

use std::collections::BTreeMap;

use fundamental_core::model::typeql::Cardinality;

use super::attribute_model::AttributeModel;
use super::constraints::Constraints;
use super::declarations::Declarations;
use super::envelope_guard::EnvelopeGuard;
use super::object_kind::ObjectKind;
use super::object_model::ObjectModel;
use super::owns_model::OwnsModel;
use super::resealing::Resealing;
use super::role_model::RoleModel;
use super::stored_as::StoredAs;
use super::{MigrationStep, SchemaModel, TypeqlMigrationError};

/// The steps that turn `current` into `desired`.
///
/// # Errors
/// [`TypeqlMigrationError::Refused`] when a type, an ownership, a role or a function of
/// `current` is gone from `desired` and `declared` does not retire it, or a label changes
/// what kind of type it is; [`TypeqlMigrationError::Resealed`] when an attribute type that
/// stays goes straight from plain values to ciphertext, or back, and `resealing` refuses
/// that.
pub(crate) fn diff(
    current: &SchemaModel,
    desired: &SchemaModel,
    declared: &Declarations,
    resealing: Resealing,
) -> Result<Vec<MigrationStep>, TypeqlMigrationError> {
    let mut steps = Vec::new();
    let current = renamed(current, desired, declared, &mut steps);
    refuse_undeclared(&current, desired, declared)?;
    if resealing == Resealing::Refused {
        refuse_resealed(&current, desired)?;
    }
    added_types(&current, desired, &mut steps);
    changed_attributes(&current, desired, &mut steps);
    changed_heads(&current, desired, &mut steps);
    owned_and_played(&current, desired, &mut steps);
    functions(&current, desired, &mut steps);
    removed_capabilities(&current, desired, &mut steps);
    removed_types(&current, desired, &mut steps);
    Ok(steps)
}

/// `current` with every declared rename that is still to do done, each as a step.
fn renamed(
    current: &SchemaModel,
    desired: &SchemaModel,
    declared: &Declarations,
    steps: &mut Vec<MigrationStep>,
) -> SchemaModel {
    let mut now = current.clone();
    for (old, new) in &declared.renamed {
        if !now.declares(old) || now.declares(new) || !desired.declares(new) {
            continue;
        }
        let kind = now
            .objects
            .get(old)
            .map_or_else(|| "attribute".to_owned(), |object| object.kind.to_string());
        steps.push(MigrationStep::review(format!(
            "redefine {kind} {old} label {new};"
        )));
        rename_type(&mut now, old, new);
    }
    for (relation, old, new) in &declared.renamed_roles {
        let wanted = desired
            .objects
            .get(relation)
            .is_some_and(|object| object.relates.contains_key(new));
        let Some(object) = now.objects.get_mut(relation) else {
            continue;
        };
        if !wanted || object.relates.contains_key(new) {
            continue;
        }
        let Some(role) = object.relates.remove(old) else {
            continue;
        };
        object.relates.insert(new.clone(), role);
        steps.push(MigrationStep::review(format!(
            "redefine {relation}:{old} label {new};"
        )));
        rename_role(&mut now, relation, old, new);
    }
    now
}

/// Relabels the type `old` as `new` wherever `model` names it.
fn rename_type(model: &mut SchemaModel, old: &str, new: &str) {
    let swap = |name: &mut Option<String>| {
        if name.as_deref() == Some(old) {
            *name = Some(new.to_owned());
        }
    };
    if let Some(attribute) = model.attributes.remove(old) {
        model.attributes.insert(new.to_owned(), attribute);
    }
    if let Some(object) = model.objects.remove(old) {
        model.objects.insert(new.to_owned(), object);
    }
    model
        .attributes
        .values_mut()
        .for_each(|attribute| swap(&mut attribute.sub));
    for object in model.objects.values_mut() {
        swap(&mut object.sub);
        if let Some(owns) = object.owns.remove(old) {
            object.owns.insert(new.to_owned(), owns);
        }
        object.plays = std::mem::take(&mut object.plays)
            .into_iter()
            .map(|(relation, role)| {
                let relation = if relation == old {
                    new.to_owned()
                } else {
                    relation
                };
                (relation, role)
            })
            .collect();
    }
}

/// Renames the role `old` of `relation` as `new` wherever another type of `model` names it:
/// who plays it, and the roles of subtypes that specialise it.
fn rename_role(model: &mut SchemaModel, relation: &str, old: &str, new: &str) {
    let subtypes: Vec<String> = model
        .objects
        .keys()
        .filter(|label| label.as_str() != relation && descends(model, label, relation))
        .cloned()
        .collect();
    for object in model.objects.values_mut() {
        if object.plays.remove(&(relation.to_owned(), old.to_owned())) {
            object.plays.insert((relation.to_owned(), new.to_owned()));
        }
    }
    for label in subtypes {
        let roles = model
            .objects
            .get_mut(&label)
            .map(|object| &mut object.relates);
        for role in roles.into_iter().flat_map(BTreeMap::values_mut) {
            if role.specialises.as_deref() == Some(old) {
                role.specialises = Some(new.to_owned());
            }
        }
    }
}

/// Whether the object type `label` is `ancestor` or one of its subtypes.
fn descends(model: &SchemaModel, label: &str, ancestor: &str) -> bool {
    let mut at = Some(label);
    for _ in 0..=model.objects.len() {
        match at {
            Some(here) if here == ancestor => return true,
            Some(here) => at = model.objects.get(here).and_then(|o| o.sub.as_deref()),
            None => return false,
        }
    }
    false
}

/// What kind of type `label` is in `model`, in words.
fn kind_of(model: &SchemaModel, label: &str) -> Option<&'static str> {
    if model.attributes.contains_key(label) {
        return Some("an attribute type");
    }
    model.objects.get(label).map(|object| match object.kind {
        ObjectKind::Entity => "an entity type",
        ObjectKind::Relation => "a relation type",
    })
}

fn refuse_undeclared(
    current: &SchemaModel,
    desired: &SchemaModel,
    declared: &Declarations,
) -> Result<(), TypeqlMigrationError> {
    let mut report = String::new();
    let mut undeclared = |label: &str, reason: String| {
        report.push_str(&format!("\n  {label}: {reason}"));
    };
    for label in current.labels() {
        match (kind_of(current, label), kind_of(desired, label)) {
            (_, None) if !declared.retired.contains(label) => undeclared(
                label,
                "the type is gone; retire it with `TypeqlSchema::retired` to drop it, or say \
                 the type it became was `renamed` from it"
                    .to_owned(),
            ),
            (Some(was), Some(is)) if was != is => undeclared(
                label,
                format!("it was {was} and is now {is}; retire it and use another label"),
            ),
            _ => {}
        }
    }
    for (label, have) in &current.objects {
        let Some(want) = desired.objects.get(label) else {
            continue;
        };
        for attribute in have.owns.keys() {
            let retired = (label.clone(), attribute.clone());
            if !want.owns.contains_key(attribute) && !declared.retired_owns.contains(&retired) {
                undeclared(
                    label,
                    format!(
                        "`owns {attribute}` is gone; retire it with \
                         `TypeqlSchema::retired_owns` to drop it"
                    ),
                );
            }
        }
        for role in have.relates.keys() {
            let retired = (label.clone(), role.clone());
            if !want.relates.contains_key(role) && !declared.retired_roles.contains(&retired) {
                undeclared(
                    label,
                    format!(
                        "the role `{role}` is gone; retire it with \
                         `TypeqlSchema::retired_role` to drop it, or say the role it became \
                         was `renamed_role` from it"
                    ),
                );
            }
        }
    }
    report.push_str(&gone_functions(current, desired, declared));
    if report.is_empty() {
        Ok(())
    } else {
        Err(TypeqlMigrationError::Refused { report })
    }
}

/// Refuses an attribute type that stays and goes straight from plain values to ciphertext,
/// or back: the values stored under it are then not what the models read. Through a
/// transition (`sealing`, `unsealing`) it may, since the step that ends one is checked
/// against what is stored.
fn refuse_resealed(
    current: &SchemaModel,
    desired: &SchemaModel,
) -> Result<(), TypeqlMigrationError> {
    let report: String = desired
        .attributes
        .iter()
        .filter_map(|(label, want)| {
            let have = current.attributes.get(label)?;
            let had = StoredAs::of(have.constraints.regex.as_deref());
            let wanted = StoredAs::of(want.constraints.regex.as_deref());
            if had.may_become(wanted) {
                return None;
            }
            Some(if want.constraints.seals() {
                format!(
                    "\n  {label}: the field became encrypted, and what is stored under it is \
                     not ciphertext, so no stored value would be read. Convert it in place: \
                     mark the field `sealing`, migrate, seal what is stored with \
                     `seal_stored`, then remove `sealing`. Or keep the plain field, add the \
                     encrypted one under another name, move each value to it through a \
                     repository, then retire the plain one"
                )
            } else {
                format!(
                    "\n  {label}: the field is no longer encrypted, and what is stored under \
                     it is ciphertext, which would be read as the value. Convert it in \
                     place: keep the field a `String` marked `unsealing`, migrate, open what \
                     is stored with `open_stored`, then remove `unsealing`. Or keep the \
                     encrypted field, add the plain one under another name, move each value \
                     to it through a repository, then retire the encrypted one"
                )
            })
        })
        .collect();
    if report.is_empty() {
        Ok(())
    } else {
        Err(TypeqlMigrationError::Resealed { report })
    }
}

/// The lines of a refusal's report for the functions that are gone and not retired.
fn gone_functions(current: &SchemaModel, desired: &SchemaModel, declared: &Declarations) -> String {
    current
        .functions
        .keys()
        .filter(|name| !desired.functions.contains_key(*name))
        .filter(|name| !declared.retired_functions.contains(*name))
        .map(|name| {
            format!(
                "\n  {name}: the function is gone; retire it with \
                 `TypeqlSchema::retired_function` to undefine it"
            )
        })
        .collect()
}

/// `labels` with every supertype among them before its subtypes; `parent` names a label's
/// supertype.
fn supertypes_first<'a>(
    mut labels: Vec<&'a str>,
    parent: impl Fn(&str) -> Option<&'a str>,
) -> Vec<&'a str> {
    let mut ordered = Vec::with_capacity(labels.len());
    while !labels.is_empty() {
        let (ready, waiting): (Vec<&str>, Vec<&str>) = labels
            .iter()
            .partition(|label| parent(label).is_none_or(|parent| !labels.contains(&parent)));
        if ready.is_empty() {
            // A cycle of supertypes: the registry refuses one, so this is text read from
            // elsewhere. Written as it stands, for the server to refuse.
            ordered.extend(waiting);
            break;
        }
        ordered.extend(ready);
        labels = waiting;
    }
    ordered
}

fn added_types(current: &SchemaModel, desired: &SchemaModel, steps: &mut Vec<MigrationStep>) {
    let attributes = desired
        .attributes
        .keys()
        .filter(|label| !current.attributes.contains_key(*label))
        .map(String::as_str)
        .collect();
    let parent = |label: &str| desired.attributes.get(label)?.sub.as_deref();
    for label in supertypes_first(attributes, parent) {
        let written = desired.attributes[label].written(label);
        steps.push(MigrationStep::safe(format!("define {written}")));
    }
    let objects = desired
        .objects
        .keys()
        .filter(|label| !current.objects.contains_key(*label))
        .map(String::as_str)
        .collect();
    let parent = |label: &str| desired.objects.get(label)?.sub.as_deref();
    for label in supertypes_first(objects, parent) {
        let written = desired.objects[label].head_written(label);
        steps.push(MigrationStep::safe(format!("define {written}")));
    }
}

/// The steps for one annotation with no parameter that `have` and `want` disagree on.
fn toggled(have: bool, want: bool, on: MigrationStep, off: MigrationStep) -> Option<MigrationStep> {
    match (have, want) {
        (false, true) => Some(on),
        (true, false) => Some(off),
        _ => None,
    }
}

/// The steps for a supertype that changed. `declared_as` is the type with its kind, as a
/// `define` names it.
fn sub_steps(
    have: Option<&str>,
    want: Option<&str>,
    declared_as: &str,
    label: &str,
    steps: &mut Vec<MigrationStep>,
) {
    let statement = match (have, want) {
        (None, Some(parent)) => format!("define {declared_as} sub {parent};"),
        (Some(old), Some(parent)) if old != parent => {
            format!("redefine {declared_as} sub {parent};")
        }
        (Some(old), None) => format!("undefine sub {old} from {label};"),
        _ => return,
    };
    steps.push(MigrationStep::review(statement));
}

/// The steps for value constraints that changed. `target` is what carries them, as a
/// statement names it: `attribute name value string`, or `person owns name`.
fn constraint_steps(
    have: &Constraints,
    want: &Constraints,
    declared_as: &str,
    named_as: &str,
    steps: &mut Vec<MigrationStep>,
) {
    for ((category, old), (_, new)) in have.annotations().into_iter().zip(want.annotations()) {
        match (old, new) {
            (None, Some(new)) => steps.push(MigrationStep::review(format!(
                "define {declared_as} {new};"
            ))),
            (Some(old), Some(new)) if old != new => steps.push(MigrationStep::review(format!(
                "redefine {declared_as} {new};"
            ))),
            // Without the marker of an encrypted field, or of one in transition, ciphertext
            // is read as the value.
            (Some(_), None) if category == "@regex" && marked(have) => steps.push(
                MigrationStep::review(format!("undefine {category} from {named_as};")),
            ),
            (Some(_), None) => steps.push(MigrationStep::safe(format!(
                "undefine {category} from {named_as};"
            ))),
            _ => {}
        }
    }
}

/// Whether `constraints` hold one of the framework's markers: those of an attribute type
/// whose values are, or may be, ciphertext.
fn marked(constraints: &Constraints) -> bool {
    StoredAs::of(constraints.regex.as_deref()) != StoredAs::Plain
}

/// The step that refuses a migration while a value under `label` is still an envelope, when
/// an attribute type in transition is about to hold plain values: TypeDB checks nothing when
/// a `@regex` is taken away, or is replaced by one an envelope happens to match.
fn guard_step(label: &str, have: &Constraints, want: &Constraints) -> Option<MigrationStep> {
    let had = StoredAs::of(have.regex.as_deref());
    let wanted = StoredAs::of(want.regex.as_deref());
    (had.in_transition() && wanted == StoredAs::Plain)
        .then(|| MigrationStep::review(EnvelopeGuard::of(label).to_string()))
}

/// A type that stays, as far as `@abstract` and `sub` go.
struct Head<'a> {
    label: &'a str,
    /// The type with its kind, as a `define` names it.
    declared_as: String,
    /// Whether it is abstract, and its supertype: before, then after.
    have: (bool, Option<&'a str>),
    want: (bool, Option<&'a str>),
}

/// The steps for `@abstract` and `sub` over all of `heads`. An abstract type must have an
/// abstract supertype, so `@abstract` is taken away first, subtypes before their supertypes,
/// then supertypes change, then `@abstract` is given, supertypes before their subtypes.
fn head_steps(heads: &[Head<'_>], steps: &mut Vec<MigrationStep>) {
    let labels = || heads.iter().map(|head| head.label).collect::<Vec<_>>();
    let head = |label: &str| heads.iter().find(|head| head.label == label);
    let before = supertypes_first(labels(), |label| head(label)?.have.1);
    for head in before.into_iter().rev().filter_map(head) {
        if head.have.0 && !head.want.0 {
            let statement = format!("undefine @abstract from {};", head.label);
            steps.push(MigrationStep::safe(statement));
        }
    }
    for head in heads {
        sub_steps(
            head.have.1,
            head.want.1,
            &head.declared_as,
            head.label,
            steps,
        );
    }
    let after = supertypes_first(labels(), |label| head(label)?.want.1);
    for head in after.into_iter().filter_map(head) {
        if !head.have.0 && head.want.0 {
            let statement = format!("define {} @abstract;", head.declared_as);
            steps.push(MigrationStep::review(statement));
        }
    }
}

fn changed_attributes(
    current: &SchemaModel,
    desired: &SchemaModel,
    steps: &mut Vec<MigrationStep>,
) {
    let heads: Vec<Head<'_>> = desired
        .attributes
        .iter()
        .filter_map(|(label, want)| {
            let have = current.attributes.get(label)?;
            Some(Head {
                label,
                declared_as: format!("attribute {label}"),
                have: (have.is_abstract, have.sub.as_deref()),
                want: (want.is_abstract, want.sub.as_deref()),
            })
        })
        .collect();
    head_steps(&heads, steps);
    for (label, want) in &desired.attributes {
        if let Some(have) = current.attributes.get(label).filter(|have| *have != want) {
            changed_attribute(label, have, want, steps);
        }
    }
}

fn changed_attribute(
    label: &str,
    have: &AttributeModel,
    want: &AttributeModel,
    steps: &mut Vec<MigrationStep>,
) {
    let declared_as = format!("attribute {label}");
    steps.extend(toggled(
        have.independent,
        want.independent,
        MigrationStep::safe(format!("define {declared_as} @independent;")),
        MigrationStep::review(format!("undefine @independent from {label};")),
    ));
    match (have.value, want.value) {
        (None, Some(value)) => steps.push(MigrationStep::review(format!(
            "define {declared_as} value {value};"
        ))),
        (Some(old), Some(value)) if old != value => steps.push(MigrationStep::review(format!(
            "redefine {declared_as} value {value};"
        ))),
        (Some(old), None) => steps.push(MigrationStep::review(format!(
            "undefine value {old} from {label};"
        ))),
        _ => {}
    }
    if let Some(value) = want.value {
        // After a value type changed, the old type's constraints went with it.
        let none = Constraints::default();
        let had = if have.value == want.value {
            &have.constraints
        } else {
            &none
        };
        steps.extend(guard_step(label, had, &want.constraints));
        constraint_steps(
            had,
            &want.constraints,
            &format!("{declared_as} value {value}"),
            &format!("{label} value {value}"),
            steps,
        );
    }
}

fn changed_heads(current: &SchemaModel, desired: &SchemaModel, steps: &mut Vec<MigrationStep>) {
    let staying = || {
        desired
            .objects
            .iter()
            .filter_map(|(label, want)| Some((label, current.objects.get(label)?, want)))
    };
    let heads: Vec<Head<'_>> = staying()
        .map(|(label, have, want)| Head {
            label,
            declared_as: format!("{} {label}", want.kind),
            have: (have.is_abstract, have.sub.as_deref()),
            want: (want.is_abstract, want.sub.as_deref()),
        })
        .collect();
    head_steps(&heads, steps);
    for (label, have, want) in staying() {
        for (name, role) in &want.relates {
            match have.relates.get(name) {
                None => {
                    let statement = format!("define {label} {};", role.written(name));
                    steps.push(additive(statement, role.cardinality.min == 0));
                }
                Some(old) => changed_role(&format!("{label} relates {name}"), old, role, steps),
            }
        }
    }
}

/// An addition: safe when nothing stored can break it, for review otherwise.
const fn additive(statement: String, optional: bool) -> MigrationStep {
    if optional {
        MigrationStep::safe(statement)
    } else {
        MigrationStep::review(statement)
    }
}

/// Whether everything `old` allowed, `new` allows too.
const fn loosened(old: Cardinality, new: Cardinality) -> bool {
    let upper = match (old.max, new.max) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(old), Some(new)) => new >= old,
    };
    new.min <= old.min && upper
}

fn cardinality_step(target: &str, old: Cardinality, new: Cardinality) -> Option<MigrationStep> {
    (old != new).then(|| additive(format!("redefine {target} {new};"), loosened(old, new)))
}

fn changed_role(target: &str, old: &RoleModel, new: &RoleModel, steps: &mut Vec<MigrationStep>) {
    let specialised = match (old.specialises.as_deref(), new.specialises.as_deref()) {
        (None, Some(parent)) => Some(format!("define {target} as {parent};")),
        (Some(was), Some(parent)) if was != parent => {
            Some(format!("redefine {target} as {parent};"))
        }
        (Some(was), None) => Some(format!("undefine as {was} from {target};")),
        _ => None,
    };
    steps.extend(specialised.map(MigrationStep::review));
    steps.extend(toggled(
        old.is_abstract,
        new.is_abstract,
        MigrationStep::review(format!("define {target} @abstract;")),
        MigrationStep::safe(format!("undefine @abstract from {target};")),
    ));
    steps.extend(cardinality_step(target, old.cardinality, new.cardinality));
}

fn owned_and_played(current: &SchemaModel, desired: &SchemaModel, steps: &mut Vec<MigrationStep>) {
    let nothing = ObjectModel::bare(ObjectKind::Entity);
    for (label, want) in &desired.objects {
        let have = current.objects.get(label);
        let is_new = have.is_none();
        let have = have.unwrap_or(&nothing);
        for (attribute, owns) in &want.owns {
            match have.owns.get(attribute) {
                None => {
                    let optional = is_new || (!owns.key && owns.cardinality.min == 0);
                    let statement = format!("define {label} {};", owns.written(attribute));
                    steps.push(additive(statement, optional && (is_new || !owns.unique)));
                }
                Some(old) if old != owns => {
                    changed_owns(&format!("{label} owns {attribute}"), old, owns, steps);
                }
                Some(_) => {}
            }
        }
        for (relation, role) in want.plays.difference(&have.plays) {
            steps.push(MigrationStep::safe(format!(
                "define {label} plays {relation}:{role};"
            )));
        }
    }
}

fn changed_owns(target: &str, old: &OwnsModel, new: &OwnsModel, steps: &mut Vec<MigrationStep>) {
    match (old.key, new.key) {
        (false, true) => {
            // `@key` stands for `@unique @card(1..1)` and is refused beside either.
            if old.unique {
                steps.push(MigrationStep::safe(format!(
                    "undefine @unique from {target};"
                )));
            }
            steps.push(MigrationStep::safe(format!(
                "undefine @card from {target};"
            )));
            steps.push(MigrationStep::review(format!("define {target} @key;")));
        }
        (true, false) => {
            steps.push(MigrationStep::safe(format!("undefine @key from {target};")));
            steps.push(MigrationStep::safe(format!(
                "define {target}{};",
                new.identity_written()
            )));
        }
        (true, true) => {}
        (false, false) => {
            steps.extend(toggled(
                old.unique,
                new.unique,
                MigrationStep::review(format!("define {target} @unique;")),
                MigrationStep::safe(format!("undefine @unique from {target};")),
            ));
            steps.extend(cardinality_step(target, old.cardinality, new.cardinality));
        }
    }
    constraint_steps(&old.constraints, &new.constraints, target, target, steps);
}

/// What the types that stay no longer declare: played roles first, since a role cannot go
/// while it is played, then ownerships, then roles.
/// The steps for the functions: see step 7 of the module's order.
fn functions(current: &SchemaModel, desired: &SchemaModel, steps: &mut Vec<MigrationStep>) {
    let added: Vec<&str> = desired
        .functions
        .iter()
        .filter(|(name, _)| !current.functions.contains_key(*name))
        .map(|(_, written)| written.as_str())
        .collect();
    if !added.is_empty() {
        steps.push(MigrationStep::safe(format!(
            "define\n  {}",
            added.join("\n  ")
        )));
    }
    for (name, written) in &desired.functions {
        if current
            .functions
            .get(name)
            .is_some_and(|have| have != written)
        {
            steps.push(MigrationStep::review(format!("redefine {written}")));
        }
    }
    let gone = current
        .functions
        .iter()
        .filter(|(name, _)| !desired.functions.contains_key(*name))
        .map(|(name, written)| (name.as_str(), written.as_str()))
        .collect();
    for name in callers_first(gone) {
        steps.push(MigrationStep::review(format!("undefine fun {name};")));
    }
}

/// The names of `functions`, each a name and its text, a function before every one it
/// calls: TypeDB refuses to undefine a function another still calls.
fn callers_first<'a>(mut functions: Vec<(&'a str, &'a str)>) -> Vec<&'a str> {
    let mut ordered = Vec::with_capacity(functions.len());
    while !functions.is_empty() {
        let called = |name: &str| {
            let call = format!("{name}(");
            functions
                .iter()
                .any(|(other, written)| *other != name && written.contains(&call))
        };
        let (ready, waiting): (Vec<_>, Vec<_>) = functions
            .iter()
            .copied()
            .partition(|(name, _)| !called(name));
        if ready.is_empty() {
            // Functions that call each other: written as they stand, for the server to say.
            ordered.extend(waiting.iter().map(|(name, _)| *name));
            break;
        }
        ordered.extend(ready.iter().map(|(name, _)| *name));
        functions = waiting;
    }
    ordered
}

fn removed_capabilities(
    current: &SchemaModel,
    desired: &SchemaModel,
    steps: &mut Vec<MigrationStep>,
) {
    let staying = || {
        current
            .objects
            .iter()
            .filter_map(|(label, have)| Some((label, have, desired.objects.get(label)?)))
    };
    for (label, have, want) in staying() {
        for (relation, role) in have.plays.difference(&want.plays) {
            steps.push(MigrationStep::review(format!(
                "undefine plays {relation}:{role} from {label};"
            )));
        }
    }
    for (label, have, want) in staying() {
        for attribute in have.owns.keys().filter(|a| !want.owns.contains_key(*a)) {
            steps.push(MigrationStep::destructive(format!(
                "undefine owns {attribute} from {label};"
            )));
        }
    }
    for (label, have, want) in staying() {
        for role in have
            .relates
            .keys()
            .filter(|r| !want.relates.contains_key(*r))
        {
            steps.push(MigrationStep::destructive(format!(
                "undefine relates {role} from {label};"
            )));
        }
    }
}

fn removed_types(current: &SchemaModel, desired: &SchemaModel, steps: &mut Vec<MigrationStep>) {
    let objects: Vec<&str> = current
        .objects
        .keys()
        .filter(|label| !desired.objects.contains_key(*label))
        .map(String::as_str)
        .collect();
    for label in &objects {
        for (relation, role) in &current.objects[*label].plays {
            steps.push(MigrationStep::review(format!(
                "undefine plays {relation}:{role} from {label};"
            )));
        }
    }
    let parent = |label: &str| current.objects.get(label)?.sub.as_deref();
    for label in supertypes_first(objects, parent).into_iter().rev() {
        steps.push(MigrationStep::destructive(format!("undefine {label};")));
    }
    let attributes = current
        .attributes
        .keys()
        .filter(|label| !desired.attributes.contains_key(*label))
        .map(String::as_str)
        .collect();
    let parent = |label: &str| current.attributes.get(label)?.sub.as_deref();
    for label in supertypes_first(attributes, parent).into_iter().rev() {
        steps.push(MigrationStep::destructive(format!("undefine {label};")));
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::typeql::SealedField;
    use fundamental_db::migration::SafetyTier::{self, Destructive, Review, Safe};

    use super::*;

    /// The steps for a migration: a resealing is refused.
    fn diff(
        current: &SchemaModel,
        desired: &SchemaModel,
        declared: &Declarations,
    ) -> Result<Vec<MigrationStep>, TypeqlMigrationError> {
        super::diff(current, desired, declared, Resealing::Refused)
    }

    const BASE: &str = "define
        attribute pid, value string;
        attribute nick, value string;
        attribute age, value integer;
        entity person, owns pid @key, owns nick @card(0..1), plays employment:employee;
        relation employment, relates employee @card(1..1), relates employer @card(0..);";

    fn model(text: &str) -> SchemaModel {
        SchemaModel::parse(text).expect("the schema text parses")
    }

    /// The steps from `current` to `desired`, each as its statement and tier, every statement
    /// one the TypeQL parser accepts.
    fn steps_with(
        current: &str,
        desired: &str,
        declared: &Declarations,
    ) -> Vec<(String, SafetyTier)> {
        let steps = diff(&model(current), &model(desired), declared).expect("a diff");
        steps
            .iter()
            .map(|step| {
                typeql::parse_query(step.statement())
                    .unwrap_or_else(|error| panic!("`{step}` is not TypeQL: {error}"));
                (step.statement().to_owned(), step.safety())
            })
            .collect()
    }

    fn steps(current: &str, desired: &str) -> Vec<(String, SafetyTier)> {
        steps_with(current, desired, &Declarations::default())
    }

    /// `BASE` with `old` replaced by `new`.
    fn base_with(old: &str, new: &str) -> String {
        assert!(BASE.contains(old), "{old}");
        BASE.replace(old, new)
    }

    fn expect(found: &[(String, SafetyTier)], expected: &[(&str, SafetyTier)]) {
        let found: Vec<(&str, SafetyTier)> = found
            .iter()
            .map(|(text, tier)| (text.as_str(), *tier))
            .collect();
        assert_eq!(found, expected);
    }

    fn refused(current: &str, desired: &str) -> String {
        match diff(&model(current), &model(desired), &Declarations::default()) {
            Err(TypeqlMigrationError::Refused { report }) => report,
            other => panic!("not refused: {other:?}"),
        }
    }

    #[test]
    fn the_same_schema_needs_no_step() {
        assert!(steps(BASE, BASE).is_empty());
    }

    #[test]
    fn a_fresh_schema_declares_supertypes_then_types_then_what_names_another_type() {
        let desired = "define
            attribute page-id, sub id;
            attribute id @abstract, value string;
            attribute since @independent, value datetime @range(2000-01-01T00:00:00..);
            entity student, sub person, owns since @card(0..1);
            entity person @abstract, owns page-id @key, plays fathership:father;
            relation fathership, sub parentship, relates father as parent @card(0..1);
            relation parentship @abstract, relates parent @abstract @card(0..2), relates child @card(1..1), plays parentship:child;";
        expect(
            &steps("", desired),
            &[
                ("define attribute id @abstract, value string;", Safe),
                (
                    "define attribute since @independent, value datetime @range(2000-01-01T00:00:00.000000000..);",
                    Safe,
                ),
                ("define attribute page-id, sub id;", Safe),
                (
                    "define relation parentship @abstract, relates child @card(1..1), relates parent @abstract @card(0..2);",
                    Safe,
                ),
                ("define entity person @abstract;", Safe),
                (
                    "define relation fathership, sub parentship, relates father as parent @card(0..1);",
                    Safe,
                ),
                ("define entity student, sub person;", Safe),
                ("define parentship plays parentship:child;", Safe),
                ("define person owns page-id @key;", Safe),
                ("define person plays fathership:father;", Safe),
                ("define student owns since @card(0..1);", Safe),
            ],
        );
    }

    #[test]
    fn an_optional_ownership_is_safe_and_a_required_one_is_for_review() {
        let optional = base_with(
            "owns nick @card(0..1)",
            "owns nick @card(0..1), owns age @card(0..1)",
        );
        expect(
            &steps(BASE, &optional),
            &[("define person owns age @card(0..1);", Safe)],
        );
        let required = base_with(
            "owns nick @card(0..1)",
            "owns nick @card(0..1), owns age @card(1..1)",
        );
        expect(
            &steps(BASE, &required),
            &[("define person owns age @card(1..1);", Review)],
        );
    }

    #[test]
    fn a_loosened_cardinality_is_safe_and_a_tightened_one_is_for_review() {
        let loosened = base_with("owns nick @card(0..1)", "owns nick @card(0..)");
        expect(
            &steps(BASE, &loosened),
            &[("redefine person owns nick @card(0..);", Safe)],
        );
        expect(
            &steps(&loosened, BASE),
            &[("redefine person owns nick @card(0..1);", Review)],
        );
        let required = base_with("owns nick @card(0..1)", "owns nick @card(1..1)");
        expect(
            &steps(BASE, &required),
            &[("redefine person owns nick @card(1..1);", Review)],
        );
    }

    #[test]
    fn a_key_replaces_the_cardinality_and_the_unique_it_stands_for() {
        let unique = base_with("owns nick @card(0..1)", "owns nick @unique @card(0..1)");
        let key = base_with("owns nick @card(0..1)", "owns nick @key");
        expect(
            &steps(&unique, &key),
            &[
                ("undefine @unique from person owns nick;", Safe),
                ("undefine @card from person owns nick;", Safe),
                ("define person owns nick @key;", Review),
            ],
        );
        expect(
            &steps(&key, &unique),
            &[
                ("undefine @key from person owns nick;", Safe),
                ("define person owns nick @unique @card(0..1);", Safe),
            ],
        );
    }

    #[test]
    fn unique_is_defined_for_review_and_undefined_safely() {
        let unique = base_with("owns nick @card(0..1)", "owns nick @unique @card(0..1)");
        expect(
            &steps(BASE, &unique),
            &[("define person owns nick @unique;", Review)],
        );
        expect(
            &steps(&unique, BASE),
            &[("undefine @unique from person owns nick;", Safe)],
        );
    }

    #[test]
    fn a_value_constraint_of_an_attribute_type_is_defined_redefined_and_undefined() {
        let one = base_with(
            "attribute nick, value string;",
            r#"attribute nick, value string @regex("^a\d$");"#,
        );
        let other = base_with(
            "attribute nick, value string;",
            r#"attribute nick, value string @regex("^b$") @values("b");"#,
        );
        expect(
            &steps(BASE, &one),
            &[(
                r#"define attribute nick value string @regex("^a\d$");"#,
                Review,
            )],
        );
        expect(
            &steps(&one, &other),
            &[
                (
                    r#"redefine attribute nick value string @regex("^b$");"#,
                    Review,
                ),
                (
                    r#"define attribute nick value string @values("b");"#,
                    Review,
                ),
            ],
        );
        expect(
            &steps(&other, BASE),
            &[
                ("undefine @regex from nick value string;", Safe),
                ("undefine @values from nick value string;", Safe),
            ],
        );
    }

    #[test]
    fn a_value_constraint_of_an_ownership_is_defined_redefined_and_undefined() {
        let owned = "owns nick @card(0..1)";
        let one = base_with(
            owned,
            "owns nick @card(0..1), owns age @card(0..1) @range(0..150)",
        );
        let other = base_with(
            owned,
            "owns nick @card(0..1), owns age @card(0..1) @range(0..120)",
        );
        let none = base_with(owned, "owns nick @card(0..1), owns age @card(0..1)");
        expect(
            &steps(&none, &one),
            &[("define person owns age @range(0..150);", Review)],
        );
        expect(
            &steps(&one, &other),
            &[("redefine person owns age @range(0..120);", Review)],
        );
        expect(
            &steps(&one, &none),
            &[("undefine @range from person owns age;", Safe)],
        );
    }

    #[test]
    fn independent_and_abstract_are_defined_and_undefined() {
        let marked = base_with(
            "attribute nick, value string;",
            "attribute nick @abstract @independent, value string;",
        );
        expect(
            &steps(BASE, &marked),
            &[
                ("define attribute nick @abstract;", Review),
                ("define attribute nick @independent;", Safe),
            ],
        );
        expect(
            &steps(&marked, BASE),
            &[
                ("undefine @abstract from nick;", Safe),
                ("undefine @independent from nick;", Review),
            ],
        );
        let abstracted = base_with("entity person,", "entity person @abstract,");
        expect(
            &steps(BASE, &abstracted),
            &[("define entity person @abstract;", Review)],
        );
        expect(
            &steps(&abstracted, BASE),
            &[("undefine @abstract from person;", Safe)],
        );
    }

    #[test]
    fn a_value_type_is_redefined_for_review() {
        let text = base_with(
            "attribute age, value integer;",
            "attribute age, value double;",
        );
        expect(
            &steps(BASE, &text),
            &[("redefine attribute age value double;", Review)],
        );
    }

    #[test]
    fn a_supertype_is_defined_redefined_and_undefined() {
        let with = |sub: &str| format!("{BASE} entity party; entity being; entity student{sub};");
        expect(
            &steps(&with(""), &with(", sub party")),
            &[("define entity student sub party;", Review)],
        );
        expect(
            &steps(&with(", sub party"), &with(", sub being")),
            &[("redefine entity student sub being;", Review)],
        );
        expect(
            &steps(&with(", sub party"), &with("")),
            &[("undefine sub party from student;", Review)],
        );
    }

    #[test]
    fn abstract_is_taken_before_supertypes_change_and_given_after() {
        let concrete = "define entity party @abstract; entity being; entity person, sub party; \
                        entity student @abstract, sub party;";
        let abstracted = "define entity party @abstract; entity being; entity person @abstract, \
                          sub party; entity student, sub being;";
        expect(
            &steps(concrete, abstracted),
            &[
                ("undefine @abstract from student;", Safe),
                ("redefine entity student sub being;", Review),
                ("define entity person @abstract;", Review),
            ],
        );
        let both = "define entity party; entity person, sub party;";
        let both_abstract = "define entity party @abstract; entity person @abstract, sub party;";
        expect(
            &steps(both, both_abstract),
            &[
                ("define entity party @abstract;", Review),
                ("define entity person @abstract;", Review),
            ],
        );
        expect(
            &steps(both_abstract, both),
            &[
                ("undefine @abstract from person;", Safe),
                ("undefine @abstract from party;", Safe),
            ],
        );
    }

    #[test]
    fn a_role_is_added_changed_and_specialised() {
        let managed = base_with(
            "relates employer @card(0..)",
            "relates employer @card(0..), relates manager @card(0..1)",
        );
        expect(
            &steps(BASE, &managed),
            &[("define employment relates manager @card(0..1);", Safe)],
        );
        let tightened = base_with(
            "relates employer @card(0..)",
            "relates employer @abstract @card(1..2)",
        );
        expect(
            &steps(BASE, &tightened),
            &[
                ("define employment relates employer @abstract;", Review),
                ("redefine employment relates employer @card(1..2);", Review),
            ],
        );
        let family = |role: &str| {
            format!(
                "define relation parentship, relates parent @card(0..2), relates guardian @card(0..2);
                 relation fathership, sub parentship, relates {role} @card(0..1);"
            )
        };
        expect(
            &steps(&family("father"), &family("father as parent")),
            &[("define fathership relates father as parent;", Review)],
        );
        expect(
            &steps(&family("father as parent"), &family("father as guardian")),
            &[("redefine fathership relates father as guardian;", Review)],
        );
        expect(
            &steps(&family("father as parent"), &family("father")),
            &[("undefine as parent from fathership relates father;", Review)],
        );
    }

    #[test]
    fn a_played_role_is_added_safely_and_removed_for_review() {
        let playing = base_with(
            "plays employment:employee",
            "plays employment:employee, plays employment:employer",
        );
        expect(
            &steps(BASE, &playing),
            &[("define person plays employment:employer;", Safe)],
        );
        expect(
            &steps(&playing, BASE),
            &[("undefine plays employment:employer from person;", Review)],
        );
    }

    #[test]
    fn a_type_that_is_gone_and_not_retired_is_refused_by_its_label() {
        let without = base_with("attribute age, value integer;", "");
        let report = refused(BASE, &without);
        assert!(
            report.contains("\n  age: the type is gone; retire it"),
            "{report}"
        );
        let error =
            diff(&model(BASE), &model(&without), &Declarations::default()).expect_err("refused");
        assert_eq!(
            fundamental_core::Error::error_code(&error),
            "TYPEQL_MIG_004"
        );
    }

    #[test]
    fn an_ownership_or_a_role_that_is_gone_and_not_retired_is_refused() {
        let report = refused(BASE, &base_with(", owns nick @card(0..1)", ""));
        assert!(report.contains("person: `owns nick` is gone"), "{report}");
        let report = refused(BASE, &base_with(", relates employer @card(0..)", ""));
        assert!(
            report.contains("employment: the role `employer` is gone"),
            "{report}"
        );
    }

    #[test]
    fn a_label_that_changes_kind_is_refused() {
        let report = refused(
            BASE,
            &base_with("attribute age, value integer;", "entity age;"),
        );
        assert!(
            report.contains("age: it was an attribute type and is now an entity type"),
            "{report}"
        );
    }

    #[test]
    fn a_retired_ownership_and_role_are_dropped_after_what_plays_the_role() {
        let desired = "define
            attribute pid, value string;
            attribute nick, value string;
            attribute age, value integer;
            entity person, owns pid @key;
            relation employment, relates employer @card(0..);";
        let mut declared = Declarations::default();
        declared
            .retired_owns
            .insert(("person".to_owned(), "nick".to_owned()));
        declared
            .retired_roles
            .insert(("employment".to_owned(), "employee".to_owned()));
        expect(
            &steps_with(BASE, desired, &declared),
            &[
                ("undefine plays employment:employee from person;", Review),
                ("undefine owns nick from person;", Destructive),
                ("undefine relates employee from employment;", Destructive),
            ],
        );
    }

    #[test]
    fn retired_types_go_players_first_then_subtypes_then_attribute_types() {
        let current = format!(
            "{BASE} attribute id @abstract, value string; attribute badge, sub id;
             entity student, sub person, owns badge @card(0..1);
             relation internship, sub employment;"
        );
        let desired = "define attribute nick, value string;";
        let mut declared = Declarations::default();
        for label in [
            "pid",
            "age",
            "id",
            "badge",
            "person",
            "student",
            "employment",
            "internship",
        ] {
            declared.retired.insert(label.to_owned());
        }
        expect(
            &steps_with(&current, desired, &declared),
            &[
                ("undefine plays employment:employee from person;", Review),
                ("undefine student;", Destructive),
                ("undefine internship;", Destructive),
                ("undefine person;", Destructive),
                ("undefine employment;", Destructive),
                ("undefine badge;", Destructive),
                ("undefine pid;", Destructive),
                ("undefine id;", Destructive),
                ("undefine age;", Destructive),
            ],
        );
    }

    #[test]
    fn a_renamed_type_is_relabelled_and_then_diffed_under_its_new_label() {
        let desired = "define
            attribute ident, value string;
            attribute nick, value string;
            attribute age, value integer;
            entity human, owns ident @key, owns nick @card(0..), plays job:employee;
            relation job, relates employee @card(1..1), relates employer @card(0..);";
        let mut declared = Declarations::default();
        for (old, new) in [("person", "human"), ("pid", "ident"), ("employment", "job")] {
            declared.renamed.push((old.to_owned(), new.to_owned()));
        }
        expect(
            &steps_with(BASE, desired, &declared),
            &[
                ("redefine entity person label human;", Review),
                ("redefine attribute pid label ident;", Review),
                ("redefine relation employment label job;", Review),
                ("redefine human owns nick @card(0..);", Safe),
            ],
        );
        assert!(steps_with(desired, desired, &declared).is_empty());
    }

    #[test]
    fn a_renamed_role_is_relabelled_for_who_plays_and_specialises_it() {
        let current = format!(
            "{BASE} relation internship, sub employment, relates intern as employee @card(1..1);"
        );
        let desired = current.replace("employee", "worker");
        let mut declared = Declarations::default();
        declared.renamed_roles.push((
            "employment".to_owned(),
            "employee".to_owned(),
            "worker".to_owned(),
        ));
        expect(
            &steps_with(&current, &desired, &declared),
            &[("redefine employment:employee label worker;", Review)],
        );
    }

    #[test]
    fn a_rename_whose_old_label_is_gone_already_does_nothing() {
        let mut declared = Declarations::default();
        declared
            .renamed
            .push(("human".to_owned(), "person".to_owned()));
        assert!(steps_with(BASE, BASE, &declared).is_empty());
    }

    const PEOPLE: &str = "fun people() -> { person }: match $p isa person; return { $p };";
    const NICKS: &str =
        "fun nicks() -> { nick }: match let $p in people(); $p has nick $n; return { $n };";

    /// `BASE` and `functions`, each a `fun` definition.
    fn base_and(functions: &[&str]) -> String {
        format!("{BASE} {}", functions.join(" "))
    }

    #[test]
    fn new_functions_are_defined_together_after_the_types_they_name() {
        let found = steps("", &base_and(&[PEOPLE, NICKS]));
        let (last, before) = found.split_last().expect("steps");
        assert_eq!(
            *last,
            (format!("define\n  {NICKS}\n  {PEOPLE}"), Safe),
            "one statement, so one function may call another whatever their order"
        );
        assert!(
            before
                .iter()
                .all(|(statement, _)| !statement.contains("fun "))
        );
    }

    #[test]
    fn a_function_whose_text_changed_is_redefined_for_review() {
        let changed =
            "fun people() -> { person }: match $p isa person, has nick $n; return { $p };";
        let redefined = format!("redefine {changed}");
        expect(
            &steps(&base_and(&[PEOPLE]), &base_and(&[changed])),
            &[(redefined.as_str(), Review)],
        );
        assert!(steps(&base_and(&[PEOPLE]), &base_and(&[PEOPLE])).is_empty());
    }

    #[test]
    fn a_function_that_is_gone_and_not_retired_is_refused_by_its_name() {
        let report = refused(&base_and(&[PEOPLE]), BASE);
        assert!(
            report.contains("\n  people: the function is gone; retire it with"),
            "{report}"
        );
    }

    #[test]
    fn retired_functions_are_undefined_callers_first_and_before_the_types_go() {
        let mut declared = Declarations::default();
        for name in ["people", "nicks"] {
            declared.retired_functions.insert(name.to_owned());
        }
        declared.retired.insert("age".to_owned());
        let without_age = base_with("attribute age, value integer;", "");
        expect(
            &steps_with(&base_and(&[PEOPLE, NICKS]), &without_age, &declared),
            &[
                ("undefine fun nicks;", Review),
                ("undefine fun people;", Review),
                ("undefine age;", Destructive),
            ],
        );
    }

    #[test]
    fn a_regex_stored_with_its_backslashes_doubled_is_redefined_as_the_models_write_it() {
        // What a schema generated before backslashes were written once holds: the server
        // reads `\\d` as a backslash and a `d`.
        let doubled = base_with(
            "attribute nick, value string;",
            r#"attribute nick, value string @regex("^\\d+$");"#,
        );
        let meant = base_with(
            "attribute nick, value string;",
            r#"attribute nick, value string @regex("^\d+$");"#,
        );
        expect(
            &steps(&doubled, &meant),
            &[(
                r#"redefine attribute nick value string @regex("^\d+$");"#,
                Review,
            )],
        );
        assert!(steps(&meant, &meant).is_empty());
    }

    /// `nick`, declared as the attribute type of an encrypted field.
    fn sealed_nick() -> String {
        let marker = SealedField::MARKER;
        format!("attribute nick, value string {marker};")
    }

    /// The report of the refusal to turn `current` into `desired`, when it is a resealing.
    fn resealed(current: &str, desired: &str) -> String {
        let refused = diff(&model(current), &model(desired), &Declarations::default());
        let refused = refused.expect_err("refused");
        assert_eq!(
            fundamental_core::Error::error_code(&refused),
            "TYPEQL_MIG_012"
        );
        match refused {
            TypeqlMigrationError::Resealed { report } => report,
            other => panic!("not refused as a resealing: {other:?}"),
        }
    }

    #[test]
    fn a_stored_field_that_became_encrypted_is_refused_by_its_label() {
        let sealed = base_with("attribute nick, value string;", &sealed_nick());
        let report = resealed(BASE, &sealed);
        assert!(
            report.contains("\n  nick: the field became encrypted, and what is stored"),
            "{report}"
        );
    }

    #[test]
    fn a_stored_field_that_is_no_longer_encrypted_is_refused_by_its_label() {
        let sealed = base_with("attribute nick, value string;", &sealed_nick());
        let report = resealed(&sealed, BASE);
        assert!(
            report.contains("\n  nick: the field is no longer encrypted, and what is stored"),
            "{report}"
        );
    }

    #[test]
    fn a_renamed_field_that_is_no_longer_encrypted_is_refused_under_its_new_label() {
        let sealed = base_with("attribute nick, value string;", &sealed_nick());
        let renamed = BASE.replace("nick", "alias");
        let mut declared = Declarations::default();
        declared
            .renamed
            .push(("nick".to_owned(), "alias".to_owned()));
        let refused = diff(&model(&sealed), &model(&renamed), &declared).expect_err("refused");
        assert!(
            matches!(
                &refused,
                TypeqlMigrationError::Resealed { report }
                    if report.contains("\n  alias: the field is no longer encrypted")
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn a_new_encrypted_field_is_defined_with_its_marker_and_one_that_stays_changes_nothing() {
        let without =
            base_with("attribute nick, value string;", "").replace(", owns nick @card(0..1)", "");
        let sealed = base_with("attribute nick, value string;", &sealed_nick());
        let define = format!("define {}", sealed_nick());
        expect(
            &steps(&without, &sealed),
            &[
                (define.as_str(), Safe),
                ("define person owns nick @card(0..1);", Safe),
            ],
        );
        assert!(steps(&sealed, &sealed).is_empty());
    }

    #[test]
    fn drift_reports_a_marker_that_is_missing_or_left_over_for_review() {
        let sealed = base_with("attribute nick, value string;", &sealed_nick());
        let drifted = |current: &str, desired: &str| {
            let declared = Declarations::default();
            super::diff(
                &model(current),
                &model(desired),
                &declared,
                Resealing::Reported,
            )
            .expect("reported")
            .iter()
            .map(|step| (step.statement().to_owned(), step.safety()))
            .collect::<Vec<_>>()
        };
        let give = format!("define {}", sealed_nick().replace("nick,", "nick"));
        expect(&drifted(BASE, &sealed), &[(give.as_str(), Review)]);
        expect(
            &drifted(&sealed, BASE),
            &[("undefine @regex from nick value string;", Review)],
        );
    }

    /// `BASE` with `nick` under `marker`: the attribute type of a field in transition, or of
    /// an encrypted one.
    fn marked_nick(marker: fundamental_core::model::typeql::ValueConstraint) -> String {
        base_with(
            "attribute nick, value string;",
            &format!("attribute nick, value string {marker};"),
        )
    }

    #[test]
    fn a_stored_field_is_encrypted_in_place_through_a_transition_the_server_checks() {
        let sealing = marked_nick(SealedField::SEALING);
        let sealed = marked_nick(SealedField::MARKER);
        expect(
            &steps(BASE, &sealing),
            &[(
                r#"define attribute nick value string @regex("^|fundamental-sealing");"#,
                Review,
            )],
        );
        let marker = SealedField::MARKER;
        let mark = format!("redefine attribute nick value string {marker};");
        expect(&steps(&sealing, &sealed), &[(mark.as_str(), Review)]);
    }

    #[test]
    fn a_stored_field_is_decrypted_in_place_through_a_transition_its_migration_checks() {
        let sealed = marked_nick(SealedField::MARKER);
        let unsealing = marked_nick(SealedField::UNSEALING);
        expect(
            &steps(&sealed, &unsealing),
            &[(
                r#"redefine attribute nick value string @regex("^|fundamental-unsealing");"#,
                Review,
            )],
        );
        let guard = EnvelopeGuard::of("nick").to_string();
        expect(
            &steps(&unsealing, BASE),
            &[
                (guard.as_str(), Review),
                ("undefine @regex from nick value string;", Review),
            ],
        );
    }

    #[test]
    fn a_transition_may_turn_back_and_is_guarded_whichever_way_it_ends_in_plain_values() {
        let sealing = marked_nick(SealedField::SEALING);
        let unsealing = marked_nick(SealedField::UNSEALING);
        expect(
            &steps(&sealing, &unsealing),
            &[(
                r#"redefine attribute nick value string @regex("^|fundamental-unsealing");"#,
                Review,
            )],
        );
        let guard = EnvelopeGuard::of("nick").to_string();
        expect(
            &steps(&sealing, BASE),
            &[
                (guard.as_str(), Review),
                ("undefine @regex from nick value string;", Review),
            ],
        );
        // A plain field with a pattern of its own is guarded too: an envelope may match it.
        let constrained = base_with(
            "attribute nick, value string;",
            r#"attribute nick, value string @regex("^.+$");"#,
        );
        expect(
            &steps(&unsealing, &constrained),
            &[
                (guard.as_str(), Review),
                (
                    r#"redefine attribute nick value string @regex("^.+$");"#,
                    Review,
                ),
            ],
        );
    }

    #[test]
    fn a_plain_field_that_gains_or_loses_a_pattern_of_its_own_is_not_guarded() {
        let constrained = base_with(
            "attribute nick, value string;",
            r#"attribute nick, value string @regex("^.+$");"#,
        );
        expect(
            &steps(&constrained, BASE),
            &[("undefine @regex from nick value string;", Safe)],
        );
    }
}
