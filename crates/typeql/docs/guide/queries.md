Typed queries: filters, traversals, joins, sorting, paging, aggregates and groups, and what
they ask of soft-deleted and encrypted data.

[`TypeqlRepository::query`](crate::TypeqlRepository::query) starts an
[`EntityQuery`](crate::EntityQuery). Each of its methods takes a closure that is handed
the model's fields, so a field that does not exist, a value of another type and an order
on a type that has none do not compile. Whatever is asked lowers to one TypeQL query, with
every value bound beside the text and never written into it;
[`to_query`](crate::EntityQuery::to_query) shows it.

A query runs when `all`, `first`, `count` or an aggregate is awaited: on the pool in a
read transaction of its own, or inside the transaction its repository came from, where it
sees what the transaction wrote.

# Filters

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let people = pool.repository::<Person>();

let adults: Vec<Person> = people
    .query()
    .filter(|p| p.age.gte(18) & !p.name.starts_with("D"))
    .filter(|p| p.nickname.is_some() | p.skills.contains("notes"))
    .sort_by(|p| p.name.asc())
    .all()
    .await?;

// A shared attribute and a typed id compare as the value they wrap, or as themselves.
let found: Option<Person> = people
    .query()
    .filter(|p| p.email.eq("bob@example.com") | p.id.eq(PersonId("cy".to_owned())))
    .sort_by(|p| p.name.desc())
    .first()
    .await?;
# let _ = (adults, found);
# Ok(())
# }
```

Conditions combine with `&`, `|` (TypeQL's `or`) and `!` (TypeQL's `not`); a second
`filter` adds to the first. What a field can be asked depends on its type:

| On | Conditions |
|---|---|
| a field of one value | `eq`, `ne`, `one_of([…])` |
| a field with an order (numbers, text, dates, times) | `gt`, `gte`, `lt`, `lte` |
| text | `contains` (ignoring case), `starts_with`, `like` (a regex) |
| an `Option` field | `is_some`, `is_none`, and every condition of its value |
| a `BTreeSet` field | `contains(value)`, `is_empty` |
| an [encrypted field](#encrypted-fields) | none; an optional one: `is_some`, `is_none` |

An entity with no value of an optional field meets no comparison on it but `ne`: no age
is not 36 either.

# Traversals

A role an entity plays is a method on its fields (named by `plays`, see
[`modelling`](crate::guide::modelling)), and leads to the relations it plays the role in. A
relation's role leads on to its players. `exists()` asks whether there is any; `any(…)`
whether one meets a condition.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
# let people = pool.repository::<Person>();
// Everyone employed since 2020 by a company named Acme.
let recent_at_acme = people
    .query()
    .filter(|p| {
        p.employments()
            .any(|e| e.since.gte(2020) & e.employer().any(|c| c.name.eq("Acme")))
    })
    .sort_by(|p| p.name.asc())
    .all()
    .await?;

let unemployed = people
    .query()
    .filter(|p| !p.employments().exists())
    .all()
    .await?;
# let _ = (recent_at_acme, unemployed);
# Ok(())
# }
```

A person with two employments that match is one answer: a traversal in a filter asks a
question of the entity, and never multiplies it. A subtype's fields include the fields and
role methods it inherits.

# Joins

`with` joins what a traversal leads to into the answer. Each answer becomes one for every
instance reached, and the query answers tuples: the closures of what follows are handed
the tuple.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
# let people = pool.repository::<Person>();
// Each person with each of their employments and its employer.
let at_bolt: Vec<(Person, Employment, Company)> = people
    .query()
    .with(|p| p.employments())
    .with(|(_, employment)| employment.employer())
    .filter(|(_, _, company)| company.name.eq("Bolt"))
    .sort_by(|(_, employment, _)| employment.since.desc())
    .all()
    .await?;
# let _ = at_bolt;
# Ok(())
# }
```

An entity with nothing to reach has no answer in a join. To keep it, filter with `any`
instead.

# Sorting and paging

`sort_by(|p| p.name.asc())` orders the answers, and a second `sort_by` breaks the ties of
the first. TypeDB's sort is stable and compares strings byte for byte; an answer with no
value of an optional field comes first when ascending. `limit` and `offset` page the
answers, and `first` answers the first or `None`.

Page with a sort: without one, the order of the answers is not promised.

# Aggregates

`count` and `aggregate` reduce every answer to one value. The query's sort, offset and
limit do not apply to them.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let people = pool.repository::<Person>();
let everyone = people.query();

let head_count: u64 = everyone.count().await?;
let oldest: Option<i64> = everyone.aggregate(|p| p.age.max()).await?;
let mean_age: Option<f64> = everyone.aggregate(|p| p.age.mean()).await?;

// What was joined is reduced like any field.
let employed = people.query().with(|p| p.employments());
let first_year: Option<i64> = employed.aggregate(|(_, e)| e.since.min()).await?;
# let _ = (head_count, oldest, mean_age, first_year);
# Ok(())
# }
```

| Reducer | Answers | Of nothing |
|---|---|---|
| `count()` | `u64` | `0` |
| `sum()` | the field's number | `0` |
| `min()`, `max()` | `Option` of the field's value | `None` |
| `mean()`, `median()`, `std()` | `Option<f64>` | `None` |

# Groups

`group_by` groups the answers by a field, and reduces each group; `having` keeps the
groups whose value meets a condition. The answer is a list of the key with its value, in
key order.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
# let people = pool.repository::<Person>();
// Who has been employed at least twice, and how often.
let twice_employed: Vec<(String, u64)> = people
    .query()
    .with(|p| p.employments())
    .group_by(|(p, _)| &p.name)
    .count()
    .having(|employments| employments.gte(2))
    .all()
    .await?;

// The latest hire of each company, by its name.
let latest: Vec<(String, Option<i64>)> = pool
    .repository::<Company>()
    .query()
    .with(|c| c.employment_employer())
    .group_by(|(c, _)| &c.name)
    .aggregate(|(_, e)| e.since.max())
    .all()
    .await?;
# let _ = (twice_employed, latest);
# Ok(())
# }
```

A group key that is an optional field groups the answers with no value under `None`.

# Subtypes

A typed query matches its root with `isa`, so the instances of its subtypes are answers
too, where a repository's own reads are of the exact type. `all` reads each answer as the
root's model, leaving out what only a subtype owns; `all_as` reads each as the variant of
a `#[derive(Subtypes)]` enum its exact type is, whole.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let companies: Vec<AnyCompany> = pool
    .repository::<Company>()
    .query()
    .sort_by(|c| c.name.asc())
    .all_as()
    .await?;
assert!(matches!(
    companies.as_slice(),
    [AnyCompany::Company(_), AnyCompany::Startup(_)]
));
# Ok(())
# }
```

# Soft-deleted instances

A typed query leaves out what was [soft-deleted](crate::guide::repositories#soft-delete),
everywhere in the query and not only at its root:

- the root's deleted instances, in the answers, the counts, the aggregates and the groups;
- a deleted relation, and a relation any of whose players is a deleted entity: a traversal
  does not pass through one (`exists()` is false, `any(…)` does not see it), and a join
  does not reach it;
- a deleted entity at the end of a traversal or a join.

`with_deleted()` reads the deleted too, of the root and of everything a filter or a join
reaches. `only_deleted()` answers the root's deleted instances and no other; what a filter
or a join reaches from them is then read whole, deleted or not, since a deleted entity's
relations are hidden with it from any other read. A query started from
`repository.with_deleted()` or `repository.only_deleted()` starts that way.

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

#[derive(Relation, Debug, Clone, PartialEq)]
#[relation(soft_delete)]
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
let ada = Author {
    id: "ada".to_owned(),
    name: "Ada".to_owned(),
};
let engines = Book {
    id: "engines".to_owned(),
};
authors.insert(&ada).await?;
books.insert(&engines).await?;
let written = Authorship {
    author: ada.id.clone(),
    book: engines.id.clone(),
};
pool.relations::<Authorship>().insert(&written).await?;
authors.soft_delete(&ada.id).await?;

// She is in no answer and no count, and no traversal reaches her or passes through her
// authorship.
assert_eq!(authors.query().count().await?, 0);
let has_an_author = books.query().filter(|b| b.authorship_book().exists());
assert_eq!(has_an_author.count().await?, 0);

// Asked for, the deleted are read: everywhere in the query, or as its root alone.
assert_eq!(authors.query().with_deleted().count().await?, 1);
let has_any_author = books
    .query()
    .with_deleted()
    .filter(|b| b.authorship_book().exists());
assert_eq!(has_any_author.all().await?, [engines]);
let hers = authors
    .query()
    .only_deleted()
    .with(|a| a.authorship_author());
assert_eq!(hers.all().await?, [(ada, written)]);

// What a query denies is in its text: a hand-written query says it with
// `{Author::alive($e)}`, which `typeql!` writes as these statements.
let live = authors.query().count().to_query()?;
assert_eq!(
    live.body(),
    "match\n  $e isa author;\n  not { $e has author-deleted-at $_; };\nreduce $n = count;"
);

// A model with no marker has no deleted instances to ask for.
let refused = books.query().only_deleted().count().await;
assert!(matches!(refused, Err(TypeqlError::NotSoftDeletable { .. })));
# Ok(())
# }
```

# Encrypted fields

TypeDB holds only the ciphertext of an
[encrypted field](crate::guide::modelling#encrypted-fields), and a new one for each write,
so no query can read, match or order its value. What a typed query does with one:

- **It reads it.** `all`, `first`, `all_as` and the models of a join open the secrets of
  the instances they answer, with the pool's key manager; without one the query is refused
  as [`NoKeyManager`](crate::TypeqlError::NoKeyManager). A `count` or an aggregate of
  another field opens nothing.
- **It asks whether one is there.** An optional encrypted field answers `is_some()` and
  `is_none()`, which TypeDB knows without reading the value.
- **Nothing else compiles.** The field's handle has no `eq`, `ne`, `gt`, `one_of`,
  `contains`, `starts_with` or `like`, no `asc` or `desc`, and it cannot key a group or
  feed a reduction. The compiler says why, at the call:
  `an encrypted field cannot be compared, searched or sorted by in a query`.

To find instances by a secret, filter on another field, or read the instances and compare
in the application.

```rust,no_run
use fundamental_core::secrets::SecretString;
use fundamental_macros::Entity;
use fundamental_typeql::{TypeqlPool, TypeqlResult};

#[derive(Entity)]
struct Patient {
    #[entity(id)]
    id: String,
    name: String,
    diagnosis: SecretString,
    insurance: Option<SecretString>,
}

# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let patients = pool.repository::<Patient>();
let uninsured: Vec<Patient> = patients
    .query()
    .filter(|p| p.insurance.is_none() & p.name.starts_with("A"))
    .sort_by(|p| p.name.asc())
    .all()
    .await?;
// Compared in the application, once read.
let with_flu = uninsured
    .iter()
    .filter(|p| p.diagnosis.expose() == "influenza")
    .count();
# let _ = with_flu;
# Ok(())
# }
```

```rust,compile_fail
use fundamental_core::secrets::SecretString;
use fundamental_macros::Entity;
use fundamental_typeql::TypeqlPool;

#[derive(Entity)]
struct Patient {
    #[entity(id)]
    id: String,
    diagnosis: SecretString,
}

fn sample(pool: &TypeqlPool) {
    // error[E0277]: an encrypted field cannot be compared, searched or sorted by in a query
    let _ = pool
        .repository::<Patient>()
        .query()
        .filter(|p| p.diagnosis.eq("influenza"));
}
```

# What the compiler catches

A typed query that cannot be asked does not compile: a field the model does not have; a
comparison with a value of another type; `gt` or a sort on a type with no order; a
traversal through a role the entity does not play; two roles under one traversal name; a
comparison, a search, a sort, a group key or a reduction on an encrypted field.

# When the builder is not enough

The builder asks about one entity and what its relations lead to. A query that starts
from a relation, binds a variable twice, optionally matches (`try`), shapes a nested
document or calls a function is written by hand: see
[`hand_written`](crate::guide::hand_written).
