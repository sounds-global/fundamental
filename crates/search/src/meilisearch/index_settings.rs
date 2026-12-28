use super::record::{TENANT_HASH, UPDATED_AT};
use crate::SearchKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The settings of an engine's index that make it one kind; the others stay as they are.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct IndexSettings {
    searchable_attributes: Vec<String>,
    filterable_attributes: BTreeSet<String>,
    sortable_attributes: BTreeSet<String>,
    ranking_rules: Vec<String>,
}

impl IndexSettings {
    pub(super) fn of(kind: &SearchKind) -> Self {
        let own = |name: &str| name.to_owned();
        Self {
            searchable_attributes: kind.search_fields().to_vec(),
            filterable_attributes: kind
                .filter_fields()
                .iter()
                .cloned()
                .chain([own(TENANT_HASH)])
                .collect(),
            sortable_attributes: [own(UPDATED_AT)].into(),
            // The port ranks by field and then by age, so the engine's rules between the two go.
            ranking_rules: vec![
                own("words"),
                own("typo"),
                own("attributeRank"),
                format!("{UPDATED_AT}:desc"),
            ],
        }
    }
}
