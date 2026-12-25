use serde_json::Value as Json;

use super::Row;

/// What a query answered.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Answer {
    /// Nothing to return: a schema query that was applied.
    Done,
    /// The rows of a pipeline that ends in anything but `fetch`, in the engine's order.
    Rows(Vec<Row>),
    /// The documents of a pipeline that ends in `fetch`, as the JSON a driver's
    /// `ConceptDocument::into_json` gives: an attribute is its bare value; a decimal, date,
    /// datetime, datetime-tz and duration are strings; an absent value is `null`.
    Documents(Vec<Json>),
}

impl Answer {
    /// The rows, or `None` when the answer is not rows.
    #[must_use]
    pub fn into_rows(self) -> Option<Vec<Row>> {
        match self {
            Self::Rows(rows) => Some(rows),
            _ => None,
        }
    }

    /// The documents, or `None` when the answer is not documents.
    #[must_use]
    pub fn into_documents(self) -> Option<Vec<Json>> {
        match self {
            Self::Documents(documents) => Some(documents),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_not_documents() {
        assert_eq!(Answer::Rows(Vec::new()).into_rows(), Some(Vec::new()));
        assert_eq!(Answer::Rows(Vec::new()).into_documents(), None);
    }

    #[test]
    fn documents_are_not_rows() {
        assert_eq!(
            Answer::Documents(vec![Json::Null]).into_documents(),
            Some(vec![Json::Null])
        );
        assert_eq!(Answer::Done.into_rows(), None);
    }
}
