//! [`Role`]: one `--role name:Player` of a generated TypeDB relation.

use super::{Field, ModelName, RoleCardinality};
use crate::CliError;

/// One role of a relation: its `snake_case` name, the entity that plays it, and how many do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Role {
    name: String,
    player: ModelName,
    cardinality: RoleCardinality,
}

impl Role {
    /// Parse and validate a `name:Player` role specification; the player may be wrapped as
    /// `Option<Player>` (at most one) or `BTreeSet<Player>` (any number).
    ///
    /// # Errors
    /// [`CliError::InvalidRole`] if it is not `name:Player` with a `snake_case` name and a
    /// `PascalCase` entity.
    pub(crate) fn parse(spec: &str) -> Result<Self, CliError> {
        let invalid = |reason: String| CliError::InvalidRole {
            spec: spec.to_owned(),
            reason,
        };
        // A role is named as a field is, so the field's rules and their wording are reused.
        let field = Field::parse(spec).map_err(|error| match error {
            CliError::InvalidField { reason, .. } => invalid(
                reason
                    .replace("name:type", "name:Player")
                    .replace("field", "role"),
            ),
            other => other,
        })?;
        if let Some(mark) = field.mark() {
            return Err(invalid(format!(
                "a role takes no `{}` mark",
                mark.spelled()
            )));
        }
        let (cardinality, player) = RoleCardinality::of(field.rust_type());
        let player = ModelName::parse(player).map_err(|error| {
            invalid(format!(
                "`{player}` is no entity name ({error}); a role is played by an entity, as `Person`, `Option<Person>` or `BTreeSet<Person>`"
            ))
        })?;
        Ok(Self {
            name: field.name().to_owned(),
            player,
            cardinality,
        })
    }

    /// The role's name, which is the name of the relation's field.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// The entity that plays the role.
    pub(crate) fn player(&self) -> &ModelName {
        &self.player
    }

    /// How many players the role holds.
    pub(crate) fn cardinality(&self) -> RoleCardinality {
        self.cardinality
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;

    #[test]
    fn a_role_is_a_name_and_the_entity_that_plays_it() {
        let role = Role::parse(" employee : Person ").unwrap();
        assert_eq!(role.name(), "employee");
        assert_eq!(role.player().type_name(), "Person");
        assert_eq!(role.player().snake(), "person");
        assert_eq!(role.cardinality(), RoleCardinality::One);
    }

    #[test]
    fn a_wrapped_player_says_how_many_play_the_role() {
        let mentor = Role::parse("mentor:Option<Person>").unwrap();
        assert_eq!(mentor.cardinality(), RoleCardinality::AtMostOne);
        assert_eq!(mentor.player().type_name(), "Person");
        let witnesses = Role::parse("witnesses:BTreeSet<Person>").unwrap();
        assert_eq!(witnesses.cardinality(), RoleCardinality::Many);
        assert_eq!(witnesses.player().type_name(), "Person");
    }

    #[test]
    fn a_role_without_a_player_is_refused_in_the_roles_own_words() {
        let err = Role::parse("employee").unwrap_err();
        assert_eq!(err.error_code(), "CLI_114");
        assert_eq!(
            err.to_string(),
            "Invalid role 'employee': expected `name:Player`"
        );
    }

    #[test]
    fn a_role_name_that_is_not_snake_case_is_refused() {
        let err = Role::parse("Employee:Person").unwrap_err();
        assert!(
            matches!(&err, CliError::InvalidRole { reason, .. } if reason.starts_with("the role name must start")),
            "{err:?}"
        );
    }

    #[test]
    fn a_player_that_is_no_type_name_is_refused_saying_what_plays_a_role() {
        let err = Role::parse("employee:Vec<Person>").unwrap_err();
        assert_eq!(err.error_code(), "CLI_114");
        assert!(err.to_string().contains("played by an entity"), "{err}");
    }

    #[test]
    fn a_marked_role_is_refused() {
        let err = Role::parse("employee:Person@unique").unwrap_err();
        assert!(
            matches!(&err, CliError::InvalidRole { reason, .. } if reason == "a role takes no `@unique` mark"),
            "{err:?}"
        );
    }
}
