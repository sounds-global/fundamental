use crate::{FilterValue, TenantId};
use chrono::{DateTime, Utc};
use std::collections::BTreeMap;

/// One thing a search can find.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SearchDocument {
    /// The name of its kind.
    pub kind: String,
    /// Its id, which names one document of its kind across every tenant.
    pub id: String,
    /// The tenant whose keys find it.
    pub tenant: TenantId,
    /// When it was last changed; of two equal matches the newer comes first.
    pub updated_at: DateTime<Utc>,
    /// The text of its search fields, by field name.
    pub fields: BTreeMap<String, String>,
    /// The values of its filter fields, by field name.
    pub filters: BTreeMap<String, FilterValue>,
}

impl SearchDocument {
    /// A document with no field yet.
    #[must_use]
    pub fn new(
        kind: impl Into<String>,
        id: impl Into<String>,
        tenant: TenantId,
        updated_at: DateTime<Utc>,
    ) -> Self {
        Self {
            kind: kind.into(),
            id: id.into(),
            tenant,
            updated_at,
            fields: BTreeMap::new(),
            filters: BTreeMap::new(),
        }
    }

    /// Sets the text of a search field.
    #[must_use]
    pub fn with_field(mut self, field: impl Into<String>, text: impl Into<String>) -> Self {
        self.fields.insert(field.into(), text.into());
        self
    }

    /// Sets the value of a filter field.
    #[must_use]
    pub fn with_filter(mut self, field: impl Into<String>, value: impl Into<FilterValue>) -> Self {
        self.filters.insert(field.into(), value.into());
        self
    }
}
