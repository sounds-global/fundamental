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

> **Coming in this release.** Soft delete for TypeDB models is being built and is not
> described yet. This section will say how a model opts in, what a delete then stores, and
> how reads and typed queries treat what was deleted.
