//! [`Query`]: TypeQL text and the values bound to it.

use fundamental_core::model::typeql::Value;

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
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    body: String,
    bindings: Vec<(String, Value)>,
}

impl Query {
    /// A query of `body`, the TypeQL text without a `given` stage, and no bound value.
    ///
    /// The text is not checked here: a comparison of two literals (`match 1 == 0;`) crashes a
    /// TypeDB 3.15.0 server, and only `typeql!` refuses one, so write a query with it.
    #[must_use]
    pub fn new(body: impl Into<String>) -> Self {
        Self {
            body: body.into(),
            bindings: Vec::new(),
        }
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
    fn a_name_that_is_no_identifier_is_pointed_out() {
        for name in ["", "1st", "a b", "a;b", "a-b", "$a"] {
            let query = Query::new("match $p isa person;").bind(name, Value::Integer(1));
            assert_eq!(query.invalid_binding(), Some(name), "{name:?}");
        }
        let fine = Query::new("match $p isa person;").bind("v_0", Value::Integer(1));
        assert_eq!(fine.invalid_binding(), None);
    }
}
