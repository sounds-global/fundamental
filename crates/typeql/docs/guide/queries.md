Typed queries: filters, traversals, joins, sorting, paging, aggregates and groups.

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

# What the compiler catches

A typed query that cannot be asked does not compile: a field the model does not have; a
comparison with a value of another type; `gt` or a sort on a type with no order; a
traversal through a role the entity does not play; two roles under one traversal name.

# When the builder is not enough

The builder asks about one entity and what its relations lead to. A query that starts
from a relation, binds a variable twice, optionally matches (`try`), shapes a nested
document or calls a function is written by hand: see
[`hand_written`](crate::guide::hand_written).
