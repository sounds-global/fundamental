//! [`Selection`]: the models one answer of a typed query holds.

use fundamental_core::model::typeql::query::{FieldHandle, Queryable, Var};
use fundamental_core::model::typeql::{OwnedValues, RolePlayer, RolePlayers};

use crate::{TypeqlError, TypeqlResult};

/// The models each answer of a typed query holds: the root entity, then each model joined to
/// it with [`with`](crate::EntityQuery::with).
///
/// Implemented for tuples of one to four [`Queryable`] models. A query of the entity alone
/// answers the entity itself and hands its closures the entity's handle; a query with joins
/// answers a tuple and hands its closures a tuple of handles, in the same order.
pub trait Selection: Sized {
    /// What a closure of the query is handed: the root's handle, or a tuple of every handle.
    type Handles;

    /// What the query answers with: the root entity, or a tuple of every model.
    type Output;

    /// The handles, each on the instance selected in its slot.
    fn handles() -> Self::Handles;

    /// Who plays each role of each selected model, in slot order: none for an entity.
    fn players() -> Vec<&'static [RolePlayer]>;

    /// The answer of what was read for each selected instance, in slot order.
    ///
    /// # Errors
    /// [`TypeqlError::Decode`] when what was read for one is not its model, and
    /// [`TypeqlError::UnexpectedAnswer`] when an instance is missing.
    fn from_instances(
        instances: &mut dyn Iterator<Item = (RolePlayers, OwnedValues)>,
    ) -> TypeqlResult<Self::Output>;
}

/// The next instance read, as the model `M`.
fn model<M: Queryable>(
    instances: &mut dyn Iterator<Item = (RolePlayers, OwnedValues)>,
) -> TypeqlResult<M> {
    let (players, owned) = instances.next().ok_or(TypeqlError::UnexpectedAnswer {
        expected: "an instance for every selected model",
    })?;
    M::from_parts(players, owned).map_err(|refusal| TypeqlError::Decode {
        entity: M::LABEL,
        refusal,
    })
}

impl<A: Queryable> Selection for (A,) {
    type Handles = A::Fields;
    type Output = A;

    fn handles() -> A::Fields {
        A::Fields::at(Var::slot(0))
    }

    fn players() -> Vec<&'static [RolePlayer]> {
        vec![A::PLAYERS]
    }

    fn from_instances(
        instances: &mut dyn Iterator<Item = (RolePlayers, OwnedValues)>,
    ) -> TypeqlResult<A> {
        model(instances)
    }
}

macro_rules! selection {
    ($($model:ident in $slot:literal),+) => {
        impl<$($model: Queryable),+> Selection for ($($model,)+) {
            type Handles = ($($model::Fields,)+);
            type Output = ($($model,)+);

            fn handles() -> Self::Handles {
                ($($model::Fields::at(Var::slot($slot)),)+)
            }

            fn players() -> Vec<&'static [RolePlayer]> {
                vec![$($model::PLAYERS),+]
            }

            fn from_instances(
                instances: &mut dyn Iterator<Item = (RolePlayers, OwnedValues)>,
            ) -> TypeqlResult<Self::Output> {
                Ok(($(model::<$model>(instances)?,)+))
            }
        }
    };
}

selection!(A in 0, B in 1);
selection!(A in 0, B in 1, C in 2);
selection!(A in 0, B in 1, C in 2, D in 3);
