//! [`Answer`]: what a query returned.

use serde_json::Value as Json;

use crate::Row;

/// What one query returned, read to its end.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Answer {
    /// The query ran and has nothing to return, as a `define` does.
    Done,
    /// The rows of a query that ends in a `match`, `select`, `reduce` or a write stage.
    Rows(Vec<Row>),
    /// The JSON documents of a query that ends in `fetch`.
    Documents(Vec<Json>),
}

impl Answer {
    /// The rows, or none when the query returned documents or nothing.
    #[must_use]
    pub fn into_rows(self) -> Vec<Row> {
        match self {
            Self::Rows(rows) => rows,
            Self::Done | Self::Documents(_) => Vec::new(),
        }
    }

    /// The documents, or none when the query returned rows or nothing.
    #[must_use]
    pub fn into_documents(self) -> Vec<Json> {
        match self {
            Self::Documents(documents) => documents,
            Self::Done | Self::Rows(_) => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_gives_up_only_what_it_holds() {
        assert!(Answer::Done.into_rows().is_empty());
        assert_eq!(Answer::Rows(vec![Row::default()]).into_rows().len(), 1);
        assert!(
            Answer::Rows(vec![Row::default()])
                .into_documents()
                .is_empty()
        );
        let documents = Answer::Documents(vec![Json::Null]).into_documents();
        assert_eq!(documents, [Json::Null]);
    }
}
