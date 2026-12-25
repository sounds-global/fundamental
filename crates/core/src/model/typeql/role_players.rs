//! [`RolePlayers`]: the players read for one relation, taken role by role.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use super::{DecodeRefusal, OwnedField, Value};

/// The ids of the players TypeDB returned for one relation, each under its role's name, from
/// which a relation model takes its role fields.
///
/// A player's id is the value of its entity's `@key` attribute, which a
/// [`RolePlayer`](super::RolePlayer) names.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RolePlayers {
    players: Vec<(String, Value)>,
}

impl RolePlayers {
    /// Wraps the `(role name, player id)` pairs read for one relation.
    #[must_use]
    pub const fn new(players: Vec<(String, Value)>) -> Self {
        Self { players }
    }

    /// Lists every player in `role` under `specialised` as well, the supertype's role that
    /// `role` specialises: a relation model that embeds its supertype's hands it the same
    /// players under the name it knows.
    pub fn also_under(&mut self, role: &str, specialised: &str) {
        let copies: Vec<(String, Value)> = self
            .players
            .iter()
            .filter(|(name, _)| name == role)
            .map(|(_, id)| (String::from(specialised), id.clone()))
            .collect();
        self.players.extend(copies);
    }

    /// Takes the id of every player in `role`.
    fn take<T: OwnedField>(&mut self, role: &'static str) -> Result<Vec<T>, DecodeRefusal> {
        self.players
            .extract_if(.., |(name, _)| name == role)
            .map(|(_, id)| {
                T::from_value(id).map_err(|refusal| DecodeRefusal::PlayerId { role, refusal })
            })
            .collect()
    }

    /// Takes the id of the one player of a required role.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when no player or several are in the role, or the id is not a `T`.
    pub fn one<T: OwnedField>(&mut self, role: &'static str) -> Result<T, DecodeRefusal> {
        self.optional(role)?.ok_or(DecodeRefusal::NoPlayer { role })
    }

    /// Takes the id of the player of an optional role, if there is one.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when several players are in the role, or the id is not a `T`.
    pub fn optional<T: OwnedField>(
        &mut self,
        role: &'static str,
    ) -> Result<Option<T>, DecodeRefusal> {
        let mut ids = self.take::<T>(role)?;
        if ids.len() > 1 {
            return Err(DecodeRefusal::TooManyPlayers {
                role,
                found: ids.len(),
            });
        }
        Ok(ids.pop())
    }

    /// Takes the id of every player of a role with any number of them.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when an id is not a `T`.
    pub fn set<T: OwnedField + Ord>(
        &mut self,
        role: &'static str,
    ) -> Result<BTreeSet<T>, DecodeRefusal> {
        Ok(self.take::<T>(role)?.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::model::typeql::{ValueRefusal, ValueType};

    fn players() -> RolePlayers {
        RolePlayers::new(alloc::vec![
            ("employee".into(), Value::String("ada".into())),
            ("witness".into(), Value::String("grace".into())),
            ("witness".into(), Value::String("alan".into())),
            ("desk".into(), Value::Integer(4)),
        ])
    }

    #[test]
    fn a_required_role_takes_its_one_player() {
        assert_eq!(players().one::<String>("employee"), Ok("ada".into()));
    }

    #[test]
    fn a_required_role_with_no_player_is_refused() {
        assert_eq!(
            players().one::<String>("employer"),
            Err(DecodeRefusal::NoPlayer { role: "employer" })
        );
    }

    #[test]
    fn an_optional_role_takes_one_player_or_none() {
        assert_eq!(players().optional::<u8>("desk"), Ok(Some(4)));
        assert_eq!(players().optional::<u8>("office"), Ok(None));
    }

    #[test]
    fn a_single_role_with_several_players_is_refused() {
        assert_eq!(
            players().optional::<String>("witness"),
            Err(DecodeRefusal::TooManyPlayers {
                role: "witness",
                found: 2
            })
        );
    }

    #[test]
    fn a_many_role_takes_every_player_in_order() {
        let witnesses = players().set::<String>("witness").expect("decoded");
        assert_eq!(witnesses.into_iter().collect::<Vec<_>>(), ["alan", "grace"]);
    }

    #[test]
    fn the_players_of_a_role_are_also_those_of_the_role_it_specialises() {
        let mut players = players();
        players.also_under("witness", "onlooker");
        let onlookers = players.set::<String>("onlooker").expect("decoded");
        assert_eq!(onlookers.into_iter().collect::<Vec<_>>(), ["alan", "grace"]);
        let witnesses = players.set::<String>("witness").expect("decoded");
        assert_eq!(witnesses.len(), 2, "the role keeps its own players");
        players.also_under("nobody", "anyone");
        assert_eq!(players.optional::<String>("anyone"), Ok(None));
    }

    #[test]
    fn an_id_of_another_type_is_refused_under_its_role() {
        assert_eq!(
            players().one::<String>("desk"),
            Err(DecodeRefusal::PlayerId {
                role: "desk",
                refusal: ValueRefusal::Mismatch {
                    expected: ValueType::String,
                    found: ValueType::Integer
                }
            })
        );
    }
}
