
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

# Encrypted fields

> **Coming in this release.** Field-level encryption for TypeDB models is being built and
> is not described yet. This section will say how a field is marked, what is stored, and
> what an encrypted field can and cannot be queried by.

# What the compiler catches

A model that cannot be a TypeDB type does not compile, and the error says why:

- **Entities**: no id, two ids or an optional id; a `Vec` field, or a type TypeDB cannot
  hold; `unique` on an `f64`; `regex` on a number; a reserved word as a label; both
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

What the compiler cannot see is the database: that it holds the types the models declare
is the job of [`migrations`](crate::guide::migrations).
