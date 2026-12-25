//! [`RoleCardinality`]: how many players a relation's role holds.

/// How many entities play one role of a relation, which decides the type of its field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RoleCardinality {
    /// Exactly one: the field holds the player's id.
    One,
    /// None or one: the field holds an `Option` of the player's id.
    AtMostOne,
    /// Any number: the field holds a `BTreeSet` of the players' ids.
    Many,
}

impl RoleCardinality {
    /// The cardinality the type `written` says, and the player it wraps: `Person`,
    /// `Option<Person>` or `BTreeSet<Person>`.
    pub(crate) fn of(written: &str) -> (Self, &str) {
        let wrapped = |open: &str| {
            written
                .strip_prefix(open)
                .and_then(|rest| rest.strip_suffix('>'))
                .map(str::trim)
        };
        if let Some(player) = wrapped("Option<") {
            (Self::AtMostOne, player)
        } else if let Some(player) = wrapped("BTreeSet<") {
            (Self::Many, player)
        } else {
            (Self::One, written)
        }
    }

    /// The type of the role's field, given the type of its player's id.
    pub(crate) fn field_type(self, id: &str) -> String {
        match self {
            Self::One => id.to_owned(),
            Self::AtMostOne => format!("Option<{id}>"),
            Self::Many => format!("BTreeSet<{id}>"),
        }
    }

    /// The expression of the role's field in a test, given the expression of one player's id.
    pub(crate) fn field_value(self, id: &str) -> String {
        match self {
            Self::One => id.to_owned(),
            Self::AtMostOne => format!("Some({id})"),
            Self::Many => format!("BTreeSet::from([{id}])"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wrapper_of_the_player_says_the_cardinality() {
        assert_eq!(
            RoleCardinality::of("Person"),
            (RoleCardinality::One, "Person")
        );
        assert_eq!(
            RoleCardinality::of("Option< Person >"),
            (RoleCardinality::AtMostOne, "Person")
        );
        assert_eq!(
            RoleCardinality::of("BTreeSet<Person>"),
            (RoleCardinality::Many, "Person")
        );
    }

    #[test]
    fn the_field_holds_the_players_id_as_many_times_as_the_role_says() {
        assert_eq!(RoleCardinality::One.field_type("PersonId"), "PersonId");
        assert_eq!(
            RoleCardinality::AtMostOne.field_type("PersonId"),
            "Option<PersonId>"
        );
        assert_eq!(
            RoleCardinality::Many.field_type("PersonId"),
            "BTreeSet<PersonId>"
        );
        assert_eq!(
            RoleCardinality::One.field_value("a.id.clone()"),
            "a.id.clone()"
        );
        assert_eq!(
            RoleCardinality::AtMostOne.field_value("a.id.clone()"),
            "Some(a.id.clone())"
        );
        assert_eq!(
            RoleCardinality::Many.field_value("a.id.clone()"),
            "BTreeSet::from([a.id.clone()])"
        );
    }
}
