/// The values one address of a page takes for the captures of its route template, in path order.
///
/// A page whose template captures part of its address (`/users/{id}`, `/docs/{*rest}`) lists one
/// of these for each address a static export writes, through
/// [`Route::static_params`](crate::Route::static_params). A catch-all's value is the rest of the
/// path, slashes included.
///
/// ```
/// # extern crate fundamental_server;
/// use fundamental_server::StaticParams;
///
/// let one: StaticParams = "7".into();
/// assert_eq!(one.values(), ["7"]);
/// let two: StaticParams = ["acme", "guides/money"].into();
/// assert_eq!(two.values(), ["acme", "guides/money"]);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StaticParams {
    values: Vec<String>,
}

impl StaticParams {
    /// The values, in the order the template captures them.
    #[must_use]
    pub fn values(&self) -> &[String] {
        &self.values
    }
}

impl From<&str> for StaticParams {
    fn from(value: &str) -> Self {
        Self {
            values: vec![value.to_owned()],
        }
    }
}

impl From<String> for StaticParams {
    fn from(value: String) -> Self {
        Self {
            values: vec![value],
        }
    }
}

impl<T: Into<String>, const N: usize> From<[T; N]> for StaticParams {
    fn from(values: [T; N]) -> Self {
        Self {
            values: values.into_iter().map(Into::into).collect(),
        }
    }
}

impl<T: Into<String>> From<Vec<T>> for StaticParams {
    fn from(values: Vec<T>) -> Self {
        Self {
            values: values.into_iter().map(Into::into).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::StaticParams;

    #[test]
    fn one_value_fills_one_capture() {
        assert_eq!(StaticParams::from("7").values(), ["7"]);
        assert_eq!(StaticParams::from("7".to_owned()).values(), ["7"]);
    }

    #[test]
    fn several_values_keep_their_order() {
        assert_eq!(StaticParams::from(["a", "b"]).values(), ["a", "b"]);
        assert_eq!(
            StaticParams::from(vec!["a".to_owned(), "b".to_owned()]).values(),
            ["a", "b"]
        );
    }

    #[test]
    fn no_value_is_no_capture() {
        assert!(StaticParams::from(Vec::<String>::new()).values().is_empty());
    }
}
