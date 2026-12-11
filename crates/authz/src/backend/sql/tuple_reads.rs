//! The tuple model's reads: how each read of [`RelationTupleRow`]s is keyed and filtered, and how
//! the rows it returns become tuples.
//!
//! The SQL store, its transaction view and the memory store all read through here, so none of
//! them can key a read or decode its rows differently.

use fundamental_core::model::SqlDb;
use fundamental_db::{Filter, QueryBuilder};

use super::relation_tuple_row::RelationTupleRow;
use crate::backend::columns;
use crate::error::AuthzError;
use crate::schema::{NamespaceName, RelationName};
use crate::tuple::{DirectEdge, ObjectRef, RelationTuple, SubjectRef};

/// The point lookup of one exact edge, keyed as a write keys it.
pub(crate) fn edge_query(
    object: &ObjectRef,
    relation: &RelationName,
    subject: &SubjectRef,
) -> QueryBuilder<RelationTupleRow, SqlDb> {
    let key = RelationTuple::new(object.clone(), relation.clone(), subject.clone())
        .key()
        .as_str()
        .to_string();
    QueryBuilder::<RelationTupleRow, SqlDb>::new()
        .filter(Filter::eq(columns::TUPLE_KEY, key))
        .limit(1)
}

/// The edge an [`edge_query`] found, if it found one.
pub(crate) fn edge_of(tuples: Vec<RelationTuple>) -> Option<DirectEdge> {
    tuples
        .into_iter()
        .next()
        .map(|tuple| DirectEdge::from_caveat(tuple.caveat))
}

/// The userset edges stored on `object#relation`.
pub(crate) fn usersets_query(
    object: &ObjectRef,
    relation: &RelationName,
    limit: usize,
) -> QueryBuilder<RelationTupleRow, SqlDb> {
    all_query(object, relation, limit).filter(Filter::ne(columns::SUBJECT_RELATION, ""))
}

/// Every edge stored on `object#relation`.
pub(crate) fn all_query(
    object: &ObjectRef,
    relation: &RelationName,
    limit: usize,
) -> QueryBuilder<RelationTupleRow, SqlDb> {
    QueryBuilder::<RelationTupleRow, SqlDb>::new()
        .filter(Filter::eq(columns::OBJECT_NS, object.namespace.as_str()))
        .filter(Filter::eq(columns::OBJECT_ID, object.id.as_str()))
        .filter(Filter::eq(columns::RELATION, relation.as_str()))
        .limit(limit as u64)
}

/// The tuples naming `subject` directly, optionally narrowed.
pub(crate) fn by_subject_query(
    subject: &SubjectRef,
    object_namespace: Option<&NamespaceName>,
    relation: Option<&RelationName>,
    limit: usize,
) -> QueryBuilder<RelationTupleRow, SqlDb> {
    let subject_relation = subject
        .relation
        .as_ref()
        .map(RelationName::as_str)
        .unwrap_or("");
    let mut builder = QueryBuilder::<RelationTupleRow, SqlDb>::new()
        .filter(Filter::eq(
            columns::SUBJECT_NS,
            subject.object.namespace.as_str(),
        ))
        .filter(Filter::eq(columns::SUBJECT_ID, subject.object.id.as_str()))
        .filter(Filter::eq(columns::SUBJECT_RELATION, subject_relation));
    if let Some(namespace) = object_namespace {
        builder = builder.filter(Filter::eq(columns::OBJECT_NS, namespace.as_str()));
    }
    if let Some(relation) = relation {
        builder = builder.filter(Filter::eq(columns::RELATION, relation.as_str()));
    }
    builder.limit(limit as u64)
}

/// The tuples a read's rows hold: the one place stored rows become tuples.
///
/// # Errors
///
/// [`AuthzError::StorageDecode`] if a row does not decode.
pub(crate) fn tuples_of(rows: Vec<RelationTupleRow>) -> Result<Vec<RelationTuple>, AuthzError> {
    rows.into_iter().map(RelationTupleRow::into_tuple).collect()
}
