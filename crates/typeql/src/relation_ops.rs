//! The queries a relation is stored and read with, and the operations built on them.
//!
//! Every operation runs inside a transaction it is handed, so the repository and the pool's
//! auto-transactions share one implementation.
//!
//! A relation is written by matching each of its players as the entity whose `@key` has the
//! player's id, and read back as those keys. Which instances an operation is about is a
//! [`Selector`]: every relation of the type, the one with a key, those one entity plays a role
//! in, or the one with exactly a set of players.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use fundamental_core::model::typeql::query::Queryable;
use fundamental_core::model::typeql::{OwnedValues, RolePlayer, RolePlayers, Value, check_label};
use fundamental_core::model::{TypeqlRelation, TypeqlSubtypes};
use tracing::debug;

use crate::deleted::Deleted;
use crate::entity_ops::{attribute_of, count_of};
use crate::role_stubs::role_stubs;
use crate::sealer::Sealer;
use crate::{Query, Row, TypeqlError, TypeqlResult, TypeqlTransaction};

/// The variable a key, or the id of the one player asked about, is bound to.
const ID: &str = "id";

/// The variable the moment of a soft delete is bound to.
const AT: &str = "at";

/// One player to match: the role it plays, the entity it is, and the id it is found by.
pub(crate) type Player = (RolePlayer, Value);

/// The `(label, value)` or `(role, id)` pairs read for one instance.
type Pairs = Vec<(String, Value)>;

/// A pattern that binds `$r` to the relations an operation is about, and the values it binds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Selector {
    pattern: String,
    bindings: Pairs,
}

impl Selector {
    /// `match <pattern> <tail>`, with the pattern's values bound.
    fn query(&self, tail: &str) -> Query {
        bound(
            Query::vetted(format!("match {} {tail}", self.pattern)),
            self.bindings.clone(),
        )
    }
}

/// `query` with every one of `bindings` bound.
fn bound(query: Query, bindings: impl IntoIterator<Item = (String, Value)>) -> Query {
    bindings
        .into_iter()
        .fold(query, |query, (name, value)| query.bind(name, value))
}

/// `label`, once it is known to be one TypeQL can name: it is about to be written into text.
fn checked<R: TypeqlRelation>(label: &'static str) -> TypeqlResult<&'static str> {
    check_label(label).map_err(|refusal| TypeqlError::InvalidModel {
        entity: R::TYPE.label,
        reason: format!("`{label}` cannot be a label: {refusal}"),
    })?;
    Ok(label)
}

/// The label of `R`'s relation type.
fn type_label<R: TypeqlRelation>() -> TypeqlResult<&'static str> {
    checked::<R>(R::TYPE.label)
}

/// The label of the attribute type `R` is keyed by.
fn key_label<R: TypeqlRelation>() -> TypeqlResult<&'static str> {
    let key = R::KEY.ok_or_else(|| TypeqlError::InvalidModel {
        entity: R::TYPE.label,
        reason: "it has no key: it is identified by its players".to_owned(),
    })?;
    checked::<R>(key)
}

/// Who plays `role` of `R`, named as the role or as the model's field that declares it.
fn role_player<R: TypeqlRelation>(role: &str) -> TypeqlResult<RolePlayer> {
    let by_field = || {
        let at = R::ROLE_FIELDS.iter().position(|field| *field == role)?;
        R::PLAYERS.get(at)
    };
    let player = R::PLAYERS
        .iter()
        .find(|player| player.role == role)
        .or_else(by_field)
        .ok_or_else(|| {
            let roles: Vec<&str> = R::PLAYERS.iter().map(|player| player.role).collect();
            TypeqlError::InvalidModel {
                entity: R::TYPE.label,
                reason: format!(
                    "it relates no role `{role}`; its roles are {}",
                    roles.join(", ")
                ),
            }
        })?;
    checked::<R>(player.role)?;
    checked::<R>(player.entity)?;
    checked::<R>(player.key)?;
    Ok(*player)
}

/// The players `pairs` name, each `(role, id)`. A relation with none is refused: TypeDB
/// removes it at commit.
pub(crate) fn players_named<R: TypeqlRelation>(
    pairs: &[(String, Value)],
) -> TypeqlResult<Vec<Player>> {
    if pairs.is_empty() {
        return Err(TypeqlError::NoPlayers {
            relation: R::TYPE.label,
        });
    }
    pairs
        .iter()
        .map(|(role, id)| Ok((role_player::<R>(role)?, id.clone())))
        .collect()
}

/// Every `(role, id)` `relation` holds, in field order.
pub(crate) fn pairs_of<R: TypeqlRelation>(relation: &R) -> Pairs {
    let mut pairs = Vec::new();
    relation.each_player(&mut |role, id| pairs.push((role.to_owned(), id)));
    pairs
}

/// Every `(label, value)` `relation` owns, in field order.
fn owned_by<R: TypeqlRelation>(relation: &R) -> Vec<(&'static str, Value)> {
    let mut owned = Vec::new();
    relation.each_owned(&mut |label, value| owned.push((label, value)));
    owned
}

/// Every `(label, value)` `relation` is written with: what it owns, then the ciphertext
/// `sealer` makes of each of its encrypted fields.
fn written_by<R: TypeqlRelation>(
    relation: &R,
    sealer: &Sealer,
) -> TypeqlResult<Vec<(&'static str, Value)>> {
    let mut owned = owned_by(relation);
    sealer.seal_into(R::TYPE.label, &mut owned, |visit| {
        relation.each_sealed(visit);
    })?;
    Ok(owned)
}

/// `$p<n> isa <entity>, has <key> == $i<n>;` for each of `players`.
///
/// `isa` and not `isa!`: a role is played by its entity type and by that type's subtypes.
fn matching(players: &[Player]) -> String {
    let each: Vec<String> = players
        .iter()
        .enumerate()
        .map(|(n, (player, _))| {
            format!("$p{n} isa {}, has {} == $i{n};", player.entity, player.key)
        })
        .collect();
    each.join(" ")
}

/// The id of each of `players`, under the variable [`matching`] compares it with.
fn ids(players: &[Player]) -> impl Iterator<Item = (String, Value)> {
    players
        .iter()
        .enumerate()
        .map(|(n, (_, id))| (format!("i{n}"), id.clone()))
}

/// `links (<role>: $p<n>, …)` for `players`.
fn links(players: &[Player]) -> String {
    let each: Vec<String> = players
        .iter()
        .enumerate()
        .map(|(n, (player, _))| format!("{}: $p{n}", player.role))
        .collect();
    format!("links ({})", each.join(", "))
}

/// The pattern of the `R` bound to `$<variable>` whose players are exactly `players`, already
/// matched as `$p<n>`: it links every one of them, and no role of it has any other player.
///
/// Its roles are those it declares and those it inherits and does not specialise. An abstract
/// role of its own takes no player, so it is left out.
fn exactly<R: TypeqlRelation>(variable: &str, players: &[Player]) -> TypeqlResult<String> {
    let mut pattern = format!(
        "${variable} isa! {}, {};",
        type_label::<R>()?,
        links(players)
    );
    let takes_players = R::PLAYERS.iter().filter(|role| !role.is_abstract);
    for (at, role) in takes_players.enumerate() {
        let name = checked::<R>(role.role)?;
        let named: String = players
            .iter()
            .enumerate()
            .filter(|(_, (player, _))| player.role == name)
            .map(|(n, _)| format!(" not {{ $x{at} is $p{n}; }};"))
            .collect();
        pattern.push_str(&format!(
            " not {{ ${variable} links ({name}: $x{at});{named} }};"
        ));
    }
    Ok(pattern)
}

/// The label of the attribute type that marks an `R` as deleted.
fn marker<R: TypeqlRelation>() -> TypeqlResult<&'static str> {
    let marker = R::SOFT_DELETE
        .marker()
        .ok_or(TypeqlError::NotSoftDeletable {
            entity: R::TYPE.label,
        })?;
    checked::<R>(marker)
}

/// What follows a pattern of `$r` to keep the `R`s a read of `deleted` is about: unless it
/// sees the deleted, not one that is deleted, nor one any of whose players is.
fn seen<R: TypeqlRelation>(deleted: Deleted) -> TypeqlResult<String> {
    deleted.suffix("r", &R::SOFT_DELETE, R::TYPE.label)
}

/// Every `R` a read of `deleted` sees.
fn everything<R: TypeqlRelation>(deleted: Deleted) -> TypeqlResult<Selector> {
    Ok(Selector {
        pattern: format!("$r isa! {};{}", type_label::<R>()?, seen::<R>(deleted)?),
        bindings: Vec::new(),
    })
}

/// The one `R` keyed `id`, if a read of `deleted` sees it.
fn by_key<R: TypeqlRelation>(id: &Value, deleted: Deleted) -> TypeqlResult<Selector> {
    Ok(Selector {
        pattern: format!(
            "$r isa! {}, has {} == ${ID};{}",
            type_label::<R>()?,
            key_label::<R>()?,
            seen::<R>(deleted)?
        ),
        bindings: vec![(ID.to_owned(), id.clone())],
    })
}

/// Every `R` a read of `deleted` sees in which the entity with `id` plays `role`.
fn by_player<R: TypeqlRelation>(
    role: &str,
    id: &Value,
    deleted: Deleted,
) -> TypeqlResult<Selector> {
    let player = role_player::<R>(role)?;
    Ok(Selector {
        pattern: format!(
            "$q isa {}, has {} == ${ID}; $r isa! {}, links ({}: $q);{}",
            player.entity,
            player.key,
            type_label::<R>()?,
            player.role,
            seen::<R>(deleted)?
        ),
        bindings: vec![(ID.to_owned(), id.clone())],
    })
}

/// The `R` whose players are exactly `players`, if a read of `deleted` sees it.
fn by_players<R: TypeqlRelation>(players: &[Player], deleted: Deleted) -> TypeqlResult<Selector> {
    Ok(Selector {
        pattern: format!(
            "{} {}{}",
            matching(players),
            exactly::<R>("r", players)?,
            seen::<R>(deleted)?
        ),
        bindings: ids(players).collect(),
    })
}

/// The value `relation` owns under its key's label.
fn key_of<R: TypeqlRelation>(relation: &R) -> TypeqlResult<Value> {
    let key = key_label::<R>()?;
    owned_by(relation)
        .into_iter()
        .find(|(label, _)| *label == key)
        .map(|(_, value)| value)
        .ok_or_else(|| TypeqlError::InvalidModel {
            entity: R::TYPE.label,
            reason: format!("it hands out no value of its key `{key}`"),
        })
}

/// The stored relation `relation` is, if a read of `deleted` sees it: by its key when it has
/// one, otherwise by its players.
fn identity<R: TypeqlRelation>(relation: &R, deleted: Deleted) -> TypeqlResult<Selector> {
    if R::KEY.is_some() {
        by_key::<R>(&key_of(relation)?, deleted)
    } else {
        by_players::<R>(&players_named::<R>(&pairs_of(relation))?, deleted)
    }
}

/// `has <label> == $v<n>` for each of `owned`.
fn having<R: TypeqlRelation>(owned: &[(&'static str, Value)]) -> TypeqlResult<Vec<String>> {
    owned
        .iter()
        .enumerate()
        .map(|(n, (label, _))| Ok(format!("has {} == $v{n}", checked::<R>(label)?)))
        .collect()
}

/// Each of `owned`'s values, under the variable [`having`] compares it with.
fn values(owned: Vec<(&'static str, Value)>) -> impl Iterator<Item = (String, Value)> {
    owned
        .into_iter()
        .enumerate()
        .map(|(n, (_, value))| (format!("v{n}"), value))
}

/// The `define` declaring `R`'s attribute types and their supertypes, each once, then the
/// roles it plays in other relations, as [`role_stubs`] declares them, then its relation type.
pub(crate) fn define_query<R: TypeqlRelation>() -> TypeqlResult<Query> {
    type_label::<R>()?;
    let mut statements: Vec<String> = Vec::with_capacity(R::ATTRIBUTES.len() + 1);
    let above = R::ATTRIBUTE_ANCESTORS.iter().flat_map(|above| above.iter());
    for attribute in R::ATTRIBUTES.iter().chain(above) {
        checked::<R>(attribute.label)?;
        let statement = attribute.to_string();
        if !statements.contains(&statement) {
            statements.push(statement);
        }
    }
    for played in R::TYPE.plays {
        checked::<R>(played.relation)?;
        checked::<R>(played.role)?;
    }
    statements.extend(role_stubs(R::TYPE.plays, &[R::TYPE.label]));
    statements.push(R::TYPE.to_string());
    Ok(Query::vetted(format!("define\n{}", statements.join("\n"))))
}

/// The one query that matches every player and writes `relation` with them.
///
/// It answers one row when the relation is written and none when a player is not stored. A
/// relation with no key is identified by its players, so its query also matches nothing when
/// one with exactly these players is stored.
fn insert_query<R: TypeqlRelation>(
    relation: &R,
    players: &[Player],
    sealer: &Sealer,
) -> TypeqlResult<Query> {
    let label = type_label::<R>()?;
    let unseen = if R::KEY.is_none() {
        format!(" not {{ {} }};", exactly::<R>("o", players)?)
    } else {
        String::new()
    };
    let owned = written_by(relation, sealer)?;
    let mut written = vec![links(players)];
    written.extend(having::<R>(&owned)?);
    let text = format!(
        "match {}{unseen} insert $r isa {label}, {};",
        matching(players),
        written.join(", ")
    );
    Ok(bound(
        Query::vetted(text),
        ids(players).chain(values(owned)),
    ))
}

/// The role and the key of every player of the relations `selector` names.
fn players_query<R: TypeqlRelation>(selector: &Selector) -> TypeqlResult<Query> {
    type_label::<R>()?;
    players_among::<R>(selector, R::PLAYERS.iter())
}

/// The role and the key of every player, among `players`, of the relations `selector` names.
///
/// A role type is labelled by the relation type that declares it, so one a subtype inherits
/// is matched under its supertype's label. An abstract role has no player of its own and is
/// left out: TypeDB refuses a pattern nothing can match.
///
/// The players are read in a stage of their own, after the one that names the relations:
/// within one stage TypeDB matches two `links` of a relation to two different players, so a
/// selector that names one player would hide it from the listing.
///
/// No `select` narrows the rows between the two stages. TypeDB 3.15.0 keeps the width of a
/// row through a `select` and sizes the second stage for the variables that are left, and a
/// join of that stage that meets several players or keys at once then indexes past its
/// buffer: the engine panics, and a server exits. Every variable of the selector is carried
/// into the second stage instead, which sizes it for all of them.
fn players_among<'p, R: TypeqlRelation>(
    selector: &Selector,
    players: impl Iterator<Item = &'p RolePlayer>,
) -> TypeqlResult<Query> {
    let mut roles: Vec<String> = Vec::new();
    for player in players.filter(|player| !player.is_abstract) {
        let role = format!(
            "$role label {}:{}; $k isa {};",
            checked::<R>(player.relation)?,
            checked::<R>(player.role)?,
            checked::<R>(player.key)?
        );
        if !roles.contains(&role) {
            roles.push(role);
        }
    }
    let keyed = match roles.as_slice() {
        [] => {
            return Err(TypeqlError::InvalidModel {
                entity: R::TYPE.label,
                reason: "it relates no role".to_owned(),
            });
        }
        [only] => only.clone(),
        several => format!("{{ {} }};", several.join(" } or { ")),
    };
    Ok(selector.query(&format!(
        "match $r links ($role: $p); $p has $k; {keyed} select $r, $role, $k;"
    )))
}

/// Every attribute the relations `selector` names own.
fn owned_query(selector: &Selector) -> Query {
    selector.query("$r has $a; select $r, $a;")
}

/// How many relations `selector` names.
fn count_query(selector: &Selector) -> Query {
    selector.query("reduce $c = count;")
}

/// Removes the relations `selector` names, answering one row for each.
fn delete_query(selector: &Selector) -> Query {
    selector.query("delete $r;")
}

/// Takes from the relations `selector` names everything they own but their key and the marker
/// of their deletion.
fn disown_query<R: TypeqlRelation>(selector: &Selector) -> TypeqlResult<Query> {
    let mut kept = match R::KEY {
        Some(_) => format!(" not {{ $a isa {}; }};", key_label::<R>()?),
        None => String::new(),
    };
    if let Some(marker) = R::SOFT_DELETE.marker() {
        kept.push_str(&format!(" not {{ $a isa {}; }};", checked::<R>(marker)?));
    }
    Ok(selector.query(&format!("$r has $a;{kept} delete has $a of $r;")))
}

/// Gives the relations `selector` names each of `owned`.
fn own_query<R: TypeqlRelation>(
    selector: &Selector,
    owned: Vec<(&'static str, Value)>,
) -> TypeqlResult<Query> {
    let has = having::<R>(&owned)?.join(", ");
    Ok(bound(
        selector.query(&format!("insert $r {has};")),
        values(owned),
    ))
}

/// Of the relations `selector` names, those that are not deleted themselves.
fn unmarked_of<R: TypeqlRelation>(selector: &Selector) -> TypeqlResult<Selector> {
    let marker = marker::<R>()?;
    Ok(Selector {
        pattern: format!("{} not {{ $r has {marker} $_; }};", selector.pattern),
        bindings: selector.bindings.clone(),
    })
}

/// Marks the relations `selector` names as deleted at `at`.
fn mark_query<R: TypeqlRelation>(selector: &Selector, at: DateTime<Utc>) -> TypeqlResult<Query> {
    let marker = marker::<R>()?;
    Ok(selector
        .query(&format!("insert $r has {marker} == ${AT};"))
        .bind(AT, Value::DatetimeTz(at.fixed_offset())))
}

/// Takes the marker of their deletion from the relations `selector` names.
fn unmark_query<R: TypeqlRelation>(selector: &Selector) -> TypeqlResult<Query> {
    let marker = marker::<R>()?;
    Ok(selector.query(&format!("$r has {marker} $d; delete has $d of $r;")))
}

/// Takes every player out of the relations `selector` names.
fn unlink_query(selector: &Selector) -> Query {
    selector.query("$r links ($role: $x); delete links ($role: $x) of $r;")
}

/// Puts `players` into the relation `selector` names, answering no row when one is not stored.
fn link_query(selector: &Selector, players: &[Player]) -> Query {
    let text = format!(
        "match {} {} insert $r {};",
        matching(players),
        selector.pattern,
        links(players)
    );
    bound(
        Query::vetted(text),
        ids(players).chain(selector.bindings.iter().cloned()),
    )
}

/// How many entities are the player `player` with `id`: none or one.
fn player_query(player: &RolePlayer, id: &Value) -> Query {
    Query::vetted(format!(
        "match $q isa {}, has {} == ${ID}; reduce $c = count;",
        player.entity, player.key
    ))
    .bind(ID, id.clone())
}

/// The instance `row` is about: the backend's token for the relation bound to `$r`.
fn instance_of(row: &Row) -> TypeqlResult<&str> {
    row.get("r")
        .and_then(|relation| relation.instance())
        .ok_or(TypeqlError::UnexpectedAnswer {
            expected: "a relation in every row",
        })
}

/// The name of the role `row` holds a player of. A role type is labelled `<relation>:<role>`.
fn role_of(row: &Row) -> TypeqlResult<String> {
    let label =
        row.get("role")
            .and_then(|role| role.label())
            .ok_or(TypeqlError::UnexpectedAnswer {
                expected: "a role type in every row",
            })?;
    let name = label.rsplit_once(':').map_or(label, |(_, name)| name);
    Ok(name.to_owned())
}

/// The players and the owned values of each instance the rows are about, in the order the
/// engine first answers for each. Rows are grouped by the instance their relation is.
fn instances(linked: &[Row], owned: &[Row]) -> TypeqlResult<Vec<(Pairs, Pairs)>> {
    let told = told_apart(linked, owned)?;
    Ok(told.into_iter().map(|(_, parts)| parts).collect())
}

/// As [`instances`], each with the backend's token for the instance it is.
fn told_apart(linked: &[Row], owned: &[Row]) -> TypeqlResult<Vec<(String, (Pairs, Pairs))>> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut parts: Vec<(String, (Pairs, Pairs))> = Vec::new();
    let mut at = |row: &Row, parts: &mut Vec<(String, (Pairs, Pairs))>| -> TypeqlResult<usize> {
        let instance = instance_of(row)?;
        Ok(*index.entry(instance.to_owned()).or_insert_with(|| {
            parts.push((instance.to_owned(), (Vec::new(), Vec::new())));
            parts.len() - 1
        }))
    };
    for row in linked {
        let instance = at(row, &mut parts)?;
        let (_, id) = attribute_of(row, "k")?;
        parts[instance].1.0.push((role_of(row)?, id));
    }
    for row in owned {
        let instance = at(row, &mut parts)?;
        parts[instance].1.1.push(attribute_of(row, "a")?);
    }
    Ok(parts)
}

/// The label of the exact type of each instance `rows` are about, by the instance's token.
fn exact_types(rows: &[Row]) -> TypeqlResult<HashMap<String, String>> {
    rows.iter()
        .map(|row| {
            let label =
                row.get("t")
                    .and_then(|ty| ty.label())
                    .ok_or(TypeqlError::UnexpectedAnswer {
                        expected: "the type of the relation in every row",
                    })?;
            Ok((instance_of(row)?.to_owned(), label.to_owned()))
        })
        .collect()
}

/// Every `R` and every instance of a subtype of it that a read of `deleted` sees.
fn everything_under<R: TypeqlRelation>(deleted: Deleted) -> TypeqlResult<Selector> {
    Ok(Selector {
        pattern: format!("$r isa {};{}", type_label::<R>()?, seen::<R>(deleted)?),
        bindings: Vec::new(),
    })
}

/// Reads every `R` and every instance of a subtype of it that a read of `deleted` sees, each
/// as the variant of `S` its exact type is.
pub(crate) async fn all_as<R, S>(tx: &TypeqlTransaction, deleted: Deleted) -> TypeqlResult<Vec<S>>
where
    R: TypeqlRelation,
    S: TypeqlSubtypes,
{
    let selector = everything_under::<R>(deleted)?;
    let types = selector.query("$r isa! $t; select $r, $t;");
    let types = exact_types(&tx.query(&types).await?.into_rows())?;
    if types.is_empty() {
        return Ok(Vec::new());
    }
    let players = S::PLAYERS.iter().flat_map(|players| players.iter());
    let linked = players_among::<R>(&selector, players)?;
    let linked = tx.query(&linked).await?.into_rows();
    let owned = tx.query(&owned_query(&selector)).await?.into_rows();
    let decode = |label: &str, (players, owned): (Pairs, Pairs)| {
        let owned = tx.sealer().opening(OwnedValues::new(owned));
        S::from_parts(label, RolePlayers::new(players), owned)
            .map_err(|refusal| TypeqlError::decode(<S::Of as Queryable>::LABEL, refusal))
    };
    let mut read = Vec::with_capacity(types.len());
    let mut seen = HashSet::with_capacity(types.len());
    for (token, parts) in told_apart(&linked, &owned)? {
        let label = types.get(&token).ok_or(TypeqlError::UnexpectedAnswer {
            expected: "the type of every relation read",
        })?;
        read.push(decode(label, parts)?);
        seen.insert(token);
    }
    // An instance none of whose players was read is of a type no variant lists.
    for (token, label) in &types {
        if !seen.contains(token) {
            read.push(decode(label, (Vec::new(), Vec::new()))?);
        }
    }
    Ok(read)
}

/// The `R` of the players and the values read for one instance, its encrypted fields opened
/// by `sealer`. The one place a relation is decoded.
fn decoded<R: TypeqlRelation>(
    (players, owned): (Pairs, Pairs),
    sealer: &Sealer,
) -> TypeqlResult<R> {
    let mut owned = sealer.opening(OwnedValues::new(owned));
    R::from_parts(&mut RolePlayers::new(players), &mut owned)
        .map_err(|refusal| TypeqlError::decode(R::TYPE.label, refusal))
}

/// Reads every `R` `selector` names.
async fn read<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    selector: &Selector,
) -> TypeqlResult<Vec<R>> {
    let linked = tx.query(&players_query::<R>(selector)?).await?.into_rows();
    if linked.is_empty() {
        return Ok(Vec::new());
    }
    let owned = tx.query(&owned_query(selector)).await?.into_rows();
    instances(&linked, &owned)?
        .into_iter()
        .map(|parts| decoded(parts, tx.sealer()))
        .collect()
}

/// How many relations `selector` names.
async fn counted(tx: &TypeqlTransaction, selector: &Selector) -> TypeqlResult<u64> {
    count_of(&tx.query(&count_query(selector)).await?.into_rows())
}

/// The first of `players` that is not stored, if any.
async fn missing_player<'p>(
    tx: &TypeqlTransaction,
    players: &'p [Player],
) -> TypeqlResult<Option<&'p RolePlayer>> {
    for (player, id) in players {
        let rows = tx.query(&player_query(player, id)).await?.into_rows();
        if count_of(&rows)? == 0 {
            return Ok(Some(player));
        }
    }
    Ok(None)
}

/// Why a write that matches every one of `players` wrote nothing: the first role whose player
/// is not stored, or `otherwise` when all of them are.
async fn unwritten<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    players: &[Player],
    otherwise: TypeqlError,
) -> TypeqlError {
    let relation = R::TYPE.label;
    let missing = match missing_player(tx, players).await {
        Ok(missing) => missing.map(|player| player.role),
        Err(error) => return error,
    };
    debug!(
        relation,
        missing, "nothing was written: looked for a player that is not stored"
    );
    missing.map_or(otherwise, |role| TypeqlError::PlayerNotFound {
        relation,
        role,
    })
}

/// Stores `relation` as a new instance, linking every player it names.
pub(crate) async fn insert<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    relation: &R,
) -> TypeqlResult<()> {
    let players = players_named::<R>(&pairs_of(relation))?;
    let written = tx
        .query(&insert_query(relation, &players, tx.sealer())?)
        .await?
        .into_rows();
    if !written.is_empty() {
        return Ok(());
    }
    let otherwise = if R::KEY.is_none() {
        TypeqlError::DuplicateRelation {
            relation: R::TYPE.label,
        }
    } else {
        TypeqlError::UnexpectedAnswer {
            expected: "a row for the relation written",
        }
    };
    Err(unwritten::<R>(tx, &players, otherwise).await)
}

/// Reads the `R` keyed `id`, if one a read of `deleted` sees is stored.
pub(crate) async fn find<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    id: &Value,
    deleted: Deleted,
) -> TypeqlResult<Option<R>> {
    Ok(read::<R>(tx, &by_key::<R>(id, deleted)?).await?.pop())
}

/// Whether an `R` keyed `id` that a read of `deleted` sees is stored.
pub(crate) async fn exists<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    id: &Value,
    deleted: Deleted,
) -> TypeqlResult<bool> {
    Ok(counted(tx, &by_key::<R>(id, deleted)?).await? > 0)
}

/// The selector of the keyless `R` whose players are exactly `pairs`, if a read of `deleted`
/// sees it.
fn keyless_by_players<R: TypeqlRelation>(
    pairs: &[(String, Value)],
    deleted: Deleted,
) -> TypeqlResult<Selector> {
    if R::KEY.is_some() {
        return Err(TypeqlError::InvalidModel {
            entity: R::TYPE.label,
            reason: "it is identified by its key, and several may have the same players: \
                     address one by its key, or list them by one player"
                .to_owned(),
        });
    }
    by_players::<R>(&players_named::<R>(pairs)?, deleted)
}

/// Reads the `R` whose players are exactly `pairs`, if one a read of `deleted` sees is stored.
pub(crate) async fn find_by_players<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    pairs: &[(String, Value)],
    deleted: Deleted,
) -> TypeqlResult<Option<R>> {
    let selector = keyless_by_players::<R>(pairs, deleted)?;
    Ok(read::<R>(tx, &selector).await?.pop())
}

/// Reads every `R` a read of `deleted` sees in which the entity with `id` plays `role`.
pub(crate) async fn of_player<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    (role, id): (&str, &Value),
    deleted: Deleted,
) -> TypeqlResult<Vec<R>> {
    read::<R>(tx, &by_player::<R>(role, id, deleted)?).await
}

/// Reads every `R` a read of `deleted` sees, in the order the engine first answers for each.
pub(crate) async fn all<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    deleted: Deleted,
) -> TypeqlResult<Vec<R>> {
    read::<R>(tx, &everything::<R>(deleted)?).await
}

/// How many `R`s a read of `deleted` sees.
pub(crate) async fn count<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    deleted: Deleted,
) -> TypeqlResult<u64> {
    counted(tx, &everything::<R>(deleted)?).await
}

/// Marks the relations `selector` names as deleted at `at`, and says whether this call deleted
/// one.
async fn marked<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    selector: &Selector,
    at: DateTime<Utc>,
) -> TypeqlResult<bool> {
    let live = unmarked_of::<R>(selector)?;
    if counted(tx, &live).await? == 0 {
        return Ok(false);
    }
    tx.query(&mark_query::<R>(&live, at)?).await?;
    Ok(true)
}

/// Takes the marker of its deletion from what `selector` names, and says whether anything it
/// names is stored, deleted or not.
async fn unmarked<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    selector: &Selector,
) -> TypeqlResult<bool> {
    let unmark = unmark_query::<R>(selector)?;
    if counted(tx, selector).await? == 0 {
        return Ok(false);
    }
    tx.query(&unmark).await?;
    Ok(true)
}

/// Marks the `R` keyed `id` as deleted at `at`, and says whether this call deleted it.
pub(crate) async fn soft_delete<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    id: &Value,
    at: DateTime<Utc>,
) -> TypeqlResult<bool> {
    marked::<R>(tx, &by_key::<R>(id, Deleted::Included)?, at).await
}

/// Marks the `R` whose players are exactly `pairs` as deleted at `at`, and says whether this
/// call deleted it.
pub(crate) async fn soft_delete_by_players<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    pairs: &[(String, Value)],
    at: DateTime<Utc>,
) -> TypeqlResult<bool> {
    let selector = keyless_by_players::<R>(pairs, Deleted::Included)?;
    marked::<R>(tx, &selector, at).await
}

/// Makes the `R` keyed `id` live again, and says whether one is stored.
pub(crate) async fn restore<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    id: &Value,
) -> TypeqlResult<bool> {
    unmarked::<R>(tx, &by_key::<R>(id, Deleted::Included)?).await
}

/// Makes the `R` whose players are exactly `pairs` live again, and says whether one is stored.
pub(crate) async fn restore_by_players<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    pairs: &[(String, Value)],
) -> TypeqlResult<bool> {
    unmarked::<R>(tx, &keyless_by_players::<R>(pairs, Deleted::Included)?).await
}

/// Removes what `selector` names, and says whether anything was stored.
async fn deleted(tx: &TypeqlTransaction, selector: &Selector) -> TypeqlResult<bool> {
    let removed = tx.query(&delete_query(selector)).await?.into_rows();
    Ok(!removed.is_empty())
}

/// Removes the `R` keyed `id`, deleted or not, and says whether one was stored.
pub(crate) async fn delete<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    id: &Value,
) -> TypeqlResult<bool> {
    deleted(tx, &by_key::<R>(id, Deleted::Included)?).await
}

/// Removes the `R` whose players are exactly `pairs`, deleted or not, and says whether one was
/// stored.
pub(crate) async fn delete_by_players<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    pairs: &[(String, Value)],
) -> TypeqlResult<bool> {
    deleted(tx, &keyless_by_players::<R>(pairs, Deleted::Included)?).await
}

/// Removes the stored `R` that `relation` is, deleted or not, and says whether one was stored.
pub(crate) async fn remove<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    relation: &R,
) -> TypeqlResult<bool> {
    deleted(tx, &identity(relation, Deleted::Included)?).await
}

/// Replaces what the stored `R` that `relation` is owns with what `relation` owns, and for a
/// keyed relation its players with `relation`'s.
///
/// Everything but the key is disowned and given again, and every player unlinked and linked
/// again, in this one transaction: what a relation must own and who must play its roles is
/// counted when it commits, so the moments between the queries break nothing. The marker of a
/// deletion is kept, and a relation a read of `seeing` does not see is not found.
pub(crate) async fn update<R: TypeqlRelation>(
    tx: &TypeqlTransaction,
    relation: &R,
    seeing: Deleted,
) -> TypeqlResult<()> {
    let players = players_named::<R>(&pairs_of(relation))?;
    if counted(tx, &identity(relation, seeing)?).await? == 0 {
        return Err(TypeqlError::NotFound {
            entity: R::TYPE.label,
        });
    }
    // Found: from here it is addressed whole, so a player written back is not read as hidden.
    let selector = identity(relation, Deleted::Included)?;
    // Sealed before anything is disowned: a secret that cannot be sealed changes nothing.
    let mut owned = written_by(relation, tx.sealer())?;
    tx.query(&disown_query::<R>(&selector)?).await?;
    if let Some(key) = R::KEY {
        owned.retain(|(label, _)| *label != key);
    }
    if !owned.is_empty() {
        tx.query(&own_query::<R>(&selector, owned)?).await?;
    }
    if R::KEY.is_none() {
        return Ok(());
    }
    tx.query(&unlink_query(&selector)).await?;
    let linked = tx
        .query(&link_query(&selector, &players))
        .await?
        .into_rows();
    if linked.is_empty() {
        let otherwise = TypeqlError::UnexpectedAnswer {
            expected: "a row for the relation linked again",
        };
        return Err(unwritten::<R>(tx, &players, otherwise).await);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use fundamental_core::model::typeql::DecodeRefusal;
    use fundamental_macros::{Entity, Relation};

    use super::*;
    use crate::Concept;

    #[derive(Entity)]
    #[entity(plays(Employment::employee, Employment::witnesses, Marriage::spouses))]
    struct Person {
        #[entity(id)]
        id: String,
    }

    #[derive(Entity)]
    #[entity(plays(Employment::employer))]
    struct Company {
        #[entity(id)]
        id: String,
    }

    /// Identified by its players.
    #[derive(Relation, Debug, PartialEq)]
    struct Employment {
        #[relation(role(Person))]
        employee: String,
        #[relation(role(Company), name = "hirer")]
        employer: String,
        #[relation(role(Person))]
        witnesses: BTreeSet<String>,
        since: i64,
        notes: BTreeSet<String>,
    }

    /// Identified by its key.
    #[derive(Relation, Debug, PartialEq)]
    struct Marriage {
        #[relation(id)]
        id: String,
        #[relation(role(Person))]
        spouses: BTreeSet<String>,
        licence: Option<String>,
    }

    const HOSTILE: &str = "n\"1; delete $r;";

    fn employment() -> Employment {
        Employment {
            employee: "ada".to_owned(),
            employer: "acme".to_owned(),
            witnesses: BTreeSet::from(["bob".to_owned()]),
            since: 1843,
            notes: BTreeSet::from([HOSTILE.to_owned()]),
        }
    }

    fn marriage() -> Marriage {
        Marriage {
            id: "m1".to_owned(),
            spouses: BTreeSet::from(["ada".to_owned(), "bob".to_owned()]),
            licence: Some("L-7".to_owned()),
        }
    }

    fn text(value: &str) -> Value {
        Value::String(value.to_owned())
    }

    fn players<R: TypeqlRelation>(relation: &R) -> Vec<Player> {
        players_named::<R>(&pairs_of(relation)).expect("players")
    }

    /// The body of `query`, once TypeQL's own parser accepts the whole query.
    fn body(query: &Query) -> &str {
        let whole = query.to_typeql();
        if let Err(refusal) = typeql::parse_query(&whole) {
            panic!("TypeQL refused:\n{whole}\n{refusal}");
        }
        query.body()
    }

    const EXACTLY_ADA_AT_ACME_BEFORE_BOB: &str = "links (employee: $p0, hirer: $p1, witnesses: $p2); \
         not { $VAR links (employee: $x0); not { $x0 is $p0; }; }; \
         not { $VAR links (hirer: $x1); not { $x1 is $p1; }; }; \
         not { $VAR links (witnesses: $x2); not { $x2 is $p2; }; };";

    const THREE_PLAYERS: &str = "$p0 isa person, has person-id == $i0; \
         $p1 isa company, has company-id == $i1; $p2 isa person, has person-id == $i2;";

    #[test]
    fn a_define_declares_each_attribute_type_once_then_the_relation() {
        let query = define_query::<Employment>().expect("definable");
        assert_eq!(
            body(&query),
            "define\n\
             attribute employment-since, value integer;\n\
             attribute employment-notes, value string;\n\
             relation employment, relates employee @card(1..1), relates hirer @card(1..1), \
             relates witnesses @card(0..), owns employment-since @card(1..1), \
             owns employment-notes @card(0..);"
        );
        assert!(query.bindings().is_empty());
    }

    #[test]
    fn an_insert_matches_every_player_and_writes_the_relation_unless_it_is_stored() {
        let employment = employment();
        let query = insert_query(&employment, &players(&employment), &Sealer::default())
            .expect("insertable");
        let exactly = EXACTLY_ADA_AT_ACME_BEFORE_BOB.replace("$VAR", "$o");
        assert_eq!(
            body(&query),
            format!(
                "match {THREE_PLAYERS} not {{ $o isa! employment, {exactly} }}; \
                 insert $r isa employment, links (employee: $p0, hirer: $p1, witnesses: $p2), \
                 has employment-since == $v0, has employment-notes == $v1;"
            )
        );
        assert_eq!(
            query.bindings(),
            [
                ("i0".to_owned(), text("ada")),
                ("i1".to_owned(), text("acme")),
                ("i2".to_owned(), text("bob")),
                ("v0".to_owned(), Value::Integer(1843)),
                ("v1".to_owned(), text(HOSTILE)),
            ]
        );
        assert!(!query.to_typeql().contains("ada"));
        assert!(!query.to_typeql().contains(HOSTILE));
    }

    #[test]
    fn a_keyed_insert_is_guarded_by_its_key_alone() {
        let marriage = marriage();
        let query =
            insert_query(&marriage, &players(&marriage), &Sealer::default()).expect("insertable");
        assert_eq!(
            body(&query),
            "match $p0 isa person, has person-id == $i0; $p1 isa person, has person-id == $i1; \
             insert $r isa marriage, links (spouses: $p0, spouses: $p1), \
             has marriage-id == $v0, has marriage-licence == $v1;"
        );
    }

    #[test]
    fn a_relation_is_read_as_its_players_keys_and_then_what_it_owns() {
        let every = everything::<Employment>(Deleted::Hidden).expect("selectable");
        assert_eq!(
            body(&players_query::<Employment>(&every).expect("readable")),
            "match $r isa! employment; match $r links ($role: $p); $p has $k; \
             { $role label employment:employee; $k isa person-id; } or \
             { $role label employment:hirer; $k isa company-id; } or \
             { $role label employment:witnesses; $k isa person-id; }; select $r, $role, $k;"
        );
        assert_eq!(
            body(&owned_query(&every)),
            "match $r isa! employment; $r has $a; select $r, $a;"
        );
        assert_eq!(
            body(&count_query(&every)),
            "match $r isa! employment; reduce $c = count;"
        );
    }

    #[test]
    fn a_relation_of_one_role_is_read_without_a_disjunction() {
        let one = by_key::<Marriage>(&text("m1"), Deleted::Hidden).expect("selectable");
        let query = players_query::<Marriage>(&one).expect("readable");
        assert_eq!(
            body(&query),
            "match $r isa! marriage, has marriage-id == $id; \
             match $r links ($role: $p); $p has $k; \
             $role label marriage:spouses; $k isa person-id; select $r, $role, $k;"
        );
        assert_eq!(query.bindings(), [("id".to_owned(), text("m1"))]);
    }

    #[test]
    fn relations_are_listed_by_a_role_named_as_typeql_or_as_the_field() {
        let hidden = Deleted::Hidden;
        let by_role = by_player::<Employment>("hirer", &text("acme"), hidden).expect("a role");
        let by_field = by_player::<Employment>("employer", &text("acme"), hidden).expect("a field");
        assert_eq!(by_role, by_field);
        assert_eq!(
            body(&owned_query(&by_role)),
            "match $q isa company, has company-id == $id; $r isa! employment, links (hirer: $q); \
             $r has $a; select $r, $a;"
        );
        assert_eq!(by_role.bindings, [("id".to_owned(), text("acme"))]);
    }

    #[test]
    fn a_role_the_relation_does_not_relate_is_refused_with_its_roles() {
        let refused = by_player::<Employment>("boss", &text("acme"), Deleted::Hidden)
            .expect_err("no such role");
        assert!(
            matches!(
                &refused,
                TypeqlError::InvalidModel { entity: "employment", reason }
                    if reason.contains("`boss`") && reason.contains("employee, hirer, witnesses")
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn the_relation_of_exactly_some_players_has_no_other_player_in_any_role() {
        let pairs = [
            ("employee".to_owned(), text("ada")),
            ("employer".to_owned(), text("acme")),
        ];
        let selector =
            keyless_by_players::<Employment>(&pairs, Deleted::Hidden).expect("selectable");
        assert_eq!(
            body(&delete_query(&selector)),
            "match $p0 isa person, has person-id == $i0; $p1 isa company, has company-id == $i1; \
             $r isa! employment, links (employee: $p0, hirer: $p1); \
             not { $r links (employee: $x0); not { $x0 is $p0; }; }; \
             not { $r links (hirer: $x1); not { $x1 is $p1; }; }; \
             not { $r links (witnesses: $x2); }; delete $r;"
        );
        assert_eq!(
            selector.bindings,
            [
                ("i0".to_owned(), text("ada")),
                ("i1".to_owned(), text("acme"))
            ]
        );
    }

    #[test]
    fn a_keyless_update_addresses_the_relation_by_all_its_players() {
        let employment = employment();
        let selector = identity(&employment, Deleted::Hidden).expect("identified");
        let exactly = EXACTLY_ADA_AT_ACME_BEFORE_BOB.replace("$VAR", "$r");
        assert_eq!(
            body(&disown_query::<Employment>(&selector).expect("updatable")),
            format!(
                "match {THREE_PLAYERS} $r isa! employment, {exactly} \
                 $r has $a; delete has $a of $r;"
            )
        );
        let own = own_query::<Employment>(&selector, vec![("employment-since", Value::Integer(7))])
            .expect("updatable");
        assert_eq!(
            body(&own),
            format!(
                "match {THREE_PLAYERS} $r isa! employment, {exactly} \
                 insert $r has employment-since == $v0;"
            )
        );
        assert_eq!(own.bindings().len(), 4);
    }

    #[test]
    fn a_keyed_update_keeps_the_key_and_links_the_players_again() {
        let marriage = marriage();
        let selector = identity(&marriage, Deleted::Hidden).expect("identified");
        assert_eq!(
            body(&disown_query::<Marriage>(&selector).expect("updatable")),
            "match $r isa! marriage, has marriage-id == $id; $r has $a; \
             not { $a isa marriage-id; }; delete has $a of $r;"
        );
        assert_eq!(
            body(&unlink_query(&selector)),
            "match $r isa! marriage, has marriage-id == $id; $r links ($role: $x); \
             delete links ($role: $x) of $r;"
        );
        let link = link_query(&selector, &players(&marriage));
        assert_eq!(
            body(&link),
            "match $p0 isa person, has person-id == $i0; $p1 isa person, has person-id == $i1; \
             $r isa! marriage, has marriage-id == $id; insert $r links (spouses: $p0, spouses: $p1);"
        );
        assert_eq!(
            link.bindings(),
            [
                ("i0".to_owned(), text("ada")),
                ("i1".to_owned(), text("bob")),
                ("id".to_owned(), text("m1")),
            ]
        );
    }

    #[test]
    fn a_player_is_looked_for_by_its_bound_id() {
        let (player, id) = players(&employment()).remove(1);
        let query = player_query(&player, &id);
        assert_eq!(
            body(&query),
            "match $q isa company, has company-id == $id; reduce $c = count;"
        );
        assert_eq!(query.bindings(), [("id".to_owned(), text("acme"))]);
    }

    #[test]
    fn a_relation_with_no_player_is_refused_before_any_text_is_built() {
        let nobody = Marriage {
            spouses: BTreeSet::new(),
            ..marriage()
        };
        let refused = players_named::<Marriage>(&pairs_of(&nobody)).expect_err("no player");
        assert!(
            matches!(
                refused,
                TypeqlError::NoPlayers {
                    relation: "marriage"
                }
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn each_identity_refuses_the_relation_that_has_the_other() {
        let by_key = by_key::<Employment>(&text("e1"), Deleted::Hidden).expect_err("no key");
        assert!(
            matches!(
                &by_key,
                TypeqlError::InvalidModel {
                    entity: "employment",
                    ..
                }
            ),
            "{by_key:?}"
        );
        let pairs = [("spouses".to_owned(), text("ada"))];
        let by_players =
            keyless_by_players::<Marriage>(&pairs, Deleted::Hidden).expect_err("keyed");
        assert!(
            matches!(
                &by_players,
                TypeqlError::InvalidModel {
                    entity: "marriage",
                    ..
                }
            ),
            "{by_players:?}"
        );
    }

    /// A soft-deletable entity.
    #[derive(Entity)]
    #[entity(soft_delete, plays(Membership::member, Sponsorship::sponsored))]
    struct Member {
        #[entity(id)]
        id: String,
    }

    /// An entity that is only ever removed.
    #[derive(Entity)]
    #[entity(plays(Membership::club, Sponsorship::sponsor))]
    struct Club {
        #[entity(id)]
        id: String,
    }

    /// Not soft-deletable itself, with a player that is.
    #[derive(Relation)]
    struct Sponsorship {
        #[relation(role(Member))]
        sponsored: String,
        #[relation(role(Club))]
        sponsor: String,
    }

    /// A soft-deletable relation, one of whose players is soft-deletable too.
    #[derive(Relation, Debug, PartialEq)]
    #[relation(soft_delete)]
    struct Membership {
        #[relation(id)]
        id: String,
        #[relation(role(Member))]
        member: String,
        #[relation(role(Club))]
        club: String,
        rank: Option<i64>,
    }

    const LIVE_MEMBERSHIP: &str = "not { $r has membership-deleted-at $_; }; \
         not { $r links ($d_r); $d_r has member-deleted-at $_; };";

    #[test]
    fn a_soft_deletable_relation_declares_its_marker_after_what_it_owns() {
        let query = define_query::<Membership>().expect("definable");
        assert_eq!(
            body(&query),
            "define\n\
             attribute membership-id, value string;\n\
             attribute membership-rank, value integer;\n\
             attribute membership-deleted-at, value datetime-tz;\n\
             relation membership, relates member @card(1..1), relates club @card(1..1), \
             owns membership-id @key, owns membership-rank @card(0..1), \
             owns membership-deleted-at @card(0..1);"
        );
        assert_eq!(
            <Membership as TypeqlRelation>::SOFT_DELETE.player_markers(),
            ["member-deleted-at"]
        );
    }

    #[test]
    fn a_default_read_leaves_out_a_deleted_relation_and_one_a_deleted_entity_plays_in() {
        let every = everything::<Membership>(Deleted::Hidden).expect("selectable");
        assert_eq!(
            body(&count_query(&every)),
            format!("match $r isa! membership; {LIVE_MEMBERSHIP} reduce $c = count;")
        );
        let one = by_key::<Membership>(&text("m1"), Deleted::Hidden).expect("selectable");
        assert_eq!(
            body(&owned_query(&one)),
            format!(
                "match $r isa! membership, has membership-id == $id; {LIVE_MEMBERSHIP} \
                 $r has $a; select $r, $a;"
            )
        );
        let of = by_player::<Membership>("member", &text("ada"), Deleted::Hidden).expect("a role");
        assert_eq!(
            body(&count_query(&of)),
            format!(
                "match $q isa member, has member-id == $id; $r isa! membership, \
                 links (member: $q); {LIVE_MEMBERSHIP} reduce $c = count;"
            )
        );
    }

    #[test]
    fn a_relation_whose_player_alone_is_soft_deletable_is_hidden_with_it() {
        let every = everything::<Sponsorship>(Deleted::Hidden).expect("selectable");
        assert_eq!(
            body(&count_query(&every)),
            "match $r isa! sponsorship; \
             not { $r links ($d_r); $d_r has member-deleted-at $_; }; reduce $c = count;"
        );
        let refused = everything::<Sponsorship>(Deleted::Only).expect_err("no marker");
        assert!(
            matches!(
                refused,
                TypeqlError::NotSoftDeletable {
                    entity: "sponsorship"
                }
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn a_read_with_or_of_only_the_deleted_relations_says_so() {
        let with = everything::<Membership>(Deleted::Included).expect("selectable");
        assert_eq!(
            body(&count_query(&with)),
            "match $r isa! membership; reduce $c = count;"
        );
        let only = everything::<Membership>(Deleted::Only).expect("selectable");
        assert_eq!(
            body(&count_query(&only)),
            "match $r isa! membership; $r has membership-deleted-at $_; reduce $c = count;"
        );
    }

    #[test]
    fn a_relation_is_soft_deleted_once_and_restored_by_taking_its_marker() {
        let at = DateTime::from_timestamp(1_700_000_000, 0).expect("a moment");
        let one = by_key::<Membership>(&text("m1"), Deleted::Included).expect("selectable");
        let live = unmarked_of::<Membership>(&one).expect("soft-deletable");
        let mark = mark_query::<Membership>(&live, at).expect("markable");
        assert_eq!(
            body(&mark),
            "match $r isa! membership, has membership-id == $id; \
             not { $r has membership-deleted-at $_; }; \
             insert $r has membership-deleted-at == $at;"
        );
        assert_eq!(
            mark.bindings(),
            [
                ("id".to_owned(), text("m1")),
                ("at".to_owned(), Value::DatetimeTz(at.fixed_offset())),
            ]
        );
        assert_eq!(
            body(&unmark_query::<Membership>(&one).expect("restorable")),
            "match $r isa! membership, has membership-id == $id; \
             $r has membership-deleted-at $d; delete has $d of $r;"
        );
        assert_eq!(
            body(&disown_query::<Membership>(&one).expect("updatable")),
            "match $r isa! membership, has membership-id == $id; $r has $a; \
             not { $a isa membership-id; }; not { $a isa membership-deleted-at; }; \
             delete has $a of $r;"
        );
        let refused = unmark_query::<Marriage>(&one).expect_err("no marker");
        assert!(
            matches!(
                refused,
                TypeqlError::NotSoftDeletable { entity: "marriage" }
            ),
            "{refused:?}"
        );
    }

    fn relation(instance: &str) -> (String, Concept) {
        let relation = Concept::Relation {
            label: "employment".to_owned(),
            instance: instance.to_owned(),
        };
        ("r".to_owned(), relation)
    }

    fn linked(instance: &str, role: &str, key: &str, id: &str) -> Row {
        let role = Concept::Type {
            label: format!("employment:{role}"),
        };
        let key = Concept::Attribute {
            label: key.to_owned(),
            value: text(id),
        };
        Row::new(vec![
            relation(instance),
            ("role".to_owned(), role),
            ("k".to_owned(), key),
        ])
    }

    fn owning(instance: &str, label: &str, value: Value) -> Row {
        let attribute = Concept::Attribute {
            label: label.to_owned(),
            value,
        };
        Row::new(vec![relation(instance), ("a".to_owned(), attribute)])
    }

    #[test]
    fn rows_are_grouped_by_the_instance_they_are_about_and_decoded() {
        let linked = [
            linked("0x1", "employee", "person-id", "ada"),
            linked("0x2", "employee", "person-id", "ada"),
            linked("0x1", "witnesses", "person-id", "bob"),
            linked("0x1", "hirer", "company-id", "acme"),
            linked("0x2", "hirer", "company-id", "initech"),
        ];
        let owned = [
            owning("0x2", "employment-since", Value::Integer(1850)),
            owning("0x1", "employment-since", Value::Integer(1843)),
            owning("0x1", "employment-notes", text(HOSTILE)),
        ];

        let read: Vec<Employment> = instances(&linked, &owned)
            .expect("grouped")
            .into_iter()
            .map(|parts| decoded(parts, &Sealer::default()))
            .collect::<TypeqlResult<_>>()
            .expect("decoded");

        let second = Employment {
            employee: "ada".to_owned(),
            employer: "initech".to_owned(),
            witnesses: BTreeSet::new(),
            since: 1850,
            notes: BTreeSet::new(),
        };
        assert_eq!(read, [employment(), second]);
    }

    #[test]
    fn a_row_that_names_no_relation_or_no_role_is_an_unexpected_answer() {
        let no_relation = Row::new(vec![("k".to_owned(), Concept::None)]);
        let refused = instances(&[no_relation], &[]).expect_err("no relation");
        assert!(
            matches!(refused, TypeqlError::UnexpectedAnswer { .. }),
            "{refused:?}"
        );
        let key = Concept::Attribute {
            label: "person-id".to_owned(),
            value: text("ada"),
        };
        let no_role = Row::new(vec![relation("0x1"), ("k".to_owned(), key)]);
        let refused = instances(&[no_role], &[]).expect_err("no role");
        assert!(
            matches!(refused, TypeqlError::UnexpectedAnswer { .. }),
            "{refused:?}"
        );
    }

    #[test]
    fn parts_that_are_not_the_model_are_a_decode_error_naming_the_relation() {
        let players = vec![("employee".to_owned(), text("ada"))];
        let refused =
            decoded::<Employment>((players, Vec::new()), &Sealer::default()).expect_err("no hirer");
        assert!(
            matches!(
                refused,
                TypeqlError::Decode {
                    entity: "employment",
                    refusal: DecodeRefusal::NoPlayer { role: "hirer" }
                }
            ),
            "{refused:?}"
        );
    }
}
