//! A relation is addressed by the identity it has: by a key only when it has a `#[relation(id)]`
//! field, by its players only when it has none.

use fundamental::core::model::TypeqlRelation;
use fundamental::core::model::typeql::{KeyIdentity, PlayerIdentity};
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Employment::employee, Marriage::spouse))]
struct Person {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
struct Employment {
    #[relation(role(Person))]
    employee: String,
}

#[derive(Relation)]
struct Marriage {
    #[relation(id)]
    id: i64,
    #[relation(role(Person))]
    spouse: String,
}

/// What a repository's `find` asks of its relation.
fn find<R: TypeqlRelation>(_id: &<R::Identity as KeyIdentity>::Id)
where
    R::Identity: KeyIdentity,
{
}

/// What a repository's `find_by_players` asks of its relation.
fn find_by_players<R: TypeqlRelation>()
where
    R::Identity: PlayerIdentity,
{
}

fn main() {
    find::<Marriage>(&7);
    find_by_players::<Employment>();

    find::<Employment>(&7);
    find_by_players::<Marriage>();
    find::<Marriage>(&"seven".to_owned());
}
