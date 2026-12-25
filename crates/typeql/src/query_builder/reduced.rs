//! What a `reduce` stage answered, read back as the types a typed query promised.

use fundamental_core::model::typeql::query::{Reduced, Reducer};
use fundamental_core::model::typeql::{DecodeRefusal, Value, ValueRefusal};

use super::instances::value_of;
use super::lowering::REDUCED;
use super::plan::{KEY, Owned, Reduce};
use crate::{Row, TypeqlError, TypeqlResult};

/// How a group's key is read from the value it was answered with.
pub(crate) type ReadKey<K> = fn(Option<Value>) -> Result<K, ValueRefusal>;

/// `reduce` with `reducer` as what it computes.
pub(crate) fn reducing<V>(mut reduce: Reduce, reducer: Reducer<V>) -> Reduce {
    let over = Owned {
        owner: reducer.owner,
        attribute: reducer.attribute,
        optional: reducer.optional,
    };
    reduce.reducer = Some((reducer.kind, over));
    reduce
}

/// The value `row` holds for what `reduce` computed over the entity labelled `entity`.
pub(crate) fn reduced<V: Reduced>(
    row: &Row,
    reduce: &Reduce,
    entity: &'static str,
) -> TypeqlResult<V> {
    V::from_reduced(value_of(row, REDUCED)?).map_err(|refusal| match &reduce.reducer {
        Some((_, over)) => TypeqlError::Decode {
            entity,
            refusal: DecodeRefusal::Value {
                attribute: over.attribute,
                refusal,
            },
        },
        None => TypeqlError::UnexpectedAnswer {
            expected: "a count of zero or more",
        },
    })
}

/// The key of the group `row` answers for, read by `read`.
pub(crate) fn key<K>(
    row: &Row,
    reduce: &Reduce,
    read: ReadKey<K>,
    entity: &'static str,
) -> TypeqlResult<K> {
    let attribute = reduce.key.as_ref().map_or("", |key| key.attribute);
    read(value_of(row, KEY)?).map_err(|refusal| TypeqlError::Decode {
        entity,
        refusal: DecodeRefusal::Value { attribute, refusal },
    })
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::typeql::query::{Field, GroupKey, OptionalField, Var};

    use super::*;
    use crate::Concept;

    fn row(key: Concept, reduced: Concept) -> Row {
        Row::new(vec![("g".to_owned(), key), ("n".to_owned(), reduced)])
    }

    fn stage() -> Concept {
        Concept::Attribute {
            label: "person-stage".to_owned(),
            value: Value::String("live".to_owned()),
        }
    }

    fn by_stage() -> Reduce {
        Reduce {
            key: Some(Owned {
                owner: Var::slot(0),
                attribute: "person-stage",
                optional: false,
            }),
            ..Reduce::default()
        }
    }

    #[test]
    fn a_count_and_its_groups_key_are_read_from_one_row() {
        let row = row(stage(), Concept::Value(Value::Integer(2)));
        let reduce = by_stage();
        assert_eq!(reduced::<u64>(&row, &reduce, "person").expect("a count"), 2);
        let read: ReadKey<String> = Field::<String>::key;
        assert_eq!(key(&row, &reduce, read, "person").expect("a key"), "live");
    }

    #[test]
    fn a_reduction_of_nothing_and_a_group_with_no_key_are_none() {
        let age: OptionalField<u8> = OptionalField::new(Var::slot(0), "person-age");
        let reduce = reducing(by_stage(), age.mean());
        let row = row(Concept::None, Concept::None);
        assert_eq!(
            reduced::<Option<f64>>(&row, &reduce, "person").expect("no mean"),
            None
        );
        let read: ReadKey<Option<String>> = OptionalField::<String>::key;
        assert_eq!(key(&row, &reduce, read, "person").expect("no key"), None);
    }

    #[test]
    fn a_reduced_value_of_another_type_is_a_decode_error_naming_the_field() {
        let age: Field<u8> = Field::new(Var::slot(0), "person-age");
        let reduce = reducing(by_stage(), age.max());
        let row = row(stage(), Concept::Value(Value::Integer(300)));
        let refused = reduced::<Option<u8>>(&row, &reduce, "person").expect_err("too wide");
        assert!(
            matches!(
                refused,
                TypeqlError::Decode {
                    entity: "person",
                    refusal: DecodeRefusal::Value {
                        attribute: "person-age",
                        ..
                    }
                }
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn a_count_that_is_no_count_is_an_unexpected_answer() {
        let row = row(stage(), Concept::None);
        let refused = reduced::<u64>(&row, &by_stage(), "person").expect_err("no count");
        assert!(
            matches!(refused, TypeqlError::UnexpectedAnswer { .. }),
            "{refused:?}"
        );
        let read: ReadKey<String> = Field::<String>::key;
        let no_key = key(&row, &by_stage(), read, "person");
        assert!(no_key.is_ok(), "the key is there: {no_key:?}");
    }
}
