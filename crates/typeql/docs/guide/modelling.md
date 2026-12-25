
# Entities and the attributes they own

`#[derive(Entity)]` makes a struct an entity type. Its label is the struct's name in kebab
case, and each field is an attribute the entity owns. TypeDB has no columns: an attribute
is a type of its own, and a field's type is named after the entity and the field, so
`Person::name` is `person-name` and `Company::name` is `company-name`, and the two share
nothing.

```rust
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
use fundamental_core::model::TypeqlEntity;

assert_eq!(
    Person::TYPE.to_string(),
    "entity person, owns person-id @key, owns person-name @card(1..1), \
     owns email @unique @card(1..1), owns person-nickname @card(0..1), \
     owns person-skills @card(0..), owns person-age @card(0..1) @range(0..150), \
     plays employment:employee, plays contract:employee, plays contract:witnesses;"
);
```

## Keys and uniqueness

One field is the entity's id, marked `#[entity(id)]`. It is stored as the entity's `@key`:
required, and owned by one instance only. A repository finds, updates and deletes by it.
`#[entity(unique)]` holds any other field to one owner a value, as `Person::email` is.

## Cardinality

How many values a field holds is its Rust type:

| Field | Holds | In TypeQL |
|---|---|---|
| `T` | exactly one | `@card(1..1)` |
| `Option<T>` | none or one | `@card(0..1)` |
| `BTreeSet<T>` | any number, each once | `@card(0..)` |

A `Vec<T>` does not compile: TypeDB has no lists, and an entity owns a value once. The
cardinality is checked by the server when a transaction commits.

## Value types

A field holds `bool`, an integer, `f64`, `String`, `uuid::Uuid`, a `chrono` date or time
(`NaiveDate`, `NaiveDateTime`, `DateTime<Utc>`, `DateTime<FixedOffset>`), a
`#[derive(Attribute)]` newtype or a `#[derive(Identifier)]` id. A type TypeDB cannot hold
does not compile.

## Constraints

A field's values are limited where it is declared, and the server refuses a value that
breaks a limit as [`TypeqlError::ValueConstraint`](crate::TypeqlError::ValueConstraint):

- `#[entity(regex = "…")]`: a string matches the pattern;
- `#[entity(values("draft", "live"))]`: the value is one of these;
- `#[entity(range(min = 0, max = 150))]`: the value lies between the bounds; either may be
  left out.

A `regex` is in the syntax of Rust's `regex` crate, and is the pattern as the regex engine
reads it: write it as a raw string, `#[entity(regex = r"^\d{3}-\d{2}$")]`, and `\d` is a
digit to the server too. It matches anywhere in the value unless it is anchored with `^`
and `$`. A double quote is written bare (`r#"^"\w+"$"#`); a backslash before one
(`\"`) does not compile, because TypeDB reads `\"` in a `@regex` as the quote alone, and
neither does an empty pattern or one that ends in a lone backslash.

A value of `values` or `range` is the value itself: `values(r"C:\temp", "it's")` lists a
path with one backslash. Two strings do not compile, because TypeDB prints the schema that
holds them as text it cannot read back: one with a single backslash (or three, any odd run)
right before a double quote, and one that ends in such a run.

Every value is compared as the server spells it, whatever spelling declares it, so a model
never differs from its database by a spelling alone: `values(0.10, 1e3)` is `0.1, 1000.0`.
The derive writes a number that way, and refuses one TypeDB cannot hold (an integer past
64 bits, a double that is not finite) and a list that names one value twice. A constraint
registered by hand ([`ValueConstraint`](fundamental_core::model::typeql::ValueConstraint))
takes any TypeQL literal, each read as the server reads it:

| Value | Spelled | Compared as |
|---|---|---|
| integer | `+7`, `007` | `7` |
| double | `1e3`, `0.10`, `2.0` | `1000.0`, `0.1`, `2.0`: never an exponent |
| decimal | `1dec`, `1.50dec` | `1.0dec`, `1.5dec` |
| date | `+2024-01-02` | `2024-01-02` |
| datetime | `2024-01-02T03:04` | `2024-01-02T03:04:00.000000000` |
| datetime-tz | `…T03:04:05Z`, `…+0100`, `… EUROPE/London` | `…T03:04:05.000000000+00:00`, `…+01:00`, `… Europe/London` |
| duration | `P1W`, `P12M`, `PT90S`, `P0D` | `P7D`, `P1Y`, `PT1M30S`, `PT0S` |

A literal keeps its kind (`4` on a `double` stays `4`), and a duration keeps months, days
and time apart: `P1D` is not `PT24H`. A literal TypeDB does not take is refused when the
models are read ([`TypeqlSchema::model`](crate::migration::TypeqlSchema::model),
`TYPEQL_MIG_001`): a date there is none of, an offset without its minutes (`+01`), a decimal
of more than nineteen fractional digits, a duration finer than a nanosecond, a zone that
skips or repeats the local time, and a `values` naming one value in two spellings.

# Shared attribute types

A field of a plain type is stored under a type of its owner's own. A newtype that derives
`Attribute` is one attribute type, stored under its own label whoever owns it: `Email` is
`email` on a person and on a company. Use one when the value means the same thing
everywhere: its constraints then hold for every owner, a query can match it without
knowing the owner (`has {Email} $mail`), and a function can take or return it.

```rust
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
use fundamental_core::model::{TypeqlAttribute, TypeqlEntity};

assert_eq!(
    Email::TYPE.to_string(),
    r#"attribute email, value string @regex("^.+@.+$");"#
);
assert_eq!(
    Company::TYPE.to_string(),
    "entity company, owns company-id @key, owns company-name @card(1..1), \
     owns email @card(0..1), plays employment:employer, plays contract:employer;"
);
```

`#[attribute(...)]` takes `name`, `regex`, `values`, `range`, `independent` (a value
outlives its last owner), `abstract` and `sub(Supertype)`: attribute types inherit too. In
a typed query a newtype field compares as the value it wraps or as itself. See
[`Attribute`](macro@fundamental_macros::Attribute).

# Typed ids

An id is a `#[derive(Identifier)]` newtype, so a `PersonId` is not a `CompanyId`. It is
stored as the value it wraps, and everything that addresses the entity takes it:
`find(&PersonId)`, a role field, a role selector.

The derive needs no attribute in an app that stores its ids in TypeDB alone. It also writes
the SQL and CQL bindings of an id, and only where they can be used: in a crate that depends
on `fundamental_sql` or `fundamental_cql` itself, or, through the umbrella crate, in a
crate that declares a `sql` or `cql` feature of its own and builds with it on. An app with
neither gets neither, and no warning. `#[identifier(no_sql)]` and `no_cql` leave a binding
out where it would be written, for an id whose inner type SQL or CQL cannot hold.

# Relations and roles

`#[derive(Relation)]` makes a struct a relation type. A field marked
`#[relation(role(Player))]` is a role, named after the field, and holds the id of the
entity that plays it; every other field is an attribute the relation owns, exactly as an
entity's is.

```rust
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
use fundamental_core::model::TypeqlRelation;

assert_eq!(
    Employment::TYPE.to_string(),
    "relation employment, relates employee @card(1..1), relates employer @card(1..1), \
     owns employment-since @card(1..1), owns employment-title @card(0..1);"
);
assert_eq!(
    Contract::TYPE.to_string(),
    "relation contract, relates employee @card(1..1), relates employer @card(1..1), \
     relates witnesses @card(0..), owns contract-number @key, \
     owns contract-salary @card(1..1);"
);
```

How many players a role takes is the field's type, as for an attribute: an id for exactly
one, `Option<Id>` for none or one, `BTreeSet<Id>` for any number (`Contract::witnesses`).

## `plays`

A role is declared on both sides. The relation names the player
(`#[relation(role(Person))]`), and the entity names the role
(`#[entity(plays(Employment::employee))]`). Neither compiles without the other, and a role
field must hold its player's id type.

`plays` also names the method a typed query follows the role with. By default it is the
relation and the role in snake case, `employment_employee()`, which never guesses a plural
and never clashes; `plays(Employment::employee as employments)` names it `employments()`.

## Identity: by players, or by a key

A relation is identified by its players, all of them, unless it has a key:

- `Employment` has none. One person is employed once by one company: a second employment
  with exactly the same players is refused as
  [`DuplicateRelation`](crate::TypeqlError::DuplicateRelation), and it is found by its
  players.
- `Contract` marks a field `#[relation(id)]`, stored as its `@key`. It is found by that
  key, and several contracts may have the same players.

Which one a relation is decides what its repository offers, at compile time: see
[`repositories`](crate::guide::repositories).

# Inheritance

A subtype embeds its supertype's model in a field marked `#[entity(sub)]` (or
`#[relation(sub)]`) and declares only what it adds. TypeDB gives it everything its
supertype owns and plays, and its id is its supertype's.

```rust
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
use fundamental_core::model::TypeqlEntity;

assert_eq!(
    Startup::TYPE.to_string(),
    "entity startup, sub company, owns startup-founded @card(1..1);"
);
assert_eq!(Startup::ANCESTORS, [Company::TYPE]);
```

- A role is played by the entity it names and by every subtype of it: a `Startup` is an
  `Employment::employer`, with no `plays` of its own.
- `#[entity(abstract)]` and `#[relation(abstract)]` declare a type with no instances of its
  own. An abstract type cannot be a subtype of a concrete one.
- A repository reads the instances of exactly its type; a typed query on a supertype
  answers its subtypes too. `#[derive(Subtypes)]` on an enum (`AnyCompany`) lists the types
  an answer may be, and `all_as` reads each as its own. Subtypes are open, so an instance
  of a type the enum does not list is refused when it is read, naming the type.

## Role specialisation

A relation subtype may narrow a role it inherits: `specialises = Supertype::role`. Its
players are then in the narrowing role, and the embedded supertype's field is read back as
a copy of it. `abstract` on a role declares one that takes players only through a role
that specialises it.

```rust
use fundamental_core::model::TypeqlRelation;
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(plays(Viewing::viewer))]
struct Reader {
    #[entity(id)]
    id: String,
}

/// Something a reader did.
#[derive(Relation, Debug, PartialEq)]
#[relation(abstract)]
struct Interaction {
    #[relation(role(Reader), abstract)]
    subject: String,
    at: i64,
}

/// The reader looked at something: the subject is the viewer.
#[derive(Relation, Debug, PartialEq)]
struct Viewing {
    #[relation(sub)]
    interaction: Interaction,
    #[relation(role(Reader), specialises = Interaction::subject)]
    viewer: String,
}

assert_eq!(
    Interaction::TYPE.to_string(),
    "relation interaction @abstract, relates subject @abstract @card(1..1), \
     owns interaction-at @card(1..1);"
);
assert_eq!(
    Viewing::TYPE.to_string(),
    "relation viewing, sub interaction, relates viewer as subject @card(1..1);"
);
```

What is checked while the crate compiles: the narrowed role is one the relation inherits,
the narrowing role's player is that role's player or a subtype of it, and it takes no
number of players the inherited role does not.

# Names

A label follows the Rust name, and can be set: `#[entity(name = "…")]` on the struct or a
field, `#[relation(name = "…")]` on the struct, an owned field or a role,
`#[attribute(name = "…")]` on a newtype. A label that changes is a rename, and a rename is
said where it happens (`was = "…"`), so its migration keeps the data: see
[`migrations`](crate::guide::migrations).

# Soft delete

`#[entity(soft_delete)]` and `#[relation(soft_delete)]` declare a model that is deleted by
marking it. The type owns one more attribute, its marker: `<label>-deleted-at`, a
`datetime-tz` it owns none or one of, declared after its fields. No field of the struct
holds it. An instance that owns the marker is deleted; the repository sets it and takes it
away, and every read leaves the deleted out unless asked: see
[`repositories`](crate::guide::repositories#soft-delete).

```rust
use fundamental_core::model::{TypeqlEntity, TypeqlRelation};
use fundamental_macros::{Entity, Relation};

#[derive(Entity)]
#[entity(soft_delete, plays(Authorship::author))]
struct Author {
    #[entity(id)]
    id: String,
    name: String,
}

#[derive(Entity)]
#[entity(plays(Authorship::book))]
struct Book {
    #[entity(id)]
    id: String,
}

#[derive(Relation)]
#[relation(soft_delete)]
struct Authorship {
    #[relation(role(Author))]
    author: String,
    #[relation(role(Book))]
    book: String,
}

assert_eq!(
    Author::TYPE.to_string(),
    "entity author, owns author-id @key, owns author-name @card(1..1), \
     owns author-deleted-at @card(0..1), plays authorship:author;"
);
assert_eq!(
    Authorship::TYPE.to_string(),
    "relation authorship, relates author @card(1..1), relates book @card(1..1), \
     owns authorship-deleted-at @card(0..1);"
);
let of_author = <Author as TypeqlEntity>::SOFT_DELETE;
assert_eq!(of_author.marker(), Some("author-deleted-at"));
// A relation also knows the marker of each player that can be deleted.
let of_authorship = <Authorship as TypeqlRelation>::SOFT_DELETE;
assert_eq!(of_authorship.marker(), Some("authorship-deleted-at"));
assert_eq!(of_authorship.player_markers(), ["author-deleted-at"]);
```

- The marker is part of the model's type, so a definition and a migration carry it: adding
  `soft_delete` to a model is a schema change like any other, and its migration is safe.
- A subtype is deleted by its supertype's marker (`essayist` by `author-deleted-at`).
  Repeating `soft_delete` on the subtype does not compile, nor does a field stored under
  the marker's label.
- A relation is hidden while any of its players is deleted, whether the relation is
  soft-deletable itself or not: an `Authorship` of a deleted `Author` is left out of every
  read until she is restored.
- A deleted instance is still stored. It keeps its key and its `unique` values, so another
  cannot take them, and it still counts towards every cardinality.

# Encrypted fields

A field whose type is a secret is stored encrypted: [`SecretString`] or [`SecretBytes`],
bare or in an `Option`. The type alone says so, as for an SQL model.
`#[entity(encrypted = "…")]` (or `#[relation(encrypted = "…")]`) names the key the field is
sealed under, as the key manager names it; a field that names none is sealed under
`"default"`.

[`SecretString`]: fundamental_core::secrets::SecretString
[`SecretBytes`]: fundamental_core::secrets::SecretBytes

```rust
use fundamental_core::model::TypeqlEntity;
use fundamental_core::secrets::{SecretBytes, SecretString};
use fundamental_macros::Entity;

#[derive(Entity)]
struct Patient {
    #[entity(id)]
    id: String,
    name: String,
    #[entity(encrypted = "pii")]
    diagnosis: SecretString,
    insurance: Option<SecretString>,
    scan: Option<SecretBytes>,
}

// To TypeDB an encrypted field is one more string the entity owns,
assert_eq!(
    Patient::TYPE.to_string(),
    "entity patient, owns patient-id @key, owns patient-name @card(1..1), \
     owns patient-diagnosis @card(1..1), owns patient-insurance @card(0..1), \
     owns patient-scan @card(0..1);"
);
// one that takes only the envelope of a ciphertext.
assert_eq!(
    Patient::ATTRIBUTES[2].to_string(),
    r#"attribute patient-diagnosis, value string @regex("^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"");"#
);
// The labels of the attribute types that hold ciphertext.
assert_eq!(
    Patient::SEALED,
    ["patient-diagnosis", "patient-insurance", "patient-scan"]
);
```

## What is stored

One `string` attribute of the model's own, holding the framework's envelope as text: the
ciphertext, with the id and the version of the key that sealed it and the algorithm. The
plaintext never reaches TypeDB, is never bound to a query and is never written into one.
Each write seals anew, so the same secret is stored as a different value every time.

The attribute type carries the marker of an encrypted field: a `@regex` the derive writes,
which every envelope matches and ordinary text does not
([`SealedField::MARKER`](fundamental_core::model::typeql::SealedField::MARKER)). It is what
tells an encrypted field from a plain `String` in the schema, in the snapshot and in the
database alike:

- TypeDB refuses a value that is no envelope where it is written (`CNT6`, `TYPEQL_003`), so
  hand-written TypeQL cannot put plain text under an encrypted field. A repository still
  refuses to read a stored value that is no envelope (`TYPEQL_032`).
- A field that is stored cannot become encrypted, or plain again, in one step under the
  label it has: the generator refuses (`TYPEQL_MIG_012`). It is converted in place through
  a transition, or its values move through a new field. See
  [`migrations`](crate::guide::migrations#making-a-stored-field-encrypted).

The marker is the framework's: it is not declared, and a `regex` of your own on an
encrypted field does not compile.

## A field in transition: `sealing` and `unsealing`

A stored field changes between plain text and ciphertext where it is, under its label,
through a transition the field declares for as long as both forms are stored:

- `#[entity(sealing)]` on a `SecretString` that was a `String`, with `encrypted = "…"`
  beside it if it names a key. The model reads plain text as it is, opens an envelope, and
  seals what it writes.
- `#[entity(unsealing)]` on a `String` that was a `SecretString`, without `encrypted`. The
  model reads both forms the same way and writes plain text. An envelope is opened under
  the held key it names.

`#[relation(sealing)]` and `#[relation(unsealing)]` do the same on a keyed relation. The
attribute type carries the marker of its transition instead of the one of an encrypted
field ([`SealedField::SEALING`](fundamental_core::model::typeql::SealedField::SEALING),
[`UNSEALING`](fundamental_core::model::typeql::SealedField::UNSEALING)): a `@regex` every
string matches, so the server takes both forms, and the schema says what the type is in
the middle of.

```rust
use fundamental_core::model::TypeqlEntity;
use fundamental_core::secrets::SecretString;
use fundamental_macros::Entity;

#[derive(Entity)]
struct Patient {
    #[entity(id)]
    id: String,
    #[entity(encrypted = "pii", sealing)]
    diagnosis: SecretString,
}

assert_eq!(
    Patient::ATTRIBUTES[1].to_string(),
    r#"attribute patient-diagnosis, value string @regex("^|fundamental-sealing");"#
);
// It is bound and queried as an encrypted field is.
assert_eq!(Patient::SEALED, ["patient-diagnosis"]);
```

A field in transition is held to everything an encrypted field is: it cannot be the id,
`unique`, constrained or in a set, its label cannot be renamed, a query cannot compare or
sort by it, and a relation that has one needs a key. `sealing` is for text: a
`SecretBytes` was never a `String`.

A stored value is an envelope when it starts as one does (`{"ciphertext":"…","key_id":"`,
[`SealedField::is_envelope`](fundamental_core::model::typeql::SealedField::is_envelope)),
which is the test the marker of an encrypted field makes in the server. An envelope that
does not open is refused (`TYPEQL_032`), never read as text; a plain value is read without
a key manager, and an envelope without one is refused (`TYPEQL_031`).

The whole sequence, with the run that converts what is stored and the migrations that
start and end it, is in
[`migrations`](crate::guide::migrations#making-a-stored-field-encrypted).

## What the ciphertext is bound to

An envelope is authenticated with three things: the label of the type that declares the
field, the label of the field's attribute type, and the key of the instance (the
`#[entity(id)]` or `#[relation(id)]` value). Copied onto another instance, or under another
attribute, it does not open. A subtype's instance seals a field it inherits under its
supertype's label, so it opens whichever of the two models reads it.

That binding decides what an encrypted field can be:

| Not allowed | Why | What happens |
|---|---|---|
| `was = "…"` on the field, or on a type that has an encrypted field | no stored value would open under the new label | does not compile; [`TypeqlSchema::renamed`](crate::migration::TypeqlSchema::renamed) refuses the same labels (`TYPEQL_MIG_001`) |
| a relation identified by its players | there is no key to bind to | does not compile: give it a `#[relation(id)]`, or keep the secret on an entity |
| `#[entity(id)]`, `#[relation(id)]` | a ciphertext is new at each write and identifies nothing | does not compile |
| `unique`, `regex`, `values`, `range` | TypeDB would check the ciphertext | does not compile |
| `BTreeSet<SecretString>` | TypeDB could not tell the ciphertexts apart | does not compile |
| another secret type (`SecretJson<T>`, …), or `encrypted` on a field that is no secret | only text and bytes are sealed | does not compile: serialise into a `SecretString` or `SecretBytes` |

To rename what an encrypted field is stored under, keep the stored label with
`name = "…"` when the Rust name changes, or add a new field (or type), read each secret and
write it to the new one, and retire the old: see
[`migrations`](crate::guide::migrations#renames-and-retirements).

## Giving a pool the keys

A pool seals and opens with a key manager of `fundamental_encryption`. Attaching one needs
the `encryption` feature of this crate, which the umbrella turns on with its own
`encryption` feature (its `sql` and `cql` features bring that in too): it adds
`TypeqlPool::with_key_manager` and `TypeqlConnections::with_key_manager`. A registry hands its key manager to every pool it
serves that has none of its own, and a transaction and a repository use their pool's.

This sample is run with the crate's doctests, on the
[in-process backend](crate::guide::testing#without-a-server-the-in-process-backend):

```rust
use std::sync::Arc;

use fundamental_core::secrets::SecretString;
use fundamental_encryption::KeyManager;
use fundamental_macros::Entity;
use fundamental_typeql::{TypeqlError, typeql};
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
// Local keys are for development and tests: an app builds its key manager from its
// settings, with `KeyManager::from_settings(&config.encryption, vault)`.
let keys = KeyManager::builder()
    .with_local_key("pii", &[1; 32])
    .with_local_key("default", &[2; 32])
    .build()?;
let bare = MemoryTypedb::new()?.pool();
bare.define::<Patient>().await?;
let pool = bare.clone().with_key_manager(Arc::new(keys));

let ada = Patient {
    id: "ada".to_owned(),
    diagnosis: SecretString::new("influenza".to_owned()),
    insurance: None,
};
let patients = pool.repository::<Patient>();
patients.insert(&ada).await?;
let found = patients.find(&ada.id).await?.expect("stored");
assert_eq!(found.diagnosis.expose(), "influenza");

// What TypeDB holds is the envelope, which names its key and never the secret.
let held = typeql!("match $p isa patient, has patient-diagnosis $d; select $d;");
let stored: Vec<(String,)> = pool.query(&held).tuples().await?;
assert!(stored[0].0.contains("pii") && !stored[0].0.contains("influenza"));

// A pool with no key manager neither writes nor reads the model.
let keyless = bare.repository::<Patient>();
let refused = keyless.find(&ada.id).await;
assert!(matches!(refused, Err(TypeqlError::NoKeyManager { .. })));
// What touches no secret needs no key.
assert!(keyless.exists(&ada.id).await?);
assert_eq!(keyless.count().await?, 1);
assert_eq!(keyless.query().count().await?, 1);
assert!(keyless.delete(&ada.id).await?);
# Ok(())
# }
```

What is refused, and when:

| Refused as | When |
|---|---|
| [`NoKeyManager`](crate::TypeqlError::NoKeyManager) (`TYPEQL_031`) | a model with an encrypted field is written or read through a pool with no key manager, or by a build without the `encryption` feature. Nothing is written. |
| [`Sealed`](crate::TypeqlError::Sealed) (`TYPEQL_032`) | the key the field or the envelope names is not held; the stored value is no envelope; or the envelope does not authenticate: other key material, another instance, another attribute, or a changed value. Its `refusal` says which. |

A model with no encrypted field needs no key manager, and the schema of one that has them
is defined and migrated without one: only instances are sealed.

## Keys: rotation, and changing a field's key

An envelope names the key and the version that sealed it, and is opened with exactly those,
whatever the field says today. So:

- **A new version of a key.** A key manager that holds versions 1 and 2 of `pii` opens
  what either sealed, and seals under 2. Nothing is rewritten on its own: an instance moves
  to the new version when it is next written (`update`) or resealed. A process that still holds only
  version 1 cannot open what version 2 sealed
  ([`Sealed`](crate::TypeqlError::Sealed), `KeyNotHeld`), so give every process the new
  version before any of them writes with it, and keep the old one for as long as an
  envelope names it.
- **Another key for a field.** Changing `encrypted = "pii"` to `encrypted = "records"` is
  no rename and no schema change. Values sealed under `pii` still open, as long as the key
  manager holds `pii`: the binding (type, attribute, instance) is what must match, not the
  key the field names now. New writes are sealed under `records`.
- **Retiring the old one.** A value under another key or version than its field's current
  one is *stale*. `repository.stale()` counts the instances that hold one, and
  `repository.reseal(&options)` rewrites them under the current key, in batches, beside
  traffic and as often as needed; once nothing is stale the old key or version can leave
  the key manager. See
  [`operations`](crate::guide::operations#retiring-a-key-stale-and-reseal).
- **Other material under the same name and version** opens nothing
  ([`Sealed`](crate::TypeqlError::Sealed), `Decrypt`).

## In queries

TypeDB holds only ciphertext, so a query cannot read the value. A typed query reads the
secrets of the instances it answers, and can ask of an optional encrypted field whether a
value is there; a comparison, a search, a sort, a group key or a reduction on one does not
compile: see [`queries`](crate::guide::queries#encrypted-fields). Hand-written TypeQL opens
the secrets of a model it reads whole, as a repository does, and answers the stored
envelope for an attribute it selects by itself: see
[`hand_written`](crate::guide::hand_written#encrypted-fields-open-only-in-their-model).

# What the compiler catches

A model that cannot be a TypeDB type does not compile, and the error says why:

- **Entities**: no id, two ids or an optional id; a `Vec` field, or a type TypeDB cannot
  hold; `unique` on an `f64`; `regex` on a number, or one a `@regex` cannot hold; a listed value TypeDB cannot print
  back; a reserved word as a label; both
  `domain` and `connection`.
- **Attributes**: a field of an abstract attribute type; a subtype that holds another
  value type than its supertype; an owner's own name for a shared type.
- **Relations**: no role; a role with no player, with two player types, or holding an id
  that is not its player's; a `Vec` of players; a role its player does not declare with
  `plays`, and a `plays` of a role that does not exist or that names another entity.
- **Inheritance**: two supertypes; a subtype with an id of its own, or a field its
  supertype owns already; an abstract subtype of a concrete type; a `Subtypes` variant that
  is no subtype; a `specialises` that names no inherited role, or a role wider than the one
  it narrows.
- **Soft delete**: `soft_delete` on a subtype of a soft-deletable type; a field stored
  under the marker's label.
- **Encrypted fields**: `encrypted` on a field that is no secret; a secret that is the id,
  `unique`, constrained or in a set; a secret type other than `SecretString` and
  `SecretBytes`; an encrypted field on a relation with no key; `was` on an encrypted field
  or on a type that has one.
- **Fields in transition**: `sealing` on a field that is no `SecretString`; `unsealing` on
  one that is no `String`, or beside `encrypted`; both on one field; and what an encrypted
  field refuses.

What the compiler cannot see is the database: that it holds the types the models declare
is the job of [`migrations`](crate::guide::migrations).
