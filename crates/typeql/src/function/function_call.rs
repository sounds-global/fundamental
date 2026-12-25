//! [`FunctionCall`]: one call of a schema function, as a query of its own.

use fundamental_core::model::typeql::{Value, check_label};

use crate::{Query, QueryExecutor, TypedQuery, TypeqlError, TypeqlResult, TypeqlTuple, Unchecked};

/// The variables a call's answers are read from, in order.
static ANSWERS: [&str; 8] = ["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7"];

/// One call of a schema function, run as a query of its own: what the function that
/// `#[typeql::function]` generates is made of.
///
/// Every argument is bound, never written into the text. A value is handed over as it is; an
/// attribute and an entity are matched first, since a function takes the instance.
///
/// ```
/// use fundamental_core::model::typeql::Value;
/// use fundamental_typeql::FunctionCall;
///
/// let call = FunctionCall::new("colleagues")
///     .entity("person", Some("person-id"), Value::String("ada".to_owned()));
/// assert_eq!(
///     call.query(1, true)?.to_typeql(),
///     "given $v0: string;\n\
///      match\n  $a0 isa person, has person-id == $v0;\n  let $r0 in colleagues($a0);\n\
///      select $r0;"
/// );
/// # Ok::<(), fundamental_typeql::TypeqlError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
#[must_use = "a call does nothing until it is run"]
pub struct FunctionCall {
    name: &'static str,
    /// What is matched before the call, one statement per attribute or entity argument.
    matched: Vec<String>,
    /// The arguments as the call writes them: `$v0`, `$a1`.
    arguments: Vec<String>,
    bound: Vec<(String, Value)>,
    /// The first argument that cannot be handed over, and why.
    refused: Option<String>,
}

impl FunctionCall {
    /// A call of the function `name`, with no argument yet.
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            matched: Vec::new(),
            arguments: Vec::new(),
            bound: Vec::new(),
            refused: None,
        }
    }

    /// Adds `value` as the next argument, bound.
    pub fn value(mut self, value: Value) -> Self {
        let index = self.arguments.len();
        self.bound.push((format!("v{index}"), value));
        self.arguments.push(format!("$v{index}"));
        self
    }

    /// Adds, as the next argument, the attribute of type `label` that holds `value`.
    pub fn attribute(mut self, label: &'static str, value: Value) -> Self {
        let index = self.arguments.len();
        self.check(label);
        self.matched
            .push(format!("$a{index} isa {label}; $a{index} == $v{index};"));
        self.bound.push((format!("v{index}"), value));
        self.arguments.push(format!("$a{index}"));
        self
    }

    /// Adds, as the next argument, the entity of type `label` whose `key` attribute holds
    /// `id`. An entity type with no key cannot be an argument: the call is refused when run.
    pub fn entity(mut self, label: &'static str, key: Option<&'static str>, id: Value) -> Self {
        let index = self.arguments.len();
        self.check(label);
        match key {
            Some(key) => {
                self.check(key);
                self.matched
                    .push(format!("$a{index} isa {label}, has {key} == $v{index};"));
            }
            None => {
                self.refused.get_or_insert_with(|| {
                    format!("`{label}` has no key attribute to be matched by")
                });
            }
        }
        self.bound.push((format!("v{index}"), id));
        self.arguments.push(format!("$a{index}"));
        self
    }

    fn check(&mut self, label: &str) {
        if let Err(refusal) = check_label(label) {
            self.refused
                .get_or_insert_with(|| format!("`{label}` cannot be a label: {refusal}"));
        }
    }

    /// The query that makes the call and selects its `answers` answers as `$r0`, `$r1`, …:
    /// `let … in` for a `stream` function, `let … =` for one that answers once.
    ///
    /// # Errors
    /// [`TypeqlError::InvalidQuery`] when an argument cannot be handed over, or `answers` is
    /// none or more than eight.
    pub fn query(&self, answers: usize, stream: bool) -> TypeqlResult<Query> {
        if let Some(reason) = &self.refused {
            return Err(TypeqlError::InvalidQuery {
                reason: reason.clone(),
            });
        }
        let Some(read) = ANSWERS.get(..answers).filter(|read| !read.is_empty()) else {
            return Err(TypeqlError::InvalidQuery {
                reason: format!("a function answers one to eight values, not {answers}"),
            });
        };
        let assigned: Vec<String> = read.iter().map(|name| format!("${name}")).collect();
        let assigned = assigned.join(", ");
        let mut body = String::from("match\n");
        for statement in &self.matched {
            body.push_str(&format!("  {statement}\n"));
        }
        body.push_str(&format!(
            "  let {assigned} {} {}({});\nselect {assigned};",
            if stream { "in" } else { "=" },
            self.name,
            self.arguments.join(", ")
        ));
        // Every other word of the text is this crate's; a name that is one label adds none.
        let query = match check_label(self.name) {
            Ok(()) => Query::vetted(body),
            Err(_) => Query::new(body),
        };
        Ok(self
            .bound
            .iter()
            .cloned()
            .fold(query, |query, (name, value)| query.bind(name, value)))
    }

    /// Runs the call of a function that answers every match, and reads each answer.
    ///
    /// # Errors
    /// What [`query`](Self::query) refuses, what running the query refuses, and what reading
    /// a row into `T` refuses.
    pub async fn stream<T, K>(self, on: &impl QueryExecutor) -> TypeqlResult<Vec<T>>
    where
        T: TypeqlTuple<K>,
    {
        self.run(on, true).await
    }

    /// Runs the call of a function that answers once, and reads the answer if there is one.
    ///
    /// # Errors
    /// As [`stream`](Self::stream).
    pub async fn first<T, K>(self, on: &impl QueryExecutor) -> TypeqlResult<Option<T>>
    where
        T: TypeqlTuple<K>,
    {
        Ok(self.run(on, false).await?.into_iter().next())
    }

    /// Runs the call of a function that answers once, and reads the answer.
    ///
    /// # Errors
    /// As [`stream`](Self::stream), and [`TypeqlError::UnexpectedAnswer`] when the function
    /// answered nothing: declare it to return an `Option` when it may.
    pub async fn single<T, K>(self, on: &impl QueryExecutor) -> TypeqlResult<T>
    where
        T: TypeqlTuple<K>,
    {
        self.first(on).await?.ok_or(TypeqlError::UnexpectedAnswer {
            expected: "an answer from a function that does not return an `Option`",
        })
    }

    async fn run<T, K>(self, on: &impl QueryExecutor, stream: bool) -> TypeqlResult<Vec<T>>
    where
        T: TypeqlTuple<K>,
    {
        let query = self.query(T::ARITY, stream)?;
        let read = ANSWERS.get(..T::ARITY).unwrap_or(&ANSWERS[..]);
        let typed: TypedQuery<Unchecked> = TypedQuery::new(query).selecting(read);
        on.query(&typed).tuples().await
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;

    use super::*;

    fn text(text: &str) -> Value {
        Value::String(text.to_owned())
    }

    fn parsed(query: &Query) -> String {
        let written = query.to_typeql();
        typeql::parse_query(&written)
            .unwrap_or_else(|error| panic!("not TypeQL:\n{written}\n{error}"));
        written
    }

    #[test]
    fn a_stream_is_called_with_in_and_one_answer_with_equals() {
        let many = FunctionCall::new("names").query(2, true).expect("a query");
        assert_eq!(
            parsed(&many),
            "match\n  let $r0, $r1 in names();\nselect $r0, $r1;"
        );
        let one = FunctionCall::new("head_count")
            .query(1, false)
            .expect("a query");
        assert_eq!(
            parsed(&one),
            "match\n  let $r0 = head_count();\nselect $r0;"
        );
    }

    #[test]
    fn a_value_is_bound_and_an_attribute_and_an_entity_are_matched_first() {
        let call = FunctionCall::new("f")
            .value(Value::Integer(3))
            .attribute("email", text("ada@example.com"))
            .entity("person", Some("person-id"), text("ada"));
        let query = call.query(1, true).expect("a query");
        assert_eq!(
            parsed(&query),
            "given $v0: integer, $v1: string, $v2: string;\n\
             match\n  $a1 isa email; $a1 == $v1;\n  \
             $a2 isa person, has person-id == $v2;\n  \
             let $r0 in f($v0, $a1, $a2);\nselect $r0;"
        );
    }

    #[test]
    fn an_entity_with_no_key_and_a_label_that_is_none_are_refused() {
        for call in [
            FunctionCall::new("f").entity("person", None, text("ada")),
            FunctionCall::new("f").attribute("e; delete $x", text("ada")),
        ] {
            let refused = call.query(1, true).expect_err("refused");
            assert_eq!(refused.error_code(), "TYPEQL_021");
        }
    }

    #[test]
    fn no_answer_and_more_than_eight_are_refused() {
        for answers in [0, 9] {
            let refused = FunctionCall::new("f")
                .query(answers, true)
                .expect_err("refused");
            assert_eq!(refused.error_code(), "TYPEQL_021");
        }
    }
}
