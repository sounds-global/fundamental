Migrations: the models are the schema.

The Rust models are the source of truth. A registry collects them into one schema; the
generator diffs it against the snapshot of the last migration and writes the next
forward-only file; the runner applies the files a database has not run, each exactly once.
The reference is [`fundamental_typeql::migration`](crate::migration).

TypeDB has no migration tool of its own, and `define` only adds. Fundamental writes the
`redefine` and `undefine` a change needs, and refuses to guess: nothing is dropped or
renamed on the evidence of a diff alone.

# The workflow

## 1. Register the models

One function lists every model and function once. The crate's migration test and its
migrate binary share it. This is the worked example's:

```rust
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
use fundamental_typeql::migration::{TypeqlMigrationError, TypeqlSchema};

fn schema() -> TypeqlSchema {
    TypeqlSchema::new()
        .entity::<Person>()
        .entity::<Company>()
        .entity::<Startup>()
        .relation::<Employment>()
        .relation::<Contract>()
        .function::<colleagues>()
        .function::<head_count>()
}

// An entity or a relation brings the attribute types of its fields with it.
let model = schema().model()?;
assert!(model.labels().any(|label| label == "email"));
# Ok::<(), TypeqlMigrationError>(())
```

## 2. Hold one test

`tests/migrations.rs` holds a test named `the_models_are_their_migrations`. In CI it fails
while the models declare what no file makes; `fun migrate generate` runs the same test to
write the next file.

```rust,no_run
use fundamental_typeql::migration::{TypeqlMigrations, TypeqlSchema};

# fn schema() -> TypeqlSchema { TypeqlSchema::new() }
fn migrations() -> TypeqlMigrations {
    TypeqlMigrations::new(schema(), concat!(env!("CARGO_MANIFEST_DIR"), "/migrations"))
}

// #[test]
fn the_models_are_their_migrations() {
    migrations().the_models_are_their_migrations();
}
```

## 3. Generate

After changing a model:

```sh
fun migrate generate add_nickname
```

It needs no database: the models are diffed against the snapshot. Two files change, and
both are committed:

```text
migrations/
  schema.tql                    the schema after the last file, and that file's checksum
  typeql/
    0001_init.up.tql            forward-only, one schema query a statement
    0002_add_nickname.up.tql
```

A generated file is plain TypeQL, one statement a change, in an order the server accepts
(attribute types, then relations and entities, then what they own and play, then
functions). An excerpt of the example's `0001_init.up.tql`:

```text
# Generated from the models by `fun migrate generate`.

define attribute email, value string @regex("^.+@.+$");

define relation employment, relates employee @card(1..1), relates employer @card(1..1);

define entity startup, sub company;

define person owns email @unique @card(1..1);

define person plays employment:employee;
```

## 4. Declare the database in the migrate binary

Beside any other engine, in `src/bin/migrate.rs`:

```text
fundamental::migrate_main! {
    app = "main",
    migrations_dir = "apps/main/migrations",
    guard = MigrationGuard::unenforced(),
    typeql = (fundamental::app::typeql_pool(app, "default").await?, my_app::graph::schema),
}
```

`typeql` takes a pool and the registry function. `fundamental::app::typeql_pool` opens the
pool the app's settings declare, as the app opens it when it serves: the same TLS posture,
and a leased credential from the same vault, renewed and rotated for as long as the pool is
held. Any other `TypeqlPool` does as well. See
[`migrate_main!`](macro@fundamental_macros::migrate_main).

## 5. Run

| Command | For TypeDB |
|---|---|
| `fun migrate generate <name>` | Writes the next file and the snapshot from the models. |
| `fun migrate apply` | Runs the files the database's ledger does not name, in order. Running it again runs nothing. |
| `fun migrate status` | Lists each migration: `applied`, with its time and checksum, or `pending`. |
| `fun migrate check` | Refuses models no file makes (`TYPEQL_MIG_005`, listing the statements) and files not applied (`MIGRATE_008`); reports the statements the live schema is short of. |
| `fun migrate verify` | Checks that the models, the snapshot and the files agree. Nothing is replayed. |
| `fun migrate list` | Lists the files, under the engine `typeql`. |
| `fun migrate create <name> --engine typeql` | Writes an empty, numbered file to fill in by hand. |

An app can also apply its files itself when it starts:

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::TypeqlPool;
# use fundamental_typeql::migration::TypeqlMigrationError;
# async fn sample(pool: &TypeqlPool) -> Result<(), TypeqlMigrationError> {
let applied: Vec<String> = migrations().apply(pool).await?;
// What would still turn the database into the models: empty when it is what they declare.
let drift = migrations().drift(pool).await?;
assert!(drift.is_empty());
# let _ = applied;
# Ok(())
# }
```

# What does not apply to TypeDB

| Command | Why |
|---|---|
| `fun migrate resolve <name>` | Refused (`MIGRATE_TYPEQL_002`). A file's statements and its ledger row commit in one transaction, so a failed migration applied nothing and there is nothing to settle: fix what refused it and run `apply` again. |
| `fun migrate regenerate`, `fun migrate rebase` | Rewrite SQL files only. The TypeDB test says so and checks the models against the files as they are; a TypeDB change goes in a new file. |
| down migrations | There are none. A file is forward-only; undo a change with a new migration. |

# How a file is applied

Every statement of a file and the ledger row that records it are one schema transaction:
both commit, or neither. The ledger is a `fundamental-migration` entity in the database
itself, and labels starting with `fundamental-` are the framework's own
(`TYPEQL_MIG_002`).

- **Exactly once.** TypeDB gives one schema transaction at a time the schema lock. An
  instance that finds it held waits (ten minutes by default,
  [`lock_wait`](crate::migration::TypeqlMigrator::lock_wait)), then reads the ledger again
  under the lock. Several instances starting at once apply each file once.
- **A file never changes.** Each applied file's checksum is recorded, and a file edited
  after it ran refuses the whole run (`TYPEQL_MIG_009`). Put the change in a new file.
- **A failure leaves nothing.** A refused statement or commit names the migration, the
  step and the statement (`TYPEQL_MIG_010`); the schema and the ledger are as they were.

# Safety tiers

Every statement has a [`SafetyTier`](crate::migration::SafetyTier), and a generated file
says it in a comment above each statement that is not safe. Read those before applying.

| Tier | What | Examples |
|---|---|---|
| **safe** | adds something nothing stored can contradict | a new type, an optional ownership, a new role |
| **review** | the stored data may refuse it, or queries must follow it | a cardinality or a constraint tightened, a rename |
| **destructive** | an `undefine` | a type, an ownership, a role or a function that was retired |

A review step is checked against the data by the server: a cardinality tightened below
what an instance owns refuses the commit, and nothing of the file is applied. A
destructive step is generated only for what was declared retired, on the model or in the
registry (see below), and the server refuses it while instances exist.

# Renames and retirements

A diff cannot tell a rename from a drop and an add, so a label that disappears from the
models is never dropped on that evidence. The generator refuses (`TYPEQL_MIG_004`) until
the models say what happened, beside what changed:

```rust
use fundamental_macros::Entity;
use fundamental_typeql::migration::{SchemaModel, TypeqlMigrationError, TypeqlSchema};

/// Was `user`, with a `user-id`; it gave up its fax number on purpose.
#[derive(Entity)]
#[entity(was = "user", retired(owns = ["user-fax"]))]
struct Person {
    #[entity(id, was = "user-id")]
    id: String,
}

let schema = TypeqlSchema::new().entity::<Person>();
assert!(schema.model().is_ok());
# Ok::<(), TypeqlMigrationError>(())
```

| Said with | Meaning | The migration |
|---|---|---|
| `#[entity(was = "…")]`, `#[relation(was = "…")]` on the struct | the type had this label | renames it; its instances keep their data |
| `was = "…"` on a field | the field's own attribute type had this label | renames it |
| `#[attribute(was = "…")]` | a shared attribute type had this label | renames it, for every owner |
| `#[relation(role(Player), was = "…")]` | the role had this name | renames it |
| `retired(owns = ["label", …])` on the struct | the type no longer owns these, on purpose | drops the ownership |
| `#[relation(retired(roles = ["role", …]))]` | the relation no longer relates these | drops the role |
| [`TypeqlSchema::retired`](crate::migration::TypeqlSchema::retired) in the registry | a whole type is gone, with no model left to say so | drops the type |
| [`TypeqlSchema::retired_function`](crate::migration::TypeqlSchema::retired_function) | a function is gone | undefines it |

There are two places to say it, and which one depends on whether a model is left:

- **On the model**, for anything a model still stands for: a type, field or role that was
  renamed, an ownership or a role that was dropped. It sits beside what changed, and
  registering the model reads it. Prefer it.
- **In the registry**, for what no model can say: a whole type that is gone, a function
  that is gone, and a type registered by hand
  ([`entity_type`](crate::migration::TypeqlSchema::entity_type) and its siblings), which
  has no derive to carry `was` or `retired`. The registry has a method for each case:
  [`renamed`](crate::migration::TypeqlSchema::renamed),
  [`renamed_role`](crate::migration::TypeqlSchema::renamed_role),
  [`retired`](crate::migration::TypeqlSchema::retired),
  [`retired_owns`](crate::migration::TypeqlSchema::retired_owns),
  [`retired_role`](crate::migration::TypeqlSchema::retired_role) and
  [`retired_function`](crate::migration::TypeqlSchema::retired_function).

A declaration stays after its migration is written. It does nothing once the snapshot has
caught up, and keeps a database that is several migrations behind explained.

An [encrypted field](crate::guide::modelling#encrypted-fields) is the exception: its
ciphertext is bound to the label of its type and to the label of its attribute, so under a
new label no stored secret would decrypt. `was` on an encrypted field, or on a type that
has one, does not compile, and the registry refuses
[`TypeqlSchema::renamed`](crate::migration::TypeqlSchema::renamed) for those labels
(`TYPEQL_MIG_001`), a supertype's included once any of its subtypes is registered. Keep the
old label with `name = "…"` when the Rust name changes, or add a new field or type and move
the secrets to it by reading and writing them.

# Soft delete and encrypted fields in a migration

Both are part of a model's type, so the generator carries them like any other field.

**Soft delete.** Declaring a model `soft_delete` adds its marker: an attribute type and an
optional ownership, both safe. The instances stored before it are live, and can be
soft-deleted once it is applied.

```text
define attribute person-deleted-at, value datetime-tz;

define person owns person-deleted-at @card(0..1);
```

Apply it before the code that reads the model is deployed: every read of a soft-deletable
model names the marker. Taking `soft_delete` away again is a retirement like any other: the
generator refuses until the model says `retired(owns = ["person-deleted-at"])`, and the
server refuses to drop the ownership while a deleted instance still owns the marker, so
restore or purge those first.

**Encrypted fields.** To TypeDB an encrypted field is a `string` attribute the type owns,
whose attribute type carries the marker of an encrypted field: a `@regex` only the envelope
of a ciphertext matches. A new one is migrated in like any other field, both statements
safe:

```text
define attribute patient-diagnosis, value string @regex("^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"");

define patient owns patient-diagnosis @card(0..1);
```

Generating and applying need no key manager: a migration moves no secret. Changing the key
a field names (`encrypted = "…"`) changes nothing in the schema and generates no migration.
Once applied, the server refuses plain text written under the field by hand (`CNT6`).

# Making a stored field encrypted

A `String` field and a `SecretString` field are both strings to TypeDB, under the same
label. Turn one into the other and every stored value stays what it was: plain text that no
read opens, or, the other way round, ciphertext handed out as the value. The marker makes
that change visible, and the generator refuses it (`TYPEQL_MIG_012`), naming the attribute
type. Nothing is written.

```rust
use fundamental_macros::Entity;
use fundamental_typeql::migration::{TypeqlMigrationError, TypeqlSchema};

mod before {
    #[derive(fundamental_macros::Entity)]
    pub struct Patient {
        #[entity(id)]
        pub id: String,
        pub diagnosis: String,
    }
}

/// The same field, now a secret.
#[derive(Entity)]
struct Patient {
    #[entity(id)]
    id: String,
    diagnosis: fundamental_core::secrets::SecretString,
}

let stored = TypeqlSchema::new().entity::<before::Patient>().model()?;
let refused = TypeqlSchema::new().entity::<Patient>().steps_from(&stored);
assert!(matches!(refused, Err(TypeqlMigrationError::Resealed { .. })));
# Ok::<(), TypeqlMigrationError>(())
```

The values move through a new field, in two migrations with the move between them. It is
what an SQL model does for a column whose type changes: add a new one and move to it.

1. **Add the encrypted field beside the plain one**, under another name and optional, and
   make the plain field optional so that it can be emptied. Generate and apply.

   ```text
   define attribute patient-sealed-diagnosis, value string @regex("^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"");

   redefine patient owns patient-diagnosis @card(0..1);

   define patient owns patient-sealed-diagnosis @card(0..1);
   ```

2. **Move the values** through a repository of a pool that has the key manager. Each update
   seals the value and takes the plain one away, so the loop can be stopped and run again:
   an instance already moved holds no plain value.

   ```rust,no_run
   use fundamental_core::secrets::SecretString;
   use fundamental_macros::Entity;
   use fundamental_typeql::{TypeqlError, TypeqlPool};

   #[derive(Entity)]
   struct Patient {
       #[entity(id)]
       id: String,
       diagnosis: Option<String>,
       sealed_diagnosis: Option<SecretString>,
   }

   # async fn sample(pool: &TypeqlPool) -> Result<(), TypeqlError> {
   let patients = pool.repository::<Patient>();
   for mut patient in patients.all().await? {
       if let Some(diagnosis) = patient.diagnosis.take() {
           patient.sealed_diagnosis = Some(SecretString::new(diagnosis));
           patients.update(&patient).await?;
       }
   }
   # Ok(())
   # }
   ```

3. **Retire the plain field** once none is left: remove it from the model, say
   `retired(owns = ["patient-diagnosis"])` on the struct and
   [`retired("patient-diagnosis")`](crate::migration::TypeqlSchema::retired) in the
   registry, and make the encrypted field required if it is. Generate and apply. The Rust
   field can take the old name back with `#[entity(name = "patient-sealed-diagnosis")]`:
   the stored label is what a ciphertext is bound to, and it stays.

Making an encrypted field plain again is the same move with the two types swapped: read
each secret through the repository and write it to a new plain field.

A database that already holds the field without its marker, or with a marker the models no
longer have, shows in `fun migrate check` and in
[`drift`](crate::migration::TypeqlMigrations::drift) as the statement that gives or takes
it, for review:

```text
define attribute patient-diagnosis value string @regex("^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"");
```

The server gives the marker only when every value stored under the attribute type is an
envelope, and refuses the statement otherwise (`CNT6`).

# What the server will not do

Some changes need the data to move first, in a migration written by hand
(`fun migrate create <name> --engine typeql`, then `fun migrate generate baseline` to
record the snapshot once the files make the models' schema):

- a type with instances cannot be removed (`SVL46`);
- an ownership or a played role that is in use cannot be removed (`SVL51`);
- an attribute type's value type cannot change (`SVL50`).

# In a test

A test needs no files: [`TypeqlPool::definition`](crate::TypeqlPool::definition) declares
the models directly, as [`repositories`](crate::guide::repositories) shows. It is not a migration
and never changes or removes a type.
