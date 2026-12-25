Hand-written TypeQL: `typeql!`, typed answers, and functions.

What the typed builder cannot say is written as TypeQL, and stays checked.
[`typeql!`](crate::typeql!) holds a query to TypeDB's grammar while the crate compiles,
takes every label from the models, and binds every value.
[`TypeqlPool::query`](crate::TypeqlPool::query) and
[`TypeqlTransaction::query`](crate::TypeqlTransaction::query) run it, and read the answer
into types.

# A query

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
use fundamental_typeql::{TypeqlRow, typeql};

/// A person with one of their employments, as the query selects them.
#[derive(TypeqlRow, Debug, PartialEq)]
struct Employed {
    p: Person,
    since: i64,
    title: Option<String>,
}

# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let from = 2020_i64;
let query = typeql! {
    match
        $p isa {Person};
        $e isa {Employment}, links ({Employment::employee}: $p), has {Employment::since} $since;
        $since >= {from};
        try { $e has {Employment::title} $title; };
    select $p, $since, $title;
    sort $since;
};
let rows: Vec<Employed> = pool.query(&query).rows().await?;
# let _ = rows;
# Ok(())
# }
```

## What `{…}` means

A `{…}` holding Rust is read by where it stands:

| Where | It is | Example | Becomes |
|---|---|---|---|
| after `isa`, `has`, `sub`, `owns`, `label`, and the `.` of a fetched attribute | a **label** | `{Person}`, `{Email}`, `{Person::name}` | `person`, `email`, `person-name` |
| before a `:`, and after `relates` | a **role** | `{Employment::employee}` | `employee` |
| before a `(` | a **function** | `{colleagues}` | `colleagues` |
| everywhere else | a **value**, bound | `{from}`, `{age + 1}` | `$bound_0` |

One form is read by how it is written, wherever a statement may stand:
`{Person::alive($p)}` and `{Person::deleted($p)}`, a model and one variable, are the
statements that keep `$p` when it is not
[soft-deleted](#soft-deleted-instances-are-matched), or when it is.

A label follows its model: rename a field, and the query follows or stops compiling. A
value is any Rust expression of a type a model field can be, or a `&str`. It never becomes
query text: it travels beside the query, and
[`to_typeql`](crate::TypedQuery) shows the text as it is sent, with a `given` stage that
declares each bound variable.

## What is checked

While the crate compiles:

- the syntax, by the grammar of the pinned TypeDB, with the parser's own message;
- every path: `{Persn}` is an unknown type, `{Person::nmae}` an unknown field;
- every value: a type TypeDB cannot hold does not compile;
- that it is no schema query: `define`, `redefine` and `undefine` belong to
  [`migrations`](crate::guide::migrations);
- that no pattern compares two literals, which TypeDB 3.15.0 does not survive (see
  [below](#a-comparison-of-two-literals-is-never-sent));
- the variables of the last `select` or `reduce`, which the query's type keeps, so a row
  struct that reads another does not compile.

What is not checked until the query runs is what only the database knows: that a variable
holds what its field reads it as. A row that does not fit is refused as
[`TypeqlError::Column`](crate::TypeqlError::Column), naming the variable.

## What cannot be written in tokens

The query is lexed by Rust first, so a `'single-quoted'` string, a `#` comment (write
`//`) and a string escape Rust refuses cannot be written. Hand such a query over as a
string, with its values by name; it is checked by the grammar all the same, and its labels
are written out:

```rust
use fundamental_typeql::typeql;

let part = "b";
let query = typeql!(
    "match $p isa person, has email $mail; $mail like '^[a-z]+@'; $mail contains $part; # one
     select $p;",
    part = part,
);
assert_eq!(query.bindings().len(), 1);
```

## A comparison of two literals is never sent

TypeDB 3.15.0 crashes on a query whose `match` pattern compares two literals, such as
`1 == 0;`: the server goes down, and every connection to it with it. So such a query never
reaches a server:

- `typeql!` and `#[typeql::function]` refuse it while the crate compiles;
- a [`Query`](crate::Query) built by hand ([`Query::new`](crate::Query::new),
  [`TypedQuery::from_parts`](crate::TypedQuery::from_parts)) is read the first time it is
  run, and refused with [`TypeqlError::InvalidQuery`](crate::TypeqlError::InvalidQuery)
  (`TYPEQL_021`) before anything is sent. The transaction stays open;
- a statement of a migration file is read the same way, the functions a `define` declares
  included, and the migration fails on it.

The refusal names the statement and says what to write: bind one side to a variable
(`let $x = 1; $x == 0;`), or drop the statement. A comparison with a variable, a bound
value or an expression on a side (`$n == {name}`, `(1) == 1`) is answered and is not
refused. To match nothing, compare a variable (`$p has {Person::id} == {id}` with an id
nobody has), or do not run the query at all.

## A `try` block or an `or` branch that joins is yours to avoid

A second query ends a TypeDB 3.15.0 server, and nothing can refuse it from its text: a
`try` block or a branch of an `or` that joins, such as
`try { $r links (owner: $o); $o has name $n; }`. Match the join outside the block and leave
one statement in each branch (`$r links (owner: $o); try { $o has name $n; };`), or ask
two queries. [`operations`](crate::guide::operations#known-typedb-defects) has the shape,
when it panics and what was seen to hold.

# Reading the answer

A pending query is awaited for its whole [`Answer`](crate::Answer), or read into types:

| Method | Reads | Into |
|---|---|---|
| [`rows`](crate::PendingQuery::rows) | each answer row, by variable name | a [`#[derive(TypeqlRow)]`](derive@crate::TypeqlRow) struct |
| [`tuples`](crate::PendingQuery::tuples) | each answer row, in the order the query selects | a tuple |
| [`documents`](crate::PendingQuery::documents) | each document of a `fetch` | any `serde::Deserialize` type |

A field or a tuple element is a value (`String`, `i64`, a `#[derive(Attribute)]`
newtype, …) for a variable that holds an attribute or a value, an entity or relation model
for one that holds an instance, or an `Option` of either for a variable a `try` may leave
unbound. A row field is read from the variable of its name;
`#[row(variable = "…")]` names another. `TypeqlRow` is two things under one name, as
`serde::Serialize` is: the [trait](trait@crate::TypeqlRow) a row implements, and the
[derive](derive@crate::TypeqlRow) that implements it. One `use` brings both.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult, typeql};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let query = typeql! {
    match $p isa {Person}, has {Person::name} $n, has {Email} $mail;
    select $n, $mail;
    sort $n;
    limit 2;
};
let named: Vec<(String, Email)> = pool.query(&query).tuples().await?;
# let _ = named;
# Ok(())
# }
```

## A nested fetch

A `fetch` shapes each answer as a document, and a subquery in it nests a list. The
document is read into any type that deserializes from it; one that does not fit is refused
as [`TypeqlError::Document`](crate::TypeqlError::Document), naming the path that failed
(`jobs[0].since`).

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult, typeql};
use serde::Deserialize;

/// A person with their employments, as the `fetch` shapes them.
#[derive(Deserialize, Debug, PartialEq)]
struct Profile {
    name: String,
    age: Option<i64>,
    jobs: Vec<Job>,
}

#[derive(Deserialize, Debug, PartialEq)]
struct Job {
    company: String,
    since: i64,
}

# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let query = typeql! {
    match $p isa {Person}, has {Person::name} $n;
    sort $n;
    fetch {
        "name": $n,
        "age": $p.{Person::age},
        "jobs": [
            match
                $e isa {Employment}, links ({Employment::employee}: $p, {Employment::employer}: $c);
                $e has {Employment::since} $s;
                $c has {Company::name} $cn;
            sort $s;
            fetch { "company": $cn, "since": $s };
        ],
    };
};
let profiles: Vec<Profile> = pool.query(&query).documents().await?;
# let _ = profiles;
# Ok(())
# }
```

# Writes

A query whose stages insert, put, update or delete runs in a write transaction. On a pool
that is a transaction of its own, committed, and run again on a conflict; inside a
transaction it joins it.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult, typeql};
# async fn sample(pool: &TypeqlPool) -> TypeqlResult<()> {
let (who, age) = ("cy", 29_i64);
let aged = typeql! {
    match $p isa {Person}, has {Person::id} == {who};
    insert $p has {Person::age} {age};
};
pool.query(&aged).await?;
# Ok(())
# }
```

After `has` and its attribute type, a value is what the attribute holds:
`has {Person::age} {age}` is sent as `has person-age == $bound_1`.

A [`Query`](crate::Query) is the unchecked form: TypeQL text built at run time, with
values bound by name (`Query::new("…").bind("name", value)`). Prefer `typeql!`; a `Query`
is for text that is only known when the program runs. A schema query handed to a pool is
refused either way ([`SchemaQuery`](crate::TypeqlError::SchemaQuery)).

# Functions

A TypeDB function is a query with a name, arguments and a return, stored in the schema,
and it may call itself. In Fundamental it is a Rust signature with a `typeql!` body,
declared with `#[typeql::function]` (the attribute is
[`fundamental_typeql::function`](macro@crate::function)). The domain declares two:
`colleagues`, which answers a stream of people, and `head_count`, which answers one
number.

```rust
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
use fundamental_typeql::TypeqlFunction;

assert_eq!(
    head_count::definition(),
    "fun head_count($company: company) -> integer:\n\
     match $e isa employment, links (employer: $company);\n\
     return count;"
);
```

Each argument is a variable of the body (`$company`). An argument and a returned type is a
value, a `#[derive(Attribute)]` newtype or a model, and the return type says how many
answers there are:

| Return type | In TypeQL | The body ends in |
|---|---|---|
| `Stream<T>` | `-> { T }` | `return { $x };` |
| `T`, `Option<T>` | `-> T` | `return first $x;`, `return last $x;`, or a reduction such as `return count;` |
| `bool` | `-> boolean` | `return check;` |
| a tuple, `Stream<(A, B)>` | several values an answer | `return { $a, $b };` |

The body is checked as `typeql!` checks a query, and its `return` is held to the
signature. It binds no value: what it needs, it takes as an argument.

## One name, three uses

The function's name is three things:

1. **A schema object.** Register it with
   [`TypeqlSchema::function`](crate::migration::TypeqlSchema::function), and migrations
   define it, redefine it when its signature or body changes, and undefine it once it is
   retired. A test's schema takes it with
   [`TypeqlDefinition::function`](crate::TypeqlDefinition::function), which defines or
   redefines it the same way, and is safe to repeat.
2. **An `async fn`** that calls it on a pool or in a transaction, its arguments bound. A
   `Stream` answers a `Vec`.
3. **`{name}` inside `typeql!`**, for a query that calls it.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult, typeql};
# async fn sample(pool: &TypeqlPool, ada: Person, acme: Company) -> TypeqlResult<()> {
let mates: Vec<Person> = colleagues(pool, &ada).await?;
let employed: i64 = head_count(pool, &acme).await?;

// In a transaction, a function sees what the transaction wrote.
let hired = Employment {
    employee: PersonId("cy".to_owned()),
    employer: acme.id.clone(),
    since: 2025,
    title: None,
};
let counted = pool
    .transaction(async |tx| {
        tx.relations::<Employment>().insert(&hired).await?;
        head_count(tx, &acme).await
    })
    .await?;

// Called inside a query: the names of everyone who works with Bob.
let who = "bob";
let query = typeql! {
    match
        $p isa {Person}, has {Person::id} == {who};
        let $mate in {colleagues}($p);
        $mate has {Person::name} $n;
    select $n;
    sort $n;
};
let names: Vec<(String,)> = pool.query(&query).tuples().await?;
# let _ = (mates, employed, counted, names);
# Ok(())
# }
```

A function that recurses through a negation, a reduction or a single return cannot be
stratified, and the schema that holds it is refused when its transaction commits
([`FunctionRecursion`](crate::TypeqlError::FunctionRecursion)).

# Encrypted fields and soft delete

A hand-written query is sent as it is written. Repositories and typed queries leave the
soft-deleted out and open encrypted fields; a `typeql!` query, a [`Query`](crate::Query)
and the body of a function do neither. What each needs is said in the query.

## Soft-deleted instances are matched

A query written by hand matches a
[soft-deleted](crate::guide::repositories#soft-delete) instance like any other, and the
relations a deleted entity plays in. Nothing is left out unless the query says so, and it
says so with one statement, `{Type::alive($v)}`: the model, and the variable that stands
for its instance. It is what a typed query adds on its own, written by the same code.
`{Type::deleted($v)}` is the opposite, what `only_deleted()` asks.

```rust
use fundamental_macros::Entity;
use fundamental_typeql::{TypeqlResult, typeql};
use fundamental_typeql_memory::MemoryTypedb;

#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(soft_delete)]
struct Author {
    #[entity(id)]
    id: String,
    name: String,
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() -> TypeqlResult<()> {
let pool = MemoryTypedb::new()?.pool();
pool.define::<Author>().await?;
let authors = pool.repository::<Author>();
for (id, name) in [("ada", "Ada"), ("bob", "Bob")] {
    let author = Author {
        id: id.to_owned(),
        name: name.to_owned(),
    };
    authors.insert(&author).await?;
}
authors.soft_delete(&"ada".to_owned()).await?;
assert_eq!(authors.count().await?, 1);

// Written by hand, the query answers Ada too.
let everyone = typeql! {
    match $a isa {Author}, has {Author::name} $n;
    select $n;
    sort $n;
};
let names: Vec<(String,)> = pool.query(&everyone).tuples().await?;
assert_eq!(names, [("Ada".to_owned(),), ("Bob".to_owned(),)]);

// Ask for the alive to leave the deleted out.
let live = typeql! {
    match
        $a isa {Author}, has {Author::name} $n;
        {Author::alive($a)};
    select $n;
};
assert_eq!(
    live.to_typeql(),
    "match\n\
     $a isa author, has author-name $n;\n\
     not { $a has author-deleted-at $_; };\n\
     select $n;"
);
let names: Vec<(String,)> = pool.query(&live).tuples().await?;
assert_eq!(names, [("Bob".to_owned(),)]);

// And for the deleted, to read only them.
let gone = typeql! {
    match $a isa {Author}, has {Author::name} $n; {Author::deleted($a)};
    select $n;
};
let names: Vec<(String,)> = pool.query(&gone).tuples().await?;
assert_eq!(names, [("Ada".to_owned(),)]);
# Ok(())
# }
```

What each form becomes, for an `Author` declared `soft_delete`, an `Essayist` that is a
subtype of it, and an `Authorship` declared `soft_delete` whose `author` role an `Author`
plays:

| Written | Becomes |
|---|---|
| `{Author::alive($a)}` | `not { $a has author-deleted-at $_; }` |
| `{Essayist::alive($e)}` | `not { $e has author-deleted-at $_; }`: the marker is the supertype's |
| `{Authorship::alive($w)}` | `not { $w has authorship-deleted-at $_; }; not { $w links ($d_w); $d_w has author-deleted-at $_; }`: a relation is hidden with any of its players, one denial for each marker a player can have |
| `{Author::deleted($a)}` | `$a has author-deleted-at $_` |
| `{Authorship::deleted($w)}` | `$w has authorship-deleted-at $_`: a relation that is only hidden by a deleted player is not deleted itself |

- **Where.** Wherever a statement may stand, followed by its `;`: in a `match`, inside a
  `not`, a `try` or a branch of an `or`, in the `match` of a fetched subquery, and in the
  body of a [function](#functions). Anywhere else the grammar refuses it. The string form,
  `typeql!("…")`, has no `{…}`: there the pattern above is written out.
- **Which model.** The form takes the markers from the model it names, and does not check
  that the variable is an instance of it: name the model the variable is matched as.
- **What does not compile.** `alive` of a model that is not soft-deletable and has no
  soft-deletable player, since it would leave nothing out; `deleted` of a model with no
  marker; and a query that names `$d_w` itself beside an `alive($w)`, or a function that
  takes it as an argument, since that is the variable the form names a deleted player by.
- **What is not covered.** The form speaks of the one variable it is given. A typed query
  also hides what it traverses to and joins; by hand, each variable that should be alive
  is asked for.

Leave the marker itself to the repository: `soft_delete` and `restore` set it and take it
away.

## Encrypted fields open only in their model

A model a hand-written query reads whole is opened as a repository opens it. An attribute
it selects by itself stays as TypeDB holds it:

| Written by hand | Answers |
|---|---|
| a row or a tuple field that reads the whole model (`select $p` into a `Patient`), and a function that returns one | the model, its encrypted fields opened with the pool's key manager: an entity, a subtype and a relation alike. Without a key manager it is refused as [`NoKeyManager`](crate::TypeqlError::NoKeyManager) (`TYPEQL_031`), and a value that does not open as [`Sealed`](crate::TypeqlError::Sealed) (`TYPEQL_032`), as in a repository |
| the attribute by its label (`has patient-diagnosis $d`, `$p.patient-diagnosis` in a `fetch`) | the stored envelope, as a `String`: JSON that names the key, its version and the algorithm beside the ciphertext, and never the secret |
| a pattern on whether the attribute is owned (`not { $p has patient-insurance $i; }`) | as for any attribute |
| `{Patient::diagnosis}`, the field's path | does not compile, and the error says why: a value would follow the label, and comparing it matches nothing while writing it stores the secret in clear. Write the label out |

So a hand-written query finds the instances by what TypeDB can read, and selects them
whole to read their secrets:

```rust
use std::sync::Arc;

use fundamental_core::secrets::SecretString;
use fundamental_encryption::KeyManager;
use fundamental_macros::Entity;
use fundamental_typeql::{TypeqlError, TypeqlResult, typeql};
use fundamental_typeql_memory::MemoryTypedb;

#[derive(Entity)]
struct Patient {
    #[entity(id)]
    id: String,
    #[entity(encrypted = "pii")]
    diagnosis: SecretString,
    insurance: Option<SecretString>,
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
let keys = KeyManager::builder()
    .with_local_key("default", &[2; 32])
    .with_local_key("pii", &[3; 32])
    .build()?;
let keyless = MemoryTypedb::new()?.pool();
let pool = keyless.clone().with_key_manager(Arc::new(keys));
pool.define::<Patient>().await?;
let patients = pool.repository::<Patient>();
let ada = Patient {
    id: "ada".to_owned(),
    diagnosis: SecretString::new("influenza".to_owned()),
    insurance: None,
};
patients.insert(&ada).await?;

// Selected whole, the patient comes back with the diagnosis opened.
let uninsured = typeql! {
    match
        $p isa {Patient};
        not { $p has patient-insurance $i; };
    select $p;
};
let found: Vec<(Patient,)> = pool.query(&uninsured).tuples().await?;
assert_eq!(found[0].0.diagnosis.expose(), "influenza");

// Selected by its label, the attribute is the envelope TypeDB holds.
let stored = typeql! {
    match $p isa {Patient}, has patient-diagnosis $d;
    select $d;
};
let envelopes: Vec<(String,)> = pool.query(&stored).tuples().await?;
assert!(envelopes[0].0.contains(r#""key_id":"pii""#));
assert!(!envelopes[0].0.contains("influenza"));

// A pool with no key manager reads the envelope, and no patient.
let refused: TypeqlResult<Vec<(Patient,)>> = keyless.query(&uninsured).tuples().await;
assert!(matches!(refused, Err(TypeqlError::NoKeyManager { .. })));
assert_eq!(keyless.query(&stored).tuples::<(String,), _>().await?.len(), 1);
# Ok(())
# }
```

Never write an encrypted attribute by hand. A value that is no envelope is refused when the
model is next read ([`Sealed`](crate::TypeqlError::Sealed)), and an envelope copied from
another instance or another attribute does not open: only `insert` and `update` of a
repository seal a secret for the instance that holds it.

# What the compiler catches

- a query that is not TypeQL, with the parser's message;
- a label no model declares, and a value TypeDB cannot hold;
- an encrypted field named as a label, `{Patient::diagnosis}`, with what to write instead;
- a schema query written by hand;
- `{Type::alive($v)}` of a model nothing hides, `{Type::deleted($v)}` of a model with no
  marker, and a variable named as the one `alive` names itself;
- a row struct that reads a variable the query does not select, named in the error:
  ``this row reads `$age`, a variable the query does not select``;
- a function whose `return` is not its signature, or whose signature names a type TypeQL
  cannot.
