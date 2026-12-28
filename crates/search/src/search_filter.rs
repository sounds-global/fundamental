use crate::FilterValue;
use chrono::{DateTime, Utc};

/// A condition on a filter field; a document without the field never meets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchFilter {
    /// The field holds this value. Whether the letter case of a text counts is the engine's own.
    Equals {
        /// The filter field.
        field: String,
        /// The value.
        value: FilterValue,
    },
    /// The field holds one of these values, compared as `Equals` does; none of none.
    OneOf {
        /// The filter field.
        field: String,
        /// The values.
        values: Vec<FilterValue>,
    },
    /// The field holds this moment or a later one; a text is neither.
    AtOrAfter {
        /// The filter field.
        field: String,
        /// The earliest moment.
        moment: DateTime<Utc>,
    },
}

impl SearchFilter {
    /// `field` holds `value`.
    #[must_use]
    pub fn equals(field: impl Into<String>, value: impl Into<FilterValue>) -> Self {
        Self::Equals {
            field: field.into(),
            value: value.into(),
        }
    }

    /// `field` holds one of `values`.
    #[must_use]
    pub fn one_of<V: Into<FilterValue>>(
        field: impl Into<String>,
        values: impl IntoIterator<Item = V>,
    ) -> Self {
        Self::OneOf {
            field: field.into(),
            values: values.into_iter().map(Into::into).collect(),
        }
    }

    /// `field` holds `moment` or a later one.
    #[must_use]
    pub fn at_or_after(field: impl Into<String>, moment: DateTime<Utc>) -> Self {
        Self::AtOrAfter {
            field: field.into(),
            moment,
        }
    }

    /// The filter field it is on.
    #[must_use]
    pub fn field(&self) -> &str {
        match self {
            Self::Equals { field, .. }
            | Self::OneOf { field, .. }
            | Self::AtOrAfter { field, .. } => field,
        }
    }
}
