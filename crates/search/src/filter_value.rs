use chrono::{DateTime, Utc};

/// What a filter field of a document holds, and what a filter compares it with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterValue {
    /// A text, compared whole.
    Text(String),
    /// A moment.
    Moment(DateTime<Utc>),
}

impl From<&str> for FilterValue {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for FilterValue {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<DateTime<Utc>> for FilterValue {
    fn from(moment: DateTime<Utc>) -> Self {
        Self::Moment(moment)
    }
}
