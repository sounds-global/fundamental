//! [`in_key_order`]: the order tuple writes and deletes take their locks in.

use std::collections::BTreeMap;

use crate::tuple::{RelationTuple, TupleKey};

/// `tuples` in ascending [`TupleKey`] order, each key once and as given last.
///
/// The one order every tuple lock is taken in, so no two can deadlock.
pub(crate) fn in_key_order(tuples: &[RelationTuple]) -> impl Iterator<Item = &RelationTuple> {
    tuples
        .iter()
        .map(|tuple| (tuple.key(), tuple))
        .collect::<BTreeMap<TupleKey, &RelationTuple>>()
        .into_values()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{CaveatName, NamespaceName, RelationName};
    use crate::tuple::{CanonicalId, Caveat, CaveatContext, ObjectRef, SubjectRef};

    fn tuple(object: &str) -> RelationTuple {
        let ns = |n: &str| NamespaceName::new(n).expect("valid namespace");
        let id = |i: &str| CanonicalId::new(i).expect("valid id");
        RelationTuple::new(
            ObjectRef::new(ns("team"), id(object)),
            RelationName::new("member").expect("valid relation"),
            SubjectRef::leaf(ns("user"), id("alice")),
        )
    }

    #[test]
    fn writes_and_revocations_take_their_locks_in_key_order() {
        let given = [tuple("c"), tuple("a"), tuple("b")];
        let keys: Vec<TupleKey> = in_key_order(&given).map(RelationTuple::key).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
        assert_eq!(keys.len(), 3);
    }

    #[test]
    fn a_tuple_given_twice_is_taken_once_as_given_last() {
        let caveated = tuple("a").with_caveat(Caveat::new(
            CaveatName::new("on_duty").expect("valid caveat"),
            CaveatContext::new(),
        ));
        let given = [tuple("a"), caveated.clone()];
        let taken: Vec<&RelationTuple> = in_key_order(&given).collect();
        assert_eq!(taken, vec![&caveated]);
    }
}
