use crate::SearchFilter;

/// One list of a search's answer: the kind to look in, where, and how many hits.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SearchGroup {
    /// The name of the kind.
    pub kind: String,
    /// The search fields to look in; none named means every one of the kind.
    pub fields: Vec<String>,
    /// The filters a document must meet, all of them.
    pub filters: Vec<SearchFilter>,
    /// The most hits to answer.
    pub limit: usize,
}

impl SearchGroup {
    /// At most `limit` documents of `kind`, looking in every search field.
    #[must_use]
    pub fn new(kind: impl Into<String>, limit: usize) -> Self {
        Self {
            kind: kind.into(),
            fields: Vec::new(),
            filters: Vec::new(),
            limit,
        }
    }

    /// Looks only in these search fields. Their order does not matter: the kind's does.
    #[must_use]
    pub fn in_fields<F: Into<String>>(mut self, fields: impl IntoIterator<Item = F>) -> Self {
        self.fields = fields.into_iter().map(Into::into).collect();
        self
    }

    /// Adds a filter to those a document must meet.
    #[must_use]
    pub fn with_filter(mut self, filter: SearchFilter) -> Self {
        self.filters.push(filter);
        self
    }
}
