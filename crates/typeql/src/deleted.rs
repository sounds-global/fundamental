//! [`Deleted`]: which soft-deleted instances an operation is about.

use fundamental_core::model::typeql::{SoftDelete, check_label};

use crate::{TypeqlError, TypeqlResult};

/// Whether a read sees the instances that were soft-deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Deleted {
    /// Only what is not deleted: the default. A relation is hidden with any of its players.
    #[default]
    Hidden,
    /// Everything, deleted or not.
    Included,
    /// Only the instances that are themselves deleted.
    Only,
}

impl Deleted {
    /// The statements that keep, of the instances `$variable` stands for, the ones this read
    /// is about. `soft_delete` says how the `model`'s instances are deleted.
    ///
    /// A variable a statement needs for a player is named after `variable` and stays inside
    /// its `not`, so it binds nothing for what follows.
    ///
    /// # Errors
    /// [`TypeqlError::NotSoftDeletable`] when only the deleted are asked of a model that has
    /// no marker, and [`TypeqlError::InvalidModel`] for a marker TypeQL cannot name.
    pub(crate) fn statements(
        self,
        variable: &str,
        soft_delete: &SoftDelete,
        model: &'static str,
    ) -> TypeqlResult<Vec<String>> {
        let checked = |label: &'static str| {
            check_label(label)
                .map(|()| label)
                .map_err(|refusal| TypeqlError::InvalidModel {
                    entity: model,
                    reason: format!("`{label}` cannot be a label: {refusal}"),
                })
        };
        let marker = soft_delete.marker().map(checked).transpose()?;
        match self {
            Self::Included => Ok(Vec::new()),
            Self::Only => {
                let marker = marker.ok_or(TypeqlError::NotSoftDeletable { entity: model })?;
                Ok(vec![format!("${variable} has {marker} $_;")])
            }
            Self::Hidden => {
                let mut statements: Vec<String> = marker
                    .map(|marker| format!("not {{ ${variable} has {marker} $_; }};"))
                    .into_iter()
                    .collect();
                for player in soft_delete.player_markers() {
                    let player = checked(player)?;
                    statements.push(format!(
                        "not {{ ${variable} links ($d_{variable}); $d_{variable} has {player} $_; }};"
                    ));
                }
                Ok(statements)
            }
        }
    }

    /// As [`statements`](Self::statements), each led by a space: what follows a pattern.
    pub(crate) fn suffix(
        self,
        variable: &str,
        soft_delete: &SoftDelete,
        model: &'static str,
    ) -> TypeqlResult<String> {
        Ok(self
            .statements(variable, soft_delete, model)?
            .iter()
            .map(|statement| format!(" {statement}"))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;

    use super::*;

    const PERSON: SoftDelete = SoftDelete {
        own: Some("person-deleted-at"),
        players: &[],
        inherited: None,
    };

    const EMPLOYMENT: SoftDelete = SoftDelete {
        own: Some("employment-deleted-at"),
        players: &[Some("person-deleted-at"), None],
        inherited: None,
    };

    /// `statements` after a `match` of `$variable`, which the grammar must accept.
    fn parsed(statements: &[String], isa: &str) -> String {
        let text = statements.join(" ");
        let query = format!("match {isa} {text} select $e;");
        if let Err(error) = typeql::parse_query(&query) {
            panic!("the grammar refuses:\n{query}\n{error}");
        }
        text
    }

    #[test]
    fn a_default_read_denies_the_marker() {
        let hidden = Deleted::Hidden
            .statements("e", &PERSON, "person")
            .expect("lowered");
        assert_eq!(
            parsed(&hidden, "$e isa person;"),
            "not { $e has person-deleted-at $_; };"
        );
    }

    #[test]
    fn a_default_read_of_a_relation_also_denies_a_deleted_player() {
        let hidden = Deleted::Hidden
            .statements("e", &EMPLOYMENT, "employment")
            .expect("lowered");
        assert_eq!(
            parsed(&hidden, "$e isa employment;"),
            "not { $e has employment-deleted-at $_; }; \
             not { $e links ($d_e); $d_e has person-deleted-at $_; };"
        );
    }

    #[test]
    fn a_read_with_the_deleted_says_nothing() {
        let included = Deleted::Included.statements("e", &EMPLOYMENT, "employment");
        assert_eq!(included.expect("lowered"), Vec::<String>::new());
        assert_eq!(
            Deleted::Included
                .suffix("e", &PERSON, "person")
                .expect("lowered"),
            ""
        );
    }

    #[test]
    fn a_read_of_only_the_deleted_asks_for_the_marker() {
        let only = Deleted::Only
            .statements("e", &PERSON, "person")
            .expect("lowered");
        assert_eq!(
            parsed(&only, "$e isa person;"),
            "$e has person-deleted-at $_;"
        );
    }

    #[test]
    fn a_model_with_no_marker_hides_nothing_and_has_no_deleted_to_ask_for() {
        let hidden = Deleted::Hidden.statements("e", &SoftDelete::NONE, "note");
        assert_eq!(hidden.expect("lowered"), Vec::<String>::new());
        let refused = Deleted::Only
            .statements("e", &SoftDelete::NONE, "note")
            .expect_err("no marker");
        assert!(
            matches!(refused, TypeqlError::NotSoftDeletable { entity: "note" }),
            "{refused:?}"
        );
        assert_eq!(refused.error_code(), "TYPEQL_030");
    }

    #[test]
    fn a_suffix_leads_each_statement_with_a_space() {
        assert_eq!(
            Deleted::Hidden
                .suffix("r", &PERSON, "person")
                .expect("lowered"),
            " not { $r has person-deleted-at $_; };"
        );
    }
}
