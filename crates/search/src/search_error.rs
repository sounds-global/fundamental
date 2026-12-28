use fundamental_macros::Error;

/// Why an index could not do what was asked; never holds a key, the words searched for or a
/// document's text.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SearchError {
    /// A kind's name, or one of its fields, cannot be declared.
    #[error(
        code = "SEARCH_001",
        message = "The search settings are not valid",
        developer_message = "the search kind {kind:?} cannot be declared: {problem}",
        status = 500
    )]
    InvalidKind {
        /// The kind's name.
        kind: String,
        /// What is wrong with it.
        problem: String,
    },

    /// No kind of that name was declared.
    #[error(
        code = "SEARCH_002",
        message = "The search could not be done",
        developer_message = "the search kind {kind:?} was not declared",
        status = 500
    )]
    UnknownKind {
        /// The name asked for.
        kind: String,
    },

    /// The kind was declared without that search field.
    #[error(
        code = "SEARCH_003",
        message = "The search could not be done",
        developer_message = "the search kind {kind:?} was declared without the search field {field:?}",
        status = 500
    )]
    UnknownSearchField {
        /// The kind's name.
        kind: String,
        /// The field asked for.
        field: String,
    },

    /// The kind was declared without that filter field.
    #[error(
        code = "SEARCH_004",
        message = "The search could not be done",
        developer_message = "the search kind {kind:?} was declared without the filter field {field:?}",
        status = 500
    )]
    UnknownFilterField {
        /// The kind's name.
        kind: String,
        /// The field asked for.
        field: String,
    },

    /// The words to search for are too long.
    #[error(
        code = "SEARCH_005",
        message = "Search for at most {max} bytes of text",
        developer_message = "the words are {actual} bytes long, over the {max} a search takes",
        status = 400
    )]
    WordsTooLong {
        /// The most bytes a search takes.
        max: usize,
        /// The bytes it was given.
        actual: usize,
    },

    /// The lifetime of the tenant key is over; a new one can be minted.
    #[error(
        code = "SEARCH_006",
        message = "This search has expired. Load the page again",
        developer_message = "the tenant key has expired",
        status = 401
    )]
    KeyExpired,

    /// The index did not mint that tenant key.
    #[error(
        code = "SEARCH_007",
        message = "The search was refused",
        developer_message = "the index does not know the tenant key",
        status = 403
    )]
    KeyRefused,
}

#[cfg(test)]
mod tests {
    use super::SearchError;
    use fundamental_core::Error as _;

    #[test]
    fn every_variant_carries_its_own_code_and_status() {
        let (kind, field) = (|| "article".to_owned(), || "title".to_owned());
        let cases = [
            (
                SearchError::InvalidKind {
                    kind: kind(),
                    problem: String::new(),
                },
                "SEARCH_001",
                500,
            ),
            (SearchError::UnknownKind { kind: kind() }, "SEARCH_002", 500),
            (
                SearchError::UnknownSearchField {
                    kind: kind(),
                    field: field(),
                },
                "SEARCH_003",
                500,
            ),
            (
                SearchError::UnknownFilterField {
                    kind: kind(),
                    field: field(),
                },
                "SEARCH_004",
                500,
            ),
            (
                SearchError::WordsTooLong { max: 1, actual: 2 },
                "SEARCH_005",
                400,
            ),
            (SearchError::KeyExpired, "SEARCH_006", 401),
            (SearchError::KeyRefused, "SEARCH_007", 403),
        ];
        for (error, code, status) in cases {
            assert_eq!(error.error_code(), code);
            assert_eq!(error.http_status_code(), status, "{code}");
            assert!(!error.is_retryable(), "{code}");
        }
    }
}
