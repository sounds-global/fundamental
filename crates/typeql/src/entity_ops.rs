//! The queries an entity is stored and read with, and the operations built on them.
//!
//! Every operation runs inside a transaction it is handed, so the repository, the pool's
//! auto-transactions and the `fundamental_db` transaction traits all share one implementation.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use fundamental_core::model::TypeqlEntity;
use fundamental_core::model::typeql::{OwnedField, OwnedValues, Value, check_label};

use crate::deleted::Deleted;
use crate::role_stubs::role_stubs;
use crate::sealer::Sealer;
use crate::{Concept, Query, Row, TypeqlError, TypeqlResult, TypeqlTransaction};

/// The variable an entity's key is bound to.
const ID: &str = "id";

/// The variable the moment of a soft delete is bound to.
const AT: &str = "at";

/// `label`, once it is known to be one TypeQL can name: it is about to be written into text.
fn checked<E: TypeqlEntity>(label: &'static str) -> TypeqlResult<&'static str> {
    check_label(label).map_err(|refusal| TypeqlError::InvalidModel {
        entity: E::TYPE.label,
        reason: format!("`{label}` cannot be a label: {refusal}"),
    })?;
    Ok(label)
}

/// The label of `E`'s entity type.
fn type_label<E: TypeqlEntity>() -> TypeqlResult<&'static str> {
    checked::<E>(E::TYPE.label)
}

/// The label of the attribute type `E` is keyed by.
fn key_label<E: TypeqlEntity>() -> TypeqlResult<&'static str> {
    // A subtype is keyed by the attribute its supertype owns.
    let key = E::TYPE
        .key_in(E::ANCESTORS)
        .ok_or_else(|| TypeqlError::InvalidModel {
            entity: E::TYPE.label,
            reason: "it owns no `@key` attribute".to_owned(),
        })?;
    checked::<E>(key)
}

/// The label of the attribute type that marks an `E` as deleted.
fn marker<E: TypeqlEntity>() -> TypeqlResult<&'static str> {
    let marker = E::SOFT_DELETE
        .marker()
        .ok_or(TypeqlError::NotSoftDeletable {
            entity: E::TYPE.label,
        })?;
    checked::<E>(marker)
}

/// What follows a pattern of `$e` to keep the `E`s a read of `deleted` is about.
fn seen<E: TypeqlEntity>(deleted: Deleted) -> TypeqlResult<String> {
    deleted.suffix("e", &E::SOFT_DELETE, E::TYPE.label)
}

/// The pattern matching the one `E` whose key is bound to `$id`, if a read of `deleted` sees
/// it.
fn by_key<E: TypeqlEntity>(deleted: Deleted) -> TypeqlResult<String> {
    Ok(format!(
        "$e isa! {}, has {} == ${ID};{}",
        type_label::<E>()?,
        key_label::<E>()?,
        seen::<E>(deleted)?
    ))
}

/// Every `(label, value)` `entity` owns, in field order, then the ciphertext `sealer` makes of
/// each of its encrypted fields.
fn owned_by<E: TypeqlEntity>(
    entity: &E,
    sealer: &Sealer,
) -> TypeqlResult<Vec<(&'static str, Value)>> {
    let mut owned = Vec::new();
    entity.each_owned(&mut |label, value| owned.push((label, value)));
    sealer.seal_into(E::TYPE.label, &mut owned, |visit| entity.each_sealed(visit))?;
    Ok(owned)
}

/// `has <label> == $v<n>` for each of `owned`, and `query` with each value bound.
fn having<E: TypeqlEntity>(
    owned: Vec<(&'static str, Value)>,
    mut query: impl FnMut(String) -> Query,
) -> TypeqlResult<Query> {
    let mut clauses = Vec::with_capacity(owned.len());
    for (index, (label, _)) in owned.iter().enumerate() {
        clauses.push(format!("has {} == $v{index}", checked::<E>(label)?));
    }
    let mut query = query(clauses.join(", "));
    for (index, (_, value)) in owned.into_iter().enumerate() {
        query = query.bind(format!("v{index}"), value);
    }
    Ok(query)
}

/// The `define` declaring `E`'s attribute types and their supertypes, each once, then the
/// roles it plays, as [`role_stubs`] declares them, then its entity type.
pub(crate) fn define_query<E: TypeqlEntity>() -> TypeqlResult<Query> {
    type_label::<E>()?;
    let mut statements: Vec<String> = Vec::with_capacity(E::ATTRIBUTES.len() + 1);
    let above = E::ATTRIBUTE_ANCESTORS.iter().flat_map(|above| above.iter());
    for attribute in E::ATTRIBUTES.iter().chain(above) {
        checked::<E>(attribute.label)?;
        let statement = attribute.to_string();
        if !statements.contains(&statement) {
            statements.push(statement);
        }
    }
    for played in E::TYPE.plays {
        checked::<E>(played.relation)?;
        checked::<E>(played.role)?;
    }
    statements.extend(role_stubs(E::TYPE.plays, &[]));
    statements.push(E::TYPE.to_string());
    Ok(Query::vetted(format!("define\n{}", statements.join("\n"))))
}

/// The insert of `entity` with every value it owns, its encrypted fields sealed by `sealer`.
pub(crate) fn insert_query<E: TypeqlEntity>(entity: &E, sealer: &Sealer) -> TypeqlResult<Query> {
    let label = type_label::<E>()?;
    having::<E>(owned_by(entity, sealer)?, |has| {
        Query::vetted(format!("insert $e isa {label}, {has};"))
    })
}

/// The read of every attribute the `E` keyed `id` owns, one row each.
fn find_query<E: TypeqlEntity>(id: Value, deleted: Deleted) -> TypeqlResult<Query> {
    let by_key = by_key::<E>(deleted)?;
    Ok(Query::vetted(format!("match {by_key} $e has $a; select $a;")).bind(ID, id))
}

/// The count of the `E`s keyed `id`: one or none.
fn exists_query<E: TypeqlEntity>(id: Value, deleted: Deleted) -> TypeqlResult<Query> {
    let by_key = by_key::<E>(deleted)?;
    Ok(Query::vetted(format!("match {by_key} reduce $c = count;")).bind(ID, id))
}

/// The count of every `E`.
fn count_query<E: TypeqlEntity>(deleted: Deleted) -> TypeqlResult<Query> {
    Ok(Query::vetted(format!(
        "match $e isa! {};{} reduce $c = count;",
        type_label::<E>()?,
        seen::<E>(deleted)?
    )))
}

/// The read of every `E`'s attributes, one row each, beside its owner's key.
fn all_query<E: TypeqlEntity>(deleted: Deleted) -> TypeqlResult<Query> {
    Ok(Query::vetted(format!(
        "match $e isa! {}, has {} $k;{} $e has $a; select $k, $a;",
        type_label::<E>()?,
        key_label::<E>()?,
        seen::<E>(deleted)?
    )))
}

/// The delete of the `E` keyed `id`, deleted or not.
fn delete_query<E: TypeqlEntity>(id: Value) -> TypeqlResult<Query> {
    let by_key = by_key::<E>(Deleted::Included)?;
    Ok(Query::vetted(format!("match {by_key} delete $e;")).bind(ID, id))
}

/// The removal of everything the `E` keyed `id` owns but its key and the marker of its
/// deletion.
fn disown_query<E: TypeqlEntity>(id: Value) -> TypeqlResult<Query> {
    let kept_marker = match E::SOFT_DELETE.marker() {
        Some(marker) => format!(" not {{ $a isa {}; }};", checked::<E>(marker)?),
        None => String::new(),
    };
    Ok(Query::vetted(format!(
        "match {} $e has $a; not {{ $a isa {}; }};{kept_marker} delete has $a of $e;",
        by_key::<E>(Deleted::Included)?,
        key_label::<E>()?
    ))
    .bind(ID, id))
}

/// The marking of the `E` keyed `id` as deleted at `at`.
fn mark_query<E: TypeqlEntity>(id: Value, at: DateTime<Utc>) -> TypeqlResult<Query> {
    Ok(Query::vetted(format!(
        "match {} insert $e has {} == ${AT};",
        by_key::<E>(Deleted::Included)?,
        marker::<E>()?
    ))
    .bind(ID, id)
    .bind(AT, Value::DatetimeTz(at.fixed_offset())))
}

/// The removal of the marker from the `E` keyed `id`.
fn unmark_query<E: TypeqlEntity>(id: Value) -> TypeqlResult<Query> {
    Ok(Query::vetted(format!(
        "match {} $e has {} $d; delete has $d of $e;",
        by_key::<E>(Deleted::Included)?,
        marker::<E>()?
    ))
    .bind(ID, id))
}

/// The giving of `owned`, which holds no key, to the `E` keyed `id`.
fn own_query<E: TypeqlEntity>(id: Value, owned: Vec<(&'static str, Value)>) -> TypeqlResult<Query> {
    let by_key = by_key::<E>(Deleted::Included)?;
    Ok(having::<E>(owned, |has| {
        Query::vetted(format!("match {by_key} insert $e {has};"))
    })?
    .bind(ID, id))
}

/// The count a `reduce $c = count` answered.
pub(crate) fn count_of(rows: &[Row]) -> TypeqlResult<u64> {
    match rows.first().and_then(|row| row.get("c")) {
        Some(Concept::Value(Value::Integer(count))) => {
            u64::try_from(*count).map_err(|_| TypeqlError::UnexpectedAnswer {
                expected: "a count of zero or more",
            })
        }
        _ => Err(TypeqlError::UnexpectedAnswer {
            expected: "one row holding a count",
        }),
    }
}

/// The attribute `variable` holds in `row`, as the label and value a model takes.
pub(crate) fn attribute_of(row: &Row, variable: &str) -> TypeqlResult<(String, Value)> {
    match row.get(variable) {
        Some(Concept::Attribute { label, value }) => Ok((label.clone(), value.clone())),
        _ => Err(TypeqlError::UnexpectedAnswer {
            expected: "an attribute in every row",
        }),
    }
}

/// The `E` of the attributes read for one instance, its encrypted fields opened by `sealer`.
fn decoded<E: TypeqlEntity>(owned: Vec<(String, Value)>, sealer: &Sealer) -> TypeqlResult<E> {
    E::from_owned(&mut sealer.opening(OwnedValues::new(owned)))
        .map_err(|refusal| TypeqlError::decode(E::TYPE.label, refusal))
}

/// Stores `entity`.
pub(crate) async fn insert<E: TypeqlEntity>(
    tx: &TypeqlTransaction,
    entity: &E,
) -> TypeqlResult<()> {
    tx.query(&insert_query(entity, tx.sealer())?).await?;
    Ok(())
}

/// Reads the `E` keyed `id`, if one a read of `deleted` sees is stored.
pub(crate) async fn find<E>(
    tx: &TypeqlTransaction,
    id: &E::Id,
    deleted: Deleted,
) -> TypeqlResult<Option<E>>
where
    E: TypeqlEntity,
    E::Id: OwnedField,
{
    let rows = tx
        .query(&find_query::<E>(id.to_value(), deleted)?)
        .await?
        .into_rows();
    if rows.is_empty() {
        return Ok(None);
    }
    let owned = rows
        .iter()
        .map(|row| attribute_of(row, "a"))
        .collect::<TypeqlResult<Vec<_>>>()?;
    decoded(owned, tx.sealer()).map(Some)
}

/// Whether an `E` keyed `id` that a read of `deleted` sees is stored.
pub(crate) async fn exists<E>(
    tx: &TypeqlTransaction,
    id: &E::Id,
    deleted: Deleted,
) -> TypeqlResult<bool>
where
    E: TypeqlEntity,
    E::Id: OwnedField,
{
    let rows = tx
        .query(&exists_query::<E>(id.to_value(), deleted)?)
        .await?
        .into_rows();
    Ok(count_of(&rows)? > 0)
}

/// How many `E`s a read of `deleted` sees.
pub(crate) async fn count<E: TypeqlEntity>(
    tx: &TypeqlTransaction,
    deleted: Deleted,
) -> TypeqlResult<u64> {
    let rows = tx.query(&count_query::<E>(deleted)?).await?.into_rows();
    count_of(&rows)
}

/// Reads every `E` a read of `deleted` sees, in the order the engine first answers for each.
pub(crate) async fn all<E: TypeqlEntity>(
    tx: &TypeqlTransaction,
    deleted: Deleted,
) -> TypeqlResult<Vec<E>> {
    let rows = tx.query(&all_query::<E>(deleted)?).await?.into_rows();
    // A key is a boolean, an integer, a string or a date, so its `Debug` tells two keys apart.
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut instances: Vec<Vec<(String, Value)>> = Vec::new();
    for row in &rows {
        let (_, key) = attribute_of(row, "k")?;
        let at = *index.entry(format!("{key:?}")).or_insert_with(|| {
            instances.push(Vec::new());
            instances.len() - 1
        });
        instances[at].push(attribute_of(row, "a")?);
    }
    instances
        .into_iter()
        .map(|owned| decoded(owned, tx.sealer()))
        .collect()
}

/// Removes the `E` keyed `id`, deleted or not, and says whether one was stored.
pub(crate) async fn delete<E>(tx: &TypeqlTransaction, id: &E::Id) -> TypeqlResult<bool>
where
    E: TypeqlEntity,
    E::Id: OwnedField,
{
    if !exists::<E>(tx, id, Deleted::Included).await? {
        return Ok(false);
    }
    tx.query(&delete_query::<E>(id.to_value())?).await?;
    Ok(true)
}

/// Marks the `E` keyed `id` as deleted at `at`, and says whether this call deleted it: `false`
/// when none is stored, or it is deleted already.
pub(crate) async fn soft_delete<E>(
    tx: &TypeqlTransaction,
    id: &E::Id,
    at: DateTime<Utc>,
) -> TypeqlResult<bool>
where
    E: TypeqlEntity,
    E::Id: OwnedField,
{
    let mark = mark_query::<E>(id.to_value(), at)?;
    if !exists::<E>(tx, id, Deleted::Hidden).await? {
        return Ok(false);
    }
    tx.query(&mark).await?;
    Ok(true)
}

/// Takes the marker of its deletion from the `E` keyed `id`, and says whether one is stored,
/// deleted or not.
pub(crate) async fn restore<E>(tx: &TypeqlTransaction, id: &E::Id) -> TypeqlResult<bool>
where
    E: TypeqlEntity,
    E::Id: OwnedField,
{
    let unmark = unmark_query::<E>(id.to_value())?;
    if !exists::<E>(tx, id, Deleted::Included).await? {
        return Ok(false);
    }
    tx.query(&unmark).await?;
    Ok(true)
}

/// Replaces what the stored `E` of `entity`'s key owns with what `entity` owns.
///
/// Everything but the key is disowned and given again, in this one transaction: a required
/// value is counted when it commits, so the moment between the two queries breaks nothing. The
/// marker of a deletion is kept, and an entity a read of `deleted` does not see is not found.
pub(crate) async fn update<E>(
    tx: &TypeqlTransaction,
    entity: &E,
    deleted: Deleted,
) -> TypeqlResult<()>
where
    E: TypeqlEntity,
    E::Id: OwnedField,
{
    let id = entity.id();
    if !exists::<E>(tx, id, deleted).await? {
        return Err(TypeqlError::NotFound {
            entity: E::TYPE.label,
        });
    }
    let key = key_label::<E>()?;
    // Sealed before anything is disowned: a secret that cannot be sealed changes nothing.
    let mut owned = owned_by(entity, tx.sealer())?;
    owned.retain(|(label, _)| *label != key);
    tx.query(&disown_query::<E>(id.to_value())?).await?;
    if !owned.is_empty() {
        tx.query(&own_query::<E>(id.to_value(), owned)?).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use fundamental_core::Model;
    use fundamental_core::model::typeql::{
        AttributeType, Cardinality, DecodeRefusal, EntityType, Owns, ValueType,
    };
    use fundamental_core::model::{BoundTo, TypeqlDb};

    use super::*;

    /// A model written by hand, so these tests need no derive.
    #[derive(Debug, Clone, PartialEq)]
    struct Note {
        id: String,
        rank: Option<i64>,
        tags: BTreeSet<String>,
    }

    const fn attribute(label: &'static str, value: ValueType) -> AttributeType {
        AttributeType {
            label,
            sub: None,
            is_abstract: false,
            value,
            constraints: &[],
            independent: false,
        }
    }

    const fn owns(attribute: &'static str, cardinality: Cardinality, key: bool) -> Owns {
        Owns {
            attribute,
            cardinality,
            key,
            unique: key,
            constraints: &[],
        }
    }

    impl Model for Note {
        const TYPE_NAME: &'static str = "Note";
    }

    impl BoundTo<TypeqlDb> for Note {}

    impl TypeqlEntity for Note {
        type Id = String;

        fn id(&self) -> &String {
            &self.id
        }

        const TYPE: EntityType = EntityType {
            label: "note",
            sub: None,
            is_abstract: false,
            owns: &[
                owns("note-id", Cardinality::ONE, true),
                owns("note-rank", Cardinality::OPTIONAL, false),
                owns("tag", Cardinality::MANY, false),
            ],
            plays: &[],
        };

        const ATTRIBUTES: &'static [AttributeType] = &[
            attribute("note-id", ValueType::String),
            attribute("note-rank", ValueType::Integer),
            attribute("tag", ValueType::String),
            // A second field of one shared type lists it again.
            attribute("tag", ValueType::String),
        ];

        fn each_owned(&self, visit: &mut dyn FnMut(&'static str, Value)) {
            visit("note-id", Value::String(self.id.clone()));
            if let Some(rank) = self.rank {
                visit("note-rank", Value::Integer(rank));
            }
            for tag in &self.tags {
                visit("tag", Value::String(tag.clone()));
            }
        }

        fn from_owned(owned: &mut OwnedValues) -> Result<Self, DecodeRefusal> {
            Ok(Self {
                id: owned.one("note-id")?,
                rank: owned.optional("note-rank")?,
                tags: owned.set("tag")?,
            })
        }
    }

    fn note() -> Note {
        Note {
            id: "n\"1".to_owned(),
            rank: Some(2),
            tags: BTreeSet::from(["a".to_owned(), "b".to_owned()]),
        }
    }

    fn id() -> Value {
        Value::String("n\"1".to_owned())
    }

    #[test]
    fn a_define_declares_each_attribute_type_once_then_the_entity() {
        let query = define_query::<Note>().expect("definable");
        assert_eq!(
            query.body(),
            "define\n\
             attribute note-id, value string;\n\
             attribute note-rank, value integer;\n\
             attribute tag, value string;\n\
             entity note, owns note-id @key, owns note-rank @card(0..1), owns tag @card(0..);"
        );
        assert!(query.bindings().is_empty());
    }

    #[test]
    fn an_insert_binds_every_owned_value_and_writes_none() {
        let query = insert_query(&note(), &Sealer::default()).expect("insertable");
        assert_eq!(
            query.body(),
            "insert $e isa note, has note-id == $v0, has note-rank == $v1, \
             has tag == $v2, has tag == $v3;"
        );
        assert_eq!(
            query.bindings(),
            [
                ("v0".to_owned(), id()),
                ("v1".to_owned(), Value::Integer(2)),
                ("v2".to_owned(), Value::String("a".to_owned())),
                ("v3".to_owned(), Value::String("b".to_owned())),
            ]
        );
        assert!(!query.to_typeql().contains("n\"1"));
    }

    #[test]
    fn a_read_by_key_matches_the_exact_type_and_binds_the_key() {
        let query = find_query::<Note>(id(), Deleted::Hidden).expect("readable");
        assert_eq!(
            query.to_typeql(),
            "given $id: string;\nmatch $e isa! note, has note-id == $id; $e has $a; select $a;"
        );
        assert_eq!(query.bindings(), [("id".to_owned(), id())]);
    }

    #[test]
    fn the_counting_and_listing_queries_name_the_type_and_its_key() {
        assert_eq!(
            exists_query::<Note>(id(), Deleted::Hidden)
                .expect("countable")
                .body(),
            "match $e isa! note, has note-id == $id; reduce $c = count;"
        );
        assert_eq!(
            count_query::<Note>(Deleted::Hidden)
                .expect("countable")
                .body(),
            "match $e isa! note; reduce $c = count;"
        );
        assert_eq!(
            all_query::<Note>(Deleted::Hidden).expect("listable").body(),
            "match $e isa! note, has note-id $k; $e has $a; select $k, $a;"
        );
    }

    #[test]
    fn a_delete_and_an_update_address_the_instance_by_its_bound_key() {
        assert_eq!(
            delete_query::<Note>(id()).expect("deletable").body(),
            "match $e isa! note, has note-id == $id; delete $e;"
        );
        assert_eq!(
            disown_query::<Note>(id()).expect("updatable").body(),
            "match $e isa! note, has note-id == $id; $e has $a; not { $a isa note-id; }; \
             delete has $a of $e;"
        );
        let own =
            own_query::<Note>(id(), vec![("note-rank", Value::Integer(3))]).expect("updatable");
        assert_eq!(
            own.body(),
            "match $e isa! note, has note-id == $id; insert $e has note-rank == $v0;"
        );
        assert_eq!(
            own.bindings(),
            [
                ("v0".to_owned(), Value::Integer(3)),
                ("id".to_owned(), id())
            ]
        );
    }

    #[test]
    fn a_count_is_read_from_the_one_row() {
        let row = Row::new(vec![("c".to_owned(), Concept::Value(Value::Integer(4)))]);
        assert_eq!(count_of(&[row]).expect("a count"), 4);
        let refused = count_of(&[]).expect_err("no row");
        assert!(matches!(refused, TypeqlError::UnexpectedAnswer { .. }));
    }

    #[test]
    fn rows_that_are_not_the_model_are_a_decode_error_naming_the_entity() {
        let owned = vec![("tag".to_owned(), Value::String("a".to_owned()))];
        let refused = decoded::<Note>(owned, &Sealer::default()).expect_err("no id");
        assert!(
            matches!(
                refused,
                TypeqlError::Decode {
                    entity: "note",
                    refusal: DecodeRefusal::Missing {
                        attribute: "note-id"
                    }
                }
            ),
            "{refused:?}"
        );
    }

    /// A model whose label would end the statement it is written into.
    struct Hostile;

    impl Model for Hostile {
        const TYPE_NAME: &'static str = "Hostile";
    }

    impl BoundTo<TypeqlDb> for Hostile {}

    impl TypeqlEntity for Hostile {
        type Id = String;

        fn id(&self) -> &String {
            unreachable!("never stored")
        }

        const TYPE: EntityType = EntityType {
            label: "note; delete $e isa note",
            sub: None,
            is_abstract: false,
            owns: &[],
            plays: &[],
        };

        const ATTRIBUTES: &'static [AttributeType] = &[];

        fn each_owned(&self, _visit: &mut dyn FnMut(&'static str, Value)) {}

        fn from_owned(_owned: &mut OwnedValues) -> Result<Self, DecodeRefusal> {
            Ok(Self)
        }
    }

    #[test]
    fn a_label_typeql_cannot_name_is_refused_before_any_text_is_built() {
        for refused in [
            count_query::<Hostile>(Deleted::Hidden),
            define_query::<Hostile>(),
            insert_query(&Hostile, &Sealer::default()),
        ] {
            let refused = refused.expect_err("refused");
            assert!(
                matches!(refused, TypeqlError::InvalidModel { .. }),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn a_model_with_no_key_cannot_be_addressed() {
        /// Keyless, under a label that is fine.
        struct Keyless;

        impl Model for Keyless {
            const TYPE_NAME: &'static str = "Keyless";
        }

        impl BoundTo<TypeqlDb> for Keyless {}

        impl TypeqlEntity for Keyless {
            type Id = String;

            fn id(&self) -> &String {
                unreachable!("never stored")
            }

            const TYPE: EntityType = EntityType {
                label: "keyless",
                sub: None,
                is_abstract: false,
                owns: &[],
                plays: &[],
            };

            const ATTRIBUTES: &'static [AttributeType] = &[];

            fn each_owned(&self, _visit: &mut dyn FnMut(&'static str, Value)) {}

            fn from_owned(_owned: &mut OwnedValues) -> Result<Self, DecodeRefusal> {
                Ok(Self)
            }
        }

        let refused = find_query::<Keyless>(id(), Deleted::Hidden).expect_err("no key");
        assert!(
            matches!(&refused, TypeqlError::InvalidModel { entity: "keyless", reason } if reason.contains("@key")),
            "{refused:?}"
        );
    }

    /// A soft-deletable model.
    #[derive(fundamental_macros::Entity)]
    #[entity(soft_delete)]
    struct Draft {
        #[entity(id)]
        id: String,
        title: Option<String>,
    }

    /// `query`'s text, once the grammar accepts it.
    fn parsed(query: &Query) -> String {
        if let Err(error) = typeql::parse_query(query.body()) {
            panic!("the grammar refuses:\n{}\n{error}", query.body());
        }
        query.body().to_owned()
    }

    #[test]
    fn a_soft_deletable_model_declares_its_marker_after_its_fields() {
        let query = define_query::<Draft>().expect("definable");
        assert_eq!(
            parsed(&query),
            "define\n\
             attribute draft-id, value string;\n\
             attribute draft-title, value string;\n\
             attribute draft-deleted-at, value datetime-tz;\n\
             entity draft, owns draft-id @key, owns draft-title @card(0..1), \
             owns draft-deleted-at @card(0..1);"
        );
    }

    #[test]
    fn a_default_read_of_a_soft_deletable_model_leaves_the_deleted_out() {
        assert_eq!(
            parsed(&find_query::<Draft>(id(), Deleted::Hidden).expect("readable")),
            "match $e isa! draft, has draft-id == $id; not { $e has draft-deleted-at $_; }; \
             $e has $a; select $a;"
        );
        assert_eq!(
            parsed(&exists_query::<Draft>(id(), Deleted::Hidden).expect("countable")),
            "match $e isa! draft, has draft-id == $id; not { $e has draft-deleted-at $_; }; \
             reduce $c = count;"
        );
        assert_eq!(
            parsed(&count_query::<Draft>(Deleted::Hidden).expect("countable")),
            "match $e isa! draft; not { $e has draft-deleted-at $_; }; reduce $c = count;"
        );
        assert_eq!(
            parsed(&all_query::<Draft>(Deleted::Hidden).expect("listable")),
            "match $e isa! draft, has draft-id $k; not { $e has draft-deleted-at $_; }; \
             $e has $a; select $k, $a;"
        );
    }

    #[test]
    fn a_read_with_or_of_only_the_deleted_says_so() {
        assert_eq!(
            parsed(&find_query::<Draft>(id(), Deleted::Included).expect("readable")),
            "match $e isa! draft, has draft-id == $id; $e has $a; select $a;"
        );
        assert_eq!(
            parsed(&count_query::<Draft>(Deleted::Only).expect("countable")),
            "match $e isa! draft; $e has draft-deleted-at $_; reduce $c = count;"
        );
    }

    #[test]
    fn a_soft_delete_binds_the_moment_and_a_restore_takes_the_marker_away() {
        let at = DateTime::from_timestamp(1_700_000_000, 0).expect("a moment");
        let mark = mark_query::<Draft>(id(), at).expect("markable");
        assert_eq!(
            parsed(&mark),
            "match $e isa! draft, has draft-id == $id; insert $e has draft-deleted-at == $at;"
        );
        assert_eq!(
            mark.bindings(),
            [
                ("id".to_owned(), id()),
                ("at".to_owned(), Value::DatetimeTz(at.fixed_offset())),
            ]
        );
        assert_eq!(
            parsed(&unmark_query::<Draft>(id()).expect("restorable")),
            "match $e isa! draft, has draft-id == $id; $e has draft-deleted-at $d; \
             delete has $d of $e;"
        );
    }

    #[test]
    fn a_hard_delete_and_an_update_reach_a_deleted_instance_and_keep_its_marker() {
        assert_eq!(
            parsed(&delete_query::<Draft>(id()).expect("deletable")),
            "match $e isa! draft, has draft-id == $id; delete $e;"
        );
        assert_eq!(
            parsed(&disown_query::<Draft>(id()).expect("updatable")),
            "match $e isa! draft, has draft-id == $id; $e has $a; not { $a isa draft-id; }; \
             not { $a isa draft-deleted-at; }; delete has $a of $e;"
        );
    }

    #[test]
    fn a_model_that_is_not_soft_deletable_has_no_marker_to_set() {
        let at = DateTime::from_timestamp(0, 0).expect("a moment");
        for refused in [mark_query::<Note>(id(), at), unmark_query::<Note>(id())] {
            let refused = refused.expect_err("no marker");
            assert!(
                matches!(refused, TypeqlError::NotSoftDeletable { entity: "note" }),
                "{refused:?}"
            );
        }
    }
}
