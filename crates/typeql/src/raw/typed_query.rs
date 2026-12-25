//! [`TypedQuery`]: a query and the variables its rows hold.

use std::marker::PhantomData;
use std::ops::Deref;

use fundamental_core::model::typeql::{Value, check_label};

use super::{AsQuery, QueryPart, Unchecked};
use crate::{Query, TypeqlError, TypeqlResult};

/// A [`Query`] that knows, as the type `S`, which variables its rows hold.
///
/// `typeql!` makes one: the text is checked by TypeDB's grammar where it is written, every
/// `{Type}` is the label the model declares, and every `{value}` is bound, never written into
/// the text. `S` is a type the macro declares for the query's last `select` or `reduce`, so
/// that a `#[derive(TypeqlRow)]` struct naming another variable does not compile; it is
/// [`Unchecked`] when the query ends in neither.
///
/// ```
/// use fundamental_core::model::typeql::Value;
/// use fundamental_typeql::{QueryPart, TypedQuery, Unchecked};
///
/// let query: TypedQuery<Unchecked> = TypedQuery::from_parts(&[
///     QueryPart::Text("match $p isa "),
///     QueryPart::Label("person"),
///     QueryPart::Text(", has name == $bound_0;"),
/// ])
/// .bind("bound_0", Value::String("Ada".to_owned()));
///
/// assert_eq!(
///     query.to_typeql(),
///     "given $bound_0: string;\nmatch $p isa person, has name == $bound_0;"
/// );
/// ```
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct TypedQuery<S = Unchecked> {
    query: Query,
    /// The first label that cannot be one, with why: the query is refused when it is run.
    refused: Option<String>,
    /// The variables of its last `select` or `reduce`, in the order written.
    selection: Option<&'static [&'static str]>,
    /// `fn() -> S`, so the selection cannot change the query's auto traits.
    selected: PhantomData<fn() -> S>,
}

impl<S> TypedQuery<S> {
    /// `query`, taken at its word that its rows hold the variables of `S`.
    pub const fn new(query: Query) -> Self {
        Self {
            query,
            refused: None,
            selection: None,
            selected: PhantomData,
        }
    }

    /// The query whose text is `parts`, one after another.
    ///
    /// A [`QueryPart::Label`] that cannot be a TypeQL label is not written: the query is kept,
    /// and refused as a [`TypeqlError::InvalidQuery`] when it is run. The text is read then as
    /// that of [`Query::new`] is: one that compares two literals is refused too.
    pub fn from_parts(parts: &[QueryPart<'_>]) -> Self {
        Self::written(parts, Query::new)
    }

    /// The query whose text is `parts`, which `typeql!` checked where they were written: it
    /// is not read again when it is run.
    #[doc(hidden)]
    pub fn from_checked_parts(parts: &[QueryPart<'_>]) -> Self {
        Self::written(parts, Query::vetted)
    }

    fn written(parts: &[QueryPart<'_>], query: fn(String) -> Query) -> Self {
        let mut body = String::new();
        let mut refused = None;
        for part in parts {
            let (QueryPart::Text(written) | QueryPart::Label(written)) = part;
            let checked = match part {
                QueryPart::Text(_) => Ok(()),
                QueryPart::Label(label) => check_label(label),
            };
            match checked {
                Ok(()) => body.push_str(written),
                Err(refusal) if refused.is_none() => {
                    refused = Some(format!("`{written}` cannot be a label: {refusal}"));
                }
                Err(_) => {}
            }
        }
        Self {
            query: query(body),
            refused,
            selection: None,
            selected: PhantomData,
        }
    }

    /// Binds `value` to the variable `name`, written without its `$`: see [`Query::bind`].
    pub fn bind(mut self, name: impl Into<String>, value: Value) -> Self {
        self.query = self.query.bind(name, value);
        self
    }

    /// Says the query's rows hold `variables`, each written without its `$`, in this order:
    /// the order a tuple is read in.
    pub const fn selecting(mut self, variables: &'static [&'static str]) -> Self {
        self.selection = Some(variables);
        self
    }

    /// The query, without what is known of its rows.
    #[must_use]
    pub fn into_query(self) -> Query {
        self.query
    }
}

impl<S> Deref for TypedQuery<S> {
    type Target = Query;

    fn deref(&self) -> &Query {
        &self.query
    }
}

impl<S> From<TypedQuery<S>> for Query {
    fn from(typed: TypedQuery<S>) -> Self {
        typed.query
    }
}

impl<S> AsQuery for TypedQuery<S> {
    type Selected = S;

    fn selection(&self) -> Option<&'static [&'static str]> {
        self.selection
    }

    fn checked(&self) -> TypeqlResult<&Query> {
        match &self.refused {
            None => Ok(&self.query),
            Some(reason) => Err(TypeqlError::InvalidQuery {
                reason: reason.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;

    use super::*;

    #[test]
    fn the_parts_are_the_text_in_order() {
        let query: TypedQuery = TypedQuery::from_parts(&[
            QueryPart::Text("match $p isa "),
            QueryPart::Label("person"),
            QueryPart::Text(";"),
        ]);
        assert_eq!(query.body(), "match $p isa person;");
        assert_eq!(query.checked().expect("checked").body(), query.body());
    }

    #[test]
    fn a_label_typeql_cannot_name_is_refused_when_the_query_is_run() {
        let query: TypedQuery =
            TypedQuery::from_parts(&[QueryPart::Label("person; delete $p"), QueryPart::Text(";")]);
        assert!(!query.body().contains("delete"));
        let refused = query.checked().expect_err("refused");
        assert_eq!(refused.error_code(), "TYPEQL_021");
        assert!(
            matches!(&refused, TypeqlError::InvalidQuery { reason } if reason.contains("person; delete $p")),
            "{refused:?}"
        );
    }

    #[test]
    fn parts_put_together_by_hand_are_read_and_those_the_macro_checked_are_not() {
        let parts = [QueryPart::Text("match 1 == 0;")];
        let by_hand: TypedQuery = TypedQuery::from_parts(&parts);
        assert!(by_hand.refusal().is_some());
        assert!(
            by_hand
                .bind("a", Value::Integer(1))
                .into_query()
                .refusal()
                .is_some()
        );
        // The macro refuses this text; it shows the text it passed is not parsed again.
        let checked: TypedQuery = TypedQuery::from_checked_parts(&parts);
        assert_eq!(checked.refusal(), None);
        let taken: TypedQuery = TypedQuery::new(Query::new("match 1 == 0;"));
        assert!(taken.refusal().is_some());
    }

    #[test]
    fn a_bound_value_travels_beside_the_text() {
        let query: TypedQuery =
            TypedQuery::new(Query::new("match $n == $v;")).bind("v", Value::Integer(3));
        assert_eq!(query.bindings(), [("v".to_owned(), Value::Integer(3))]);
        let plain: Query = query.into();
        assert_eq!(plain.to_typeql(), "given $v: integer;\nmatch $n == $v;");
    }
}
