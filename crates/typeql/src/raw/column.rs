//! [`Column`]: a Rust type one variable of a row is read into.

use fundamental_core::model::typeql::query::Queryable;
use fundamental_core::model::typeql::{OwnedField, RolePlayer, Value};

use super::RowReader;
use crate::{Concept, TypeqlError, TypeqlResult};

/// A Rust type one variable of an answer row can be read into.
///
/// - A value type (a `String`, an `i64`, a `#[derive(Attribute)]` newtype, …) reads a variable
///   that holds an attribute or a plain value.
/// - An entity or a relation model reads a variable that holds an instance: the instance's
///   attributes, and a relation's players, are read with it.
/// - An `Option` of either reads a variable a `try` block may leave unbound.
///
/// `K` only tells the three apart and is always inferred: [`Value`] for a value,
/// [`Concept`] for a model, `Option<K>` for an optional one.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be read from a variable of a TypeDB row",
    label = "not a value, a model, or an `Option` of one",
    note = "a row's field is a type a model field can be (`String`, `i64`, `bool`, a \
            `#[derive(Attribute)]` newtype, …), a `#[derive(Entity)]` or `#[derive(Relation)]` \
            model, or an `Option` of one of these"
)]
pub trait Column<K>: Sized {
    /// Who plays each role of the model this column reads, for a relation; empty for an
    /// entity; `None` for a value, which is read from the row alone.
    const PLAYERS: Option<&'static [RolePlayer]>;

    /// The value of `concept`, what the row holds for `variable`.
    ///
    /// # Errors
    /// [`TypeqlError::Column`] when `concept` is not what this type reads,
    /// [`TypeqlError::Decode`] when an instance's attributes are not its model, and
    /// [`TypeqlError::NoKeyManager`] or [`TypeqlError::Sealed`] when an encrypted field of the
    /// model is not opened.
    fn read(reader: &RowReader<'_>, variable: &str, concept: &Concept) -> TypeqlResult<Self>;
}

/// The refusal of `variable`, for `reason`.
pub(super) fn refused(variable: &str, reason: impl Into<String>) -> TypeqlError {
    TypeqlError::Column {
        variable: variable.to_owned(),
        reason: reason.into(),
    }
}

/// What `concept` is, for a refusal.
const fn found(concept: &Concept) -> &'static str {
    match concept {
        Concept::Entity { .. } => "an entity",
        Concept::Relation { .. } => "a relation",
        Concept::Attribute { .. } => "an attribute",
        Concept::Value(_) => "a value",
        Concept::Type { .. } => "a type",
        _ => "nothing",
    }
}

impl<T: OwnedField> Column<Value> for T {
    const PLAYERS: Option<&'static [RolePlayer]> = None;

    fn read(_reader: &RowReader<'_>, variable: &str, concept: &Concept) -> TypeqlResult<Self> {
        let Some(value) = concept.value() else {
            return Err(refused(
                variable,
                format!("it holds {}, and a value is read", found(concept)),
            ));
        };
        T::from_value(value.clone()).map_err(|refusal| refused(variable, refusal.to_string()))
    }
}

impl<M: Queryable> Column<Concept> for M {
    const PLAYERS: Option<&'static [RolePlayer]> = Some(M::PLAYERS);

    fn read(reader: &RowReader<'_>, variable: &str, concept: &Concept) -> TypeqlResult<Self> {
        let Some(instance) = concept.instance() else {
            return Err(refused(
                variable,
                format!("it holds {}, and a `{}` is read", found(concept), M::LABEL),
            ));
        };
        let (players, owned) = reader.instance(variable, instance);
        M::from_parts(players, owned).map_err(|refusal| TypeqlError::decode(M::LABEL, refusal))
    }
}

impl<K, T: Column<K>> Column<Option<K>> for Option<T> {
    const PLAYERS: Option<&'static [RolePlayer]> = T::PLAYERS;

    fn read(reader: &RowReader<'_>, variable: &str, concept: &Concept) -> TypeqlResult<Self> {
        match concept {
            Concept::None => Ok(None),
            held => T::read(reader, variable, held).map(Some),
        }
    }
}
