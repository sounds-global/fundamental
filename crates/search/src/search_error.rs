use fundamental_macros::Error;
use std::io;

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

    /// The engine took a write and then could not do it.
    #[error(
        code = "SEARCH_008",
        message = "The search index could not be changed",
        developer_message = "the engine's task {task} failed with {code:?}",
        status = 500
    )]
    TaskFailed {
        /// The engine's number of the task, which its own log names.
        task: u64,
        /// The engine's code.
        code: String,
    },

    /// The engine refused the key the server writes with.
    #[error(
        code = "SEARCH_009",
        message = "The search could not be done",
        developer_message = "the engine refused the server's key with {code:?}",
        status = 500
    )]
    EngineKeyRefused {
        /// The engine's code.
        code: String,
    },

    /// The engine did not answer, or did not do a write, in time.
    #[error(
        code = "SEARCH_010",
        message = "The search took too long. Try again",
        developer_message = "the engine did not finish in time",
        status = 504,
        retryable
    )]
    EngineTimeout,

    /// The engine's answer is not one it documents, or is too large.
    #[error(
        code = "SEARCH_011",
        message = "The search could not be done",
        developer_message = "the engine's answer cannot be read: {problem}",
        status = 502
    )]
    UnreadableAnswer {
        /// What is wrong with it.
        problem: String,
    },

    /// The engine failed, or has too much to do.
    #[error(
        code = "SEARCH_012",
        message = "The search is not available. Try again",
        developer_message = "the engine answered HTTP {http} with {code:?}",
        status = 503,
        retryable
    )]
    EngineFailed {
        /// The HTTP status.
        http: u16,
        /// The engine's code.
        code: String,
    },

    /// The engine cannot be reached.
    #[error(
        code = "SEARCH_013",
        message = "The search is not available. Try again",
        developer_message = "the engine cannot be reached",
        status = 503,
        retryable
    )]
    EngineUnreachable {
        /// Why not.
        #[source]
        source: io::Error,
    },

    /// The engine refused a request.
    #[error(
        code = "SEARCH_014",
        message = "The search could not be done",
        developer_message = "the engine refused the request: HTTP {http} with {code:?}",
        status = 500
    )]
    EngineRefused {
        /// The HTTP status.
        http: u16,
        /// The engine's code.
        code: String,
    },

    /// The settings of the engine cannot be used.
    #[error(
        code = "SEARCH_015",
        message = "The search settings are not valid",
        developer_message = "the search engine's settings are not valid: {problem}",
        status = 500
    )]
    InvalidSettings {
        /// What is wrong with them; never a value of theirs.
        problem: &'static str,
    },

    /// No source of documents was registered for the kind.
    #[error(
        code = "SEARCH_016",
        message = "The search index could not be changed",
        developer_message = "the search kind {kind:?} has no document source",
        status = 500
    )]
    UnknownSource {
        /// The kind's name.
        kind: String,
    },

    /// A document belongs to another tenant than the one it was to be indexed for.
    #[error(
        code = "SEARCH_017",
        message = "The search index could not be changed",
        developer_message = "the document {id:?} of the kind {kind:?} is not of the tenant it was to be indexed for",
        status = 500
    )]
    ForeignDocument {
        /// The kind's name.
        kind: String,
        /// The document's id.
        id: String,
    },

    /// A document changed again each time it was sent to the index.
    #[error(
        code = "SEARCH_018",
        message = "The search index could not be changed",
        developer_message = "the document {id:?} of the kind {kind:?} still differed from its source after it was sent {sends} times",
        status = 503,
        retryable
    )]
    UnsettledDocument {
        /// The kind's name.
        kind: String,
        /// The document's id; the first when there are several.
        id: String,
        /// How often it was sent.
        sends: usize,
    },
}

#[cfg(test)]
mod tests {
    use super::SearchError;
    use fundamental_core::Error as _;
    use std::error::Error as _;
    use std::io;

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

    #[test]
    fn an_error_is_retryable_when_the_engine_may_answer_later() {
        let code = || "internal".to_owned();
        let (http, problem) = (500, String::new);
        let unreachable = SearchError::EngineUnreachable {
            source: io::Error::other("refused"),
        };
        assert!(unreachable.source().is_some());
        let cases = [
            (
                SearchError::TaskFailed {
                    task: 1,
                    code: code(),
                },
                ("SEARCH_008", 500, false),
            ),
            (
                SearchError::EngineKeyRefused { code: code() },
                ("SEARCH_009", 500, false),
            ),
            (SearchError::EngineTimeout, ("SEARCH_010", 504, true)),
            (
                SearchError::UnreadableAnswer { problem: problem() },
                ("SEARCH_011", 502, false),
            ),
            (
                SearchError::EngineFailed { http, code: code() },
                ("SEARCH_012", 503, true),
            ),
            (unreachable, ("SEARCH_013", 503, true)),
            (
                SearchError::EngineRefused { http, code: code() },
                ("SEARCH_014", 500, false),
            ),
            (
                SearchError::InvalidSettings { problem: "" },
                ("SEARCH_015", 500, false),
            ),
        ];
        check_metadata(cases);
    }

    #[test]
    fn an_error_of_the_relay_is_retryable_when_the_document_may_settle() {
        let code = || "internal".to_owned();
        check_metadata([
            (
                SearchError::UnknownSource { kind: code() },
                ("SEARCH_016", 500, false),
            ),
            (
                SearchError::ForeignDocument {
                    kind: code(),
                    id: code(),
                },
                ("SEARCH_017", 500, false),
            ),
            (
                SearchError::UnsettledDocument {
                    kind: code(),
                    id: code(),
                    sends: 4,
                },
                ("SEARCH_018", 503, true),
            ),
        ]);
    }

    /// Checks each error's code, status and whether it is retryable.
    fn check_metadata<const N: usize>(cases: [(SearchError, (&str, u16, bool)); N]) {
        for (error, expected) in cases {
            let is = (
                error.error_code(),
                error.http_status_code(),
                error.is_retryable(),
            );
            assert_eq!(is, expected);
        }
    }
}
