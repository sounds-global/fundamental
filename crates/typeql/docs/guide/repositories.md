Repositories and transactions: storing and reading entities and relations.

# A schema to start with

A database knows nothing until it is told its types. In an app that is the job of
[`migrations`](crate::guide::migrations). For a test or a first run, a pool can declare the models
directly; it is safe to repeat, and never changes or removes a type:

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
pool.definition()
    .entity::<Person>()
    .entity::<Company>()
    .entity::<Startup>()
    .relation::<Employment>()
    .relation::<Contract>()
    .define()
    .await?;
# Ok(())
# }
```

The models are listed in any order: [`TypeqlDefinition`](crate::TypeqlDefinition) declares
the attribute types, then the relations, then the entities that play their roles.

One model is declared alone with [`TypeqlPool::define`](crate::TypeqlPool::define) or
[`define_relation`](crate::TypeqlPool::define_relation), in any order too. TypeDB wants a
relation to exist before a type plays one of its roles, so a model that plays a role
declares that much of the relation with itself (`relation employment, relates employee;`),
and the relation's own definition adds the rest: its supertype, its other roles, the
cardinalities and what it owns. Only a supertype has to be defined before its subtype. A
function can be added too, and as often: TypeDB refuses to define one that exists, so
`define()` reads the database's functions first, defines the ones it lacks, redefines the
ones whose text changed and leaves the rest alone. It never removes one.

# Entities

[`TypeqlPool::repository`](crate::TypeqlPool::repository) gives a
[`TypeqlRepository`](crate::TypeqlRepository) of one entity type. Each operation runs in a
transaction of its own: a read in a read transaction, a write in a write transaction that
is run again when it conflicts.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use std::collections::BTreeSet;
# use fundamental_typeql::{TypeqlError, TypeqlPool, TypeqlResult};
# fn person(id: &str, name: &str, age: Option<i64>) -> Person {
#     Person {
#         id: PersonId(id.to_owned()),
#         name: name.to_owned(),
#         email: Email(format!("{id}@example.com")),
#         nickname: None,
#         skills: BTreeSet::new(),
#         age,
#     }
# }
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let people = pool.repository::<Person>();
let mut ada = Person {
    id: PersonId("ada".to_owned()),
    name: "Ada".to_owned(),
    email: Email("ada@example.com".to_owned()),
    nickname: None,
    skills: BTreeSet::from(["engines".to_owned(), "notes".to_owned()]),
    age: Some(36),
};

people.insert(&ada).await?;
people
    .insert_many(&[person("bob", "Bob", Some(17)), person("cy", "Cy", None)])
    .await?;
assert_eq!(people.find(&ada.id).await?, Some(ada.clone()));
assert!(people.exists(&PersonId("bob".to_owned())).await?);
assert_eq!(people.count().await?, 3);

// An update replaces what the entity owns: the nickname is added, nothing else changes.
ada.nickname = Some("the countess".to_owned());
people.update(&ada).await?;

// A taken id is refused by the statement that writes it, and nothing is stored.
let twin = people.insert(&person("ada", "Twin", None)).await;
assert!(matches!(twin, Err(TypeqlError::UniqueViolation { .. })));
// So is a value outside its range.
let ancient = people.insert(&person("old", "Old", Some(200))).await;
assert!(matches!(ancient, Err(TypeqlError::ValueConstraint { .. })));

// A delete says whether anything was there.
assert!(!people.delete(&PersonId("nobody".to_owned())).await?);
# Ok(())
# }
```

What each operation answers:

| Operation | Answers | When the entity is not stored |
|---|---|---|
| `insert`, `insert_many` | `()`; `insert_many` stores all or none | |
| `find` | `Option<E>` | `None` |
| `exists` | `bool` | `false` |
| `update` | `()` | [`NotFound`](crate::TypeqlError::NotFound) |
| `delete` | `bool` | `false` |
| `all`, `count` | every instance, and how many | empty, `0` |
| `query` | a [typed query](crate::guide::queries) | |

A model declared `soft_delete` has more: see [Soft delete](#soft-delete) below.

A repository reads the instances of exactly its type. A subtype has a repository of its
own, and is found by the id it inherits:

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let startups = pool.repository::<Startup>();
let bolt = Startup {
    company: Company {
        id: CompanyId("bolt".to_owned()),
        name: "Bolt".to_owned(),
        email: None,
    },
    founded: 2021,
};
startups.insert(&bolt).await?;
assert_eq!(startups.find(&bolt.company.id).await?, Some(bolt));
// Bolt is a company, and `repository::<Company>()` does not read it: a typed query does.
# Ok(())
# }
```

Deleting an entity takes it out of every role it plays. A relation left with no player
disappears, and one left without a required player refuses the commit as a
[`Cardinality`](crate::TypeqlError::Cardinality): remove the relation first.

A model with [encrypted fields](crate::guide::modelling#encrypted-fields) is stored and read
by the same operations: `insert` and `update` seal each secret, and `find`, `all` and a
typed query open it. The pool must have a key manager; without one every operation that
writes or reads an instance is refused as
[`NoKeyManager`](crate::TypeqlError::NoKeyManager), and nothing is written. `exists`,
`count` and `delete` touch no secret and need none.

# Relations

[`TypeqlPool::relations`](crate::TypeqlPool::relations) gives a
[`TypeqlRelationRepository`](crate::TypeqlRelationRepository). A relation model holds the
id of each player; storing it matches every player by that id and links it.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{RelationPlayers, TypeqlError, TypeqlPool, TypeqlResult};
# fn employment(employee: &str, employer: &str, since: i64) -> Employment {
#     Employment {
#         employee: PersonId(employee.to_owned()),
#         employer: CompanyId(employer.to_owned()),
#         since,
#         title: None,
#     }
# }
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let (ada, acme) = (PersonId("ada".to_owned()), CompanyId("acme".to_owned()));
let employments = pool.relations::<Employment>();
let ada_at_acme = Employment {
    employee: ada.clone(),
    employer: acme.clone(),
    since: 2019,
    title: Some("Engineer".to_owned()),
};
employments.insert(&ada_at_acme).await?;

// Without a key, the players are the identity: the same players twice is a duplicate.
let again = employments.insert(&employment("ada", "acme", 2020)).await;
assert!(matches!(again, Err(TypeqlError::DuplicateRelation { .. })));
// A player that is not stored is refused, naming the role.
let nowhere = employments
    .insert(&employment("ada", "nowhere", 2024))
    .await;
assert!(matches!(
    nowhere,
    Err(TypeqlError::PlayerNotFound { role: "employer", .. })
));

// A role is named by its field, and takes an id of that field's type.
let players = RelationPlayers::<Employment>::new()
    .player(|roles| roles.employee, &ada)
    .player(|roles| roles.employer, &acme);
assert_eq!(
    employments.find_by_players(&players).await?,
    Some(ada_at_acme.clone())
);
let of_ada = employments.of_player(|roles| roles.employee, &ada).await?;
assert_eq!(of_ada, [ada_at_acme.clone()]);

// `update` and `remove` take the relation itself, and find it by the identity it has.
let promoted = Employment {
    title: Some("Principal".to_owned()),
    ..ada_at_acme
};
employments.update(&promoted).await?;
assert!(employments.remove(&promoted).await?);
# Ok(())
# }
```

## Typed role selectors

A role is never a string. `|roles| roles.employee` picks a field of the model's generated
roles, and the id beside it is of the type that field holds: a role the relation does not
have, and a `CompanyId` where a `PersonId` belongs, do not compile.
[`RelationPlayers::of`](crate::RelationPlayers::of) takes the players of a relation you
already hold. A subtype names the roles it inherits the same way.

## By key

A relation with a `#[relation(id)]` field is addressed by that key, with `find`, `exists`
and `delete`, and several may have the same players. These methods do not compile for a
relation without a key, nor `find_by_players` and `delete_by_players` for one with.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use std::collections::BTreeSet;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let contracts = pool.relations::<Contract>();
let contract = Contract {
    number: "C-1".to_owned(),
    employee: PersonId("ada".to_owned()),
    employer: CompanyId("acme".to_owned()),
    witnesses: BTreeSet::from([PersonId("bob".to_owned())]),
    salary: 100,
};
let renewal = Contract {
    number: "C-2".to_owned(),
    salary: 120,
    ..contract.clone()
};
contracts
    .insert_many(&[contract.clone(), renewal.clone()])
    .await?;
assert_eq!(contracts.find(&contract.number).await?, Some(contract));
assert!(contracts.delete(&renewal.number).await?);
assert_eq!(contracts.count().await?, 1);
# Ok(())
# }
```

An `update` of a keyed relation replaces its players too. One without a key is its
players: to give it others, `remove` it and `insert` another.

# Transactions

[`TypeqlPool::transaction`](crate::TypeqlPool::transaction) runs a closure in a write
transaction: committed when it returns `Ok`, rolled back when it returns `Err`. Inside,
repositories and queries come from the transaction, and nothing is stored until it
commits.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use std::collections::BTreeSet;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
# async fn sample(pool: &TypeqlPool, dora: Person) -> TypeqlResult<()> {
let hired = Employment {
    employee: dora.id.clone(),
    employer: CompanyId("acme".to_owned()),
    since: 2024,
    title: None,
};
let employed = pool
    .transaction(async |tx| {
        tx.repository::<Person>().insert(&dora).await?;
        let employments = tx.relations::<Employment>();
        employments.insert(&hired).await?;
        employments.count().await
    })
    .await?;
# let _ = employed;
# Ok(())
# }
```

## Isolation and retry

TypeDB transactions are snapshot-isolated: each reads the database as it was when it
began, and its own writes. When two write what conflicts, the first to commit wins and the
other is refused as [`Conflict`](crate::TypeqlError::Conflict), having written nothing.

`transaction` waits that out: it runs the closure again in a new transaction, up to the
pool's [`ConflictRetry`](crate::ConflictRetry) (three reruns from 10 ms, doubling, a
quarter of each wait randomised, unless configured). So the closure may run several times:
effects outside the database belong after the call returns. A conflict that outlasts the
reruns reaches the caller, and is `retryable`.

Constraints are held at different moments, which decides where a refusal appears:

| Refused | When |
|---|---|
| a taken key or unique value, a value that breaks its constraint | by the statement that writes it |
| a missing required value, too few or too many players in a role | when the transaction commits |
| a conflict with another transaction | by a statement, or when the transaction commits |

After a write is refused the server has closed the transaction: roll it back and begin
again.

## By hand

[`begin`](crate::TypeqlPool::begin) opens a transaction that is the caller's to end, of a
[`TransactionKind`](crate::TransactionKind): `Read`, `Write` or `Schema`. Dropped without
`commit`, it is rolled back. A `Read` transaction has nothing to commit or roll back, and
TypeDB refuses both: [`rollback`](crate::TypeqlTransaction::rollback) closes it, which is
how every read a pool runs on its own ends, with no refusal and nothing logged.
[`BeginOptions`](crate::BeginOptions) sets one transaction's limits over the pool's.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
use std::time::Duration;

use fundamental_typeql::{BeginOptions, TransactionKind};

# async fn sample(pool: &TypeqlPool, eve: Person) -> TypeqlResult<()> {
let quick = BeginOptions::new().timeout(Duration::from_secs(5));
let tx = pool
    .begin_with_options(TransactionKind::Write, &quick)
    .await?;
tx.repository::<Person>().insert(&eve).await?;
assert!(tx.repository::<Person>().exists(&eve.id).await?);
tx.rollback().await?;
assert!(!pool.repository::<Person>().exists(&eve.id).await?);
# Ok(())
# }
```

A pool also implements the engine-neutral traits of `fundamental_db`
([`Transactional`](fundamental_db::Transactional),
[`ConnectionPool`](fundamental_db::ConnectionPool),
[`HealthCheck`](fundamental_db::HealthCheck)), with [`Snapshot`](crate::Snapshot) as its one
isolation level, for code written over any engine.

# Soft delete

A model declared `#[entity(soft_delete)]` or `#[relation(soft_delete)]` (see
[`modelling`](crate::guide::modelling#soft-delete)) can be deleted by marking it. A soft
delete sets the instance's marker, `<label>-deleted-at`, to the moment of the call, by this
process's clock, in UTC. Nothing is removed: the instance keeps everything it owns and
every relation it plays in, and every read leaves it out until it is restored.

This sample is run with the crate's doctests, on the
[in-process backend](crate::guide::testing#without-a-server-the-in-process-backend):

```rust
use fundamental_macros::{Entity, Relation};
use fundamental_typeql::{TypeqlError, TypeqlResult};
use fundamental_typeql_memory::MemoryTypedb;

#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(soft_delete, plays(Authorship::author))]
struct Author {
    #[entity(id)]
    id: String,
    name: String,
}

#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(plays(Authorship::book))]
struct Book {
    #[entity(id)]
    id: String,
}

/// Not soft-deletable itself: it is hidden with its author all the same.
#[derive(Relation, Debug, Clone, PartialEq)]
struct Authorship {
    #[relation(role(Author))]
    author: String,
    #[relation(role(Book))]
    book: String,
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() -> TypeqlResult<()> {
let pool = MemoryTypedb::new()?.pool();
pool.definition()
    .entity::<Author>()
    .entity::<Book>()
    .relation::<Authorship>()
    .define()
    .await?;
let (authors, books) = (pool.repository::<Author>(), pool.repository::<Book>());
let authorships = pool.relations::<Authorship>();
let ada = Author {
    id: "ada".to_owned(),
    name: "Ada".to_owned(),
};
let engines = Book {
    id: "engines".to_owned(),
};
authors.insert(&ada).await?;
books.insert(&engines).await?;
authorships
    .insert(&Authorship {
        author: ada.id.clone(),
        book: engines.id.clone(),
    })
    .await?;

// `true`: this call deleted her. Asked again it deletes nothing, and the first moment stays.
assert!(authors.soft_delete(&ada.id).await?);
assert!(!authors.soft_delete(&ada.id).await?);

// Every read leaves her out, and with her the relation she plays in.
assert_eq!(authors.find(&ada.id).await?, None);
assert!(!authors.exists(&ada.id).await?);
assert_eq!(authors.count().await?, 0);
assert_eq!(authorships.count().await?, 0);

// She is still stored, and read when asked for.
assert_eq!(authors.find_with_deleted(&ada.id).await?, Some(ada.clone()));
assert_eq!(authors.with_deleted().count().await?, 1);
assert_eq!(authors.only_deleted().all().await?, [ada.clone()]);
assert_eq!(authorships.with_deleted().count().await?, 1);

// She still holds her key, and an update does not find her.
let twin = authors.insert(&ada).await;
assert!(matches!(twin, Err(TypeqlError::UniqueViolation { .. })));
let unseen = authors.update(&ada).await;
assert!(matches!(unseen, Err(TypeqlError::NotFound { .. })));

// Restored, she is read again, and so is her authorship.
assert!(authors.restore(&ada.id).await?);
assert_eq!(authors.count().await?, 1);
assert_eq!(authorships.count().await?, 1);

// A model that is not declared `soft_delete` has no marker to set.
let refused = books.soft_delete(&engines.id).await;
assert!(matches!(refused, Err(TypeqlError::NotSoftDeletable { .. })));
# Ok(())
# }
```

## What each operation does

| Operation | On a soft-deletable model | Answers |
|---|---|---|
| `soft_delete(&id)` | marks the instance as deleted now | `true` when this call deleted it; `false` when none is stored or it was deleted already |
| `soft_delete_at(&id, at)` | the same, at a moment the caller holds: for a test, or one moment for several deletes | as `soft_delete` |
| `restore(&id)` | takes the marker away | `true` when the instance is stored, deleted or not |
| `delete(&id)`, `purge(&id)` | removes the instance for good, deleted or not; `purge` is `delete` under the name it has beside a soft delete | `true` when one was stored |
| `find`, `exists`, `all`, `count`, `query` | leave the deleted out | |
| `update` | does not find a deleted instance | [`NotFound`](crate::TypeqlError::NotFound) |
| `find_with_deleted(&id)` | reads the instance, deleted or not | `Option` |
| `with_deleted()` | a repository that reads, counts, queries and updates the deleted too | a repository |
| `only_deleted()` | a repository that sees the deleted and nothing else | a repository |

A relation repository has the same operations. One with a key takes the key; one
identified by its players has `soft_delete_by_players`, `soft_delete_by_players_at`,
`restore_by_players` and `purge_by_players`, which take
[`RelationPlayers`](crate::RelationPlayers).

All of it works inside a transaction, on the repositories the transaction hands out, and a
soft delete that is rolled back deletes nothing. For code written over any engine,
[`TypeqlTransaction`](crate::TypeqlTransaction) implements `fundamental_db`'s
[`RepositoryTransactionSoftDelete`](fundamental_db::RepositoryTransactionSoftDelete).

## What to know

- **A deleted instance is still there.** It holds its key and its `unique` values, so an
  insert under them is a [`UniqueViolation`](crate::TypeqlError::UniqueViolation); a
  deleted relation without a key still holds its players, so the same players again are a
  [`DuplicateRelation`](crate::TypeqlError::DuplicateRelation). `restore` it, or `purge`
  it first.
- **An update never restores.** Through `with_deleted()` an update changes a deleted
  instance, which stays deleted with the moment it had.
- **A relation is hidden with its players.** While any player of a relation is a deleted
  entity, the relation is left out of every read, soft-deletable or not, and comes back
  when the player is restored. `with_deleted()` reads it; `only_deleted()` does not, since
  the relation is not deleted itself.
- **A subtype is deleted by its supertype's marker.** Deleting an `Essayist` hides it from
  the repository of `Essayist` and from a typed query of `Author` alike.
- **`delete` did not change.** It removes, as before, and what a removed entity leaves
  behind is checked as before: a relation left without a required player refuses the
  commit, so `purge` the relations of an entity before the entity.
- **A model that is not soft-deletable** refuses `soft_delete`, `restore` and every read
  of `only_deleted()` with [`NotSoftDeletable`](crate::TypeqlError::NotSoftDeletable)
  (`TYPEQL_030`). `with_deleted()` and `find_with_deleted` read it as usual: it has no
  deleted instances.
- **Hand-written TypeQL is not filtered.** A `typeql!` query and a function match deleted
  instances like any other, unless the query asks: `{Author::alive($a)}` in `typeql!` is
  what a repository leaves the deleted out by, and `{Author::deleted($a)}` what
  `only_deleted()` asks, as
  [`hand_written`](crate::guide::hand_written#soft-deleted-instances-are-matched) shows.

What typed queries do with the deleted is in
[`queries`](crate::guide::queries#soft-deleted-instances).
