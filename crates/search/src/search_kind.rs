use crate::{SearchDocument, SearchError, SearchGroup};

/// What an index knows of one kind of document: its name and its fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchKind {
    name: String,
    search_fields: Vec<String>,
    filter_fields: Vec<String>,
}

impl SearchKind {
    /// The most characters the name of a kind or a field has.
    pub const MAX_NAME_LEN: usize = 64;

    /// A kind whose words are looked for in `search_fields`, the most important first.
    ///
    /// A name is a letter, then letters, digits, `-` or `_`, all of ASCII.
    ///
    /// # Errors
    ///
    /// [`SearchError::InvalidKind`] for a name that is not so, a field named twice, or no field.
    pub fn new<F: Into<String>>(
        name: impl Into<String>,
        search_fields: impl IntoIterator<Item = F>,
    ) -> Result<Self, SearchError> {
        Self {
            name: name.into(),
            search_fields: search_fields.into_iter().map(Into::into).collect(),
            filter_fields: Vec::new(),
        }
        .checked()
    }

    /// Sets the fields a search may filter on.
    ///
    /// # Errors
    ///
    /// [`SearchError::InvalidKind`] for a name [`new`](Self::new) refuses, or one that is already
    /// a field.
    pub fn with_filter_fields<F: Into<String>>(
        mut self,
        fields: impl IntoIterator<Item = F>,
    ) -> Result<Self, SearchError> {
        self.filter_fields = fields.into_iter().map(Into::into).collect();
        self.checked()
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its search fields, the most important first.
    #[must_use]
    pub fn search_fields(&self) -> &[String] {
        &self.search_fields
    }

    /// Its filter fields.
    #[must_use]
    pub fn filter_fields(&self) -> &[String] {
        &self.filter_fields
    }

    /// Checks that `document` has only fields of this kind, for an index to do before it writes.
    ///
    /// # Errors
    ///
    /// [`SearchError::UnknownSearchField`] or [`SearchError::UnknownFilterField`].
    pub fn check_document(&self, document: &SearchDocument) -> Result<(), SearchError> {
        document
            .fields
            .keys()
            .try_for_each(|field| self.check_search_field(field))?;
        document
            .filters
            .keys()
            .try_for_each(|field| self.check_filter_field(field))
    }

    /// Checks that `group` names only fields of this kind, for an index to do before it searches.
    ///
    /// # Errors
    ///
    /// [`SearchError::UnknownSearchField`] or [`SearchError::UnknownFilterField`].
    pub fn check_group(&self, group: &SearchGroup) -> Result<(), SearchError> {
        group
            .fields
            .iter()
            .try_for_each(|field| self.check_search_field(field))?;
        group
            .filters
            .iter()
            .try_for_each(|filter| self.check_filter_field(filter.field()))
    }

    fn check_search_field(&self, field: &str) -> Result<(), SearchError> {
        if self.search_fields.iter().any(|known| known == field) {
            return Ok(());
        }
        Err(SearchError::UnknownSearchField {
            kind: self.name.clone(),
            field: field.to_owned(),
        })
    }

    fn check_filter_field(&self, field: &str) -> Result<(), SearchError> {
        if self.filter_fields.iter().any(|known| known == field) {
            return Ok(());
        }
        Err(SearchError::UnknownFilterField {
            kind: self.name.clone(),
            field: field.to_owned(),
        })
    }

    fn checked(self) -> Result<Self, SearchError> {
        let fields: Vec<&String> = self
            .search_fields
            .iter()
            .chain(&self.filter_fields)
            .collect();
        let twice = fields
            .iter()
            .enumerate()
            .find(|(at, field)| fields[..*at].contains(field));
        let problem = if let Some(name) = fields
            .iter()
            .copied()
            .chain([&self.name])
            .find(|name| !is_name(name))
        {
            format!("{name:?} is not a name")
        } else if let Some((_, field)) = twice {
            format!("the field {field:?} is named twice")
        } else if self.search_fields.is_empty() {
            "it has no search field".to_owned()
        } else {
            return Ok(self);
        };
        Err(SearchError::InvalidKind {
            kind: self.name,
            problem,
        })
    }
}

fn is_name(name: &str) -> bool {
    name.len() <= SearchKind::MAX_NAME_LEN
        && name.starts_with(|first: char| first.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

#[cfg(test)]
mod tests {
    use super::SearchKind;
    use crate::SearchError;

    #[test]
    fn a_kind_keeps_its_fields_in_the_order_given() {
        let kind = SearchKind::new("blog-post_2", ["title", "body"])
            .and_then(|kind| kind.with_filter_fields(["status", "due"]))
            .expect("a kind");
        assert_eq!(kind.name(), "blog-post_2");
        assert_eq!(kind.search_fields(), ["title", "body"]);
        assert_eq!(kind.filter_fields(), ["status", "due"]);
    }

    #[test]
    fn a_name_an_engine_could_misread_is_refused() {
        let longest = "a".repeat(SearchKind::MAX_NAME_LEN);
        assert!(SearchKind::new(longest.as_str(), ["title"]).is_ok());

        let too_long = format!("{longest}a");
        for name in ["", "_id", "1st", "a b", "a\" OR b", "naïve", &too_long] {
            let as_kind = SearchKind::new(name, ["title"]);
            let as_field = SearchKind::new("article", [name]);
            let as_filter =
                SearchKind::new("article", ["title"]).and_then(|k| k.with_filter_fields([name]));
            for refused in [as_kind, as_field, as_filter] {
                assert!(
                    matches!(refused, Err(SearchError::InvalidKind { .. })),
                    "{name:?}: {refused:?}"
                );
            }
        }
    }

    #[test]
    fn a_field_named_twice_and_a_kind_without_fields_are_refused() {
        let twice = SearchKind::new("article", ["title", "title"]);
        let both =
            SearchKind::new("article", ["title"]).and_then(|k| k.with_filter_fields(["title"]));
        let none = SearchKind::new("article", Vec::<String>::new());
        for refused in [twice, both, none] {
            assert!(
                matches!(refused, Err(SearchError::InvalidKind { .. })),
                "{refused:?}"
            );
        }
    }
}
