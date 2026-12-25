//! [`Query`]: TypeQL text and the values bound to it.

use std::fmt;
use std::sync::OnceLock;

use fundamental_core::model::typeql::Value;
use fundamental_typeql_check::check_query;
use tracing::debug;

/// One TypeQL query: its text, and the values that travel beside the text.
///
/// A value is never written into the text. It is bound to a variable, and the query names the
/// variable where the value belongs:
///
/// ```
/// use fundamental_core::model::typeql::Value;
/// use fundamental_typeql::Query;
///
/// let query = Query::new("match $p isa person, has person-name == $name; select $p;")
///     .bind("name", Value::String("Ada \"the\" $first".to_owned()));
///
/// assert_eq!(
///     query.to_typeql(),
///     "given $name: string;\nmatch $p isa person, has person-name == $name; select $p;"
/// );
/// ```
///
/// # What is refused before it is sent
///
/// A comparison of two literals, such as `1 == 0;`, crashes a TypeDB 3.15.0 server. A query
/// that holds one in a `match` pattern is refused when it is run, with
/// [`TypeqlError::InvalidQuery`](crate::TypeqlError::InvalidQuery), and nothing is sent: the
/// transaction stays open. Bind one side to a variable with `let`, or drop the statement.
/// `typeql!` refuses the same where the query is written.
///
/// ```
/// use fundamental_typeql::{Query, TypeqlError};
/// use fundamental_typeql_memory::MemoryTypedb;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), TypeqlError> {
/// let pool = MemoryTypedb::new()?.pool();
///
/// let refused = pool.query(&Query::new("match 1 == 0;")).await;
/// assert!(matches!(refused, Err(TypeqlError::InvalidQuery { .. })));
///
/// let answered = pool.query(&Query::new("match let $x = 1; $x == 0;")).await?;
/// assert!(answered.into_rows().is_empty());
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Query {
    body: String,
    bindings: Vec<(String, Value)>,
    /// What stops the text from being sent, once it was read: `None` inside when nothing does.
    /// Set from the start for text this crate lowered or `typeql!` checked, so only text
    /// written by hand is ever parsed, and that once.
    refusal: OnceLock<Option<String>>,
}

impl Query {
    /// A query of `body`, the TypeQL text without a `given` stage, and no bound value.
    ///
    /// The text is read once, the first time the query is run: one that compares two literals
    /// (`match 1 == 0;`) is [refused](Self#what-is-refused-before-it-is-sent) and never sent.
    /// Text the grammar does not parse is sent, and the server answers with its syntax error.
    #[must_use]
    pub fn new(body: impl Into<String>) -> Self {
        Self {
            body: body.into(),
            bindings: Vec::new(),
            refusal: OnceLock::new(),
        }
    }

    /// A query of `body` that is not read before it is sent: text this crate lowered from
    /// models and bound values, or text `typeql!` checked where it was written.
    pub(crate) fn vetted(body: impl Into<String>) -> Self {
        Self {
            body: body.into(),
            bindings: Vec::new(),
            refusal: OnceLock::from(None),
        }
    }

    /// What stops the query from being sent, if anything: a comparison of two literals in a
    /// pattern of it. Text written by hand is parsed for it the first time this is asked.
    pub(crate) fn refusal(&self) -> Option<&str> {
        self.refusal
            .get_or_init(|| read(&self.to_typeql()))
            .as_deref()
    }

    /// Binds `value` to the variable `name`, written without its `$`.
    ///
    /// A name that is no plain identifier is refused when the query runs, with
    /// [`TypeqlError::InvalidBinding`](crate::TypeqlError::InvalidBinding).
    #[must_use]
    pub fn bind(mut self, name: impl Into<String>, value: Value) -> Self {
        self.bindings.push((name.into(), value));
        self
    }

    /// The TypeQL text, without the `given` stage that declares the bound variables.
    #[must_use]
    pub fn body(&self) -> &str {
        &self.body
    }

    /// The bound values, each under its variable's name, in the order they were bound.
    #[must_use]
    pub fn bindings(&self) -> &[(String, Value)] {
        &self.bindings
    }

    /// The first bound name that is not a plain identifier, if any: an ASCII letter or `_`,
    /// then ASCII letters, digits and `_`.
    #[must_use]
    pub fn invalid_binding(&self) -> Option<&str> {
        self.bindings
            .iter()
            .map(|(name, _)| name.as_str())
            .find(|name| !is_variable_name(name))
    }

    /// The whole query as a backend sends it: a `given` stage declaring each bound variable
    /// with its value type, then the body. With nothing bound it is the body alone.
    #[must_use]
    pub fn to_typeql(&self) -> String {
        if self.bindings.is_empty() {
            return self.body.clone();
        }
        let declared: Vec<String> = self
            .bindings
            .iter()
            .map(|(name, value)| format!("${name}: {}", value.value_type()))
            .collect();
        format!("given {};\n{}", declared.join(", "), self.body)
    }
}

/// Two queries are equal when they send the same text and the same values.
impl PartialEq for Query {
    fn eq(&self, other: &Self) -> bool {
        self.body == other.body && self.bindings == other.bindings
    }
}

impl fmt::Debug for Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Query")
            .field("body", &self.body)
            .field("bindings", &self.bindings)
            .finish()
    }
}

/// What stops `text` from being sent. Text the grammar refuses is let through: a server
/// parses with the same grammar, refuses it too, and never plans it.
fn read(text: &str) -> Option<String> {
    match typeql::parse_query(text) {
        Ok(parsed) => check_query(&parsed.structure).err(),
        Err(_) => {
            debug!("the query is not TypeQL the grammar parses; the server is left to refuse it");
            None
        }
    }
}

/// Whether `name` can be written after a `$`.
fn is_variable_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_with_nothing_bound_is_its_body() {
        let query = Query::new("match $p isa person;");
        assert_eq!(query.to_typeql(), "match $p isa person;");
        assert!(query.bindings().is_empty());
    }

    #[test]
    fn each_bound_variable_is_declared_with_its_value_type() {
        let query =
            Query::new("insert $p isa person, has person-age == $age, has person-ok == $ok;")
                .bind("age", Value::Integer(36))
                .bind("ok", Value::Boolean(true));
        assert_eq!(
            query.to_typeql(),
            "given $age: integer, $ok: boolean;\n\
             insert $p isa person, has person-age == $age, has person-ok == $ok;"
        );
    }

    #[test]
    fn a_bound_value_never_reaches_the_text() {
        let hostile = "\"; delete $p; #";
        let query = Query::new("match $p isa person, has person-name == $name;")
            .bind("name", Value::String(hostile.to_owned()));
        assert!(!query.to_typeql().contains(hostile));
        assert_eq!(query.bindings()[0].1, Value::String(hostile.to_owned()));
    }

    #[test]
    fn text_written_by_hand_that_compares_two_literals_is_refused() {
        let query = Query::new("match $p isa person; not { 1 == 0; };");
        let refusal = query.refusal().expect("refused");
        assert!(
            refusal.starts_with("`1 == 0` compares two constants"),
            "{refusal}"
        );
        assert_eq!(Query::new("match let $x = 1; $x == 0;").refusal(), None);
    }

    #[test]
    fn a_bound_value_or_a_copy_does_not_make_text_written_by_hand_vetted() {
        let bound = Query::new("match $p has age $a; 1 == 0;").bind("a", Value::Integer(1));
        assert!(bound.refusal().is_some());
        let unread = Query::new("match 1 == 0;");
        assert!(
            unread
                .clone()
                .bind("a", Value::Integer(1))
                .refusal()
                .is_some()
        );
        let read = unread.clone();
        assert!(unread.refusal().is_some());
        assert!(read.refusal().is_some());
    }

    #[test]
    fn a_schema_query_written_by_hand_is_read_for_the_functions_it_declares() {
        let query =
            Query::new("define fun f() -> integer: match 1 == 1; let $x = 1; return first $x;");
        assert!(query.refusal().is_some());
        assert_eq!(Query::new("define entity person;").refusal(), None);
    }

    #[test]
    fn vetted_text_is_never_read_and_stays_vetted_when_bound_or_copied() {
        // No lowering writes this: it shows the text is not parsed.
        let vetted = Query::vetted("match 1 == 0;");
        assert_eq!(vetted.refusal(), None);
        assert_eq!(vetted.clone().bind("a", Value::Integer(1)).refusal(), None);
    }

    #[test]
    fn text_the_grammar_refuses_is_left_to_the_server() {
        assert_eq!(Query::new("match $p isa; 1 == 0;").refusal(), None);
    }

    #[test]
    fn two_queries_of_the_same_text_and_values_are_equal_however_they_were_made() {
        assert_eq!(
            Query::new("match $p isa person;"),
            Query::vetted("match $p isa person;")
        );
        let debug = format!("{:?}", Query::new("match $p isa person;"));
        assert_eq!(
            debug,
            "Query { body: \"match $p isa person;\", bindings: [] }"
        );
    }

    #[test]
    fn a_name_that_is_no_identifier_is_pointed_out() {
        for name in ["", "1st", "a b", "a;b", "a-b", "$a"] {
            let query = Query::new("match $p isa person;").bind(name, Value::Integer(1));
            assert_eq!(query.invalid_binding(), Some(name), "{name:?}");
        }
        let fine = Query::new("match $p isa person;").bind("v_0", Value::Integer(1));
        assert_eq!(fine.invalid_binding(), None);
    }
}
