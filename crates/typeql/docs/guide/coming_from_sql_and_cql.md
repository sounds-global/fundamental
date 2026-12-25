Coming from SQL or CQL in Fundamental: what maps to what, and what differs on purpose.

The three engines share the framework's habits: a model is a Rust type with a derive, a
pool is the handle on a database, a repository stores one model, values are always bound,
errors carry stable codes, connections are declared under `[database.*]` and routed by a
model's domain, and migrations are files generated from the models. What differs is what
the engine is.

# What maps to what

| | SQL (`fundamental_sql`) | CQL (`fundamental_cql`) | TypeDB (`fundamental_typeql`) |
|---|---|---|---|
| A model | `#[derive(Model)]` + `#[model(sql)]`: a table | `#[derive(Model)]` + `#[model(cql)]`: a table | `#[derive(Entity)]`: an entity type; `#[derive(Relation)]`: a relation type |
| A field | a column | a column | an attribute type the model owns |
| Identity | primary key | partition and clustering key | `#[entity(id)]`, a `@key`; a relation: its players, or `#[relation(id)]` |
| A reference to another model | a foreign key column | a denormalised copy | a relation, each side playing a named role |
| Optional, many | `Option<T>`; a join table | `Option<T>`; a collection column | `Option<T>`; `BTreeSet<T>` |
| Uniqueness | a unique constraint of the table | none beyond the key | `#[entity(unique)]` on the field |
| Value rules | constraints of the table | none | `regex`, `values`, `range` on the field |
| Inheritance | none | none | `#[entity(sub)]`: a subtype owns and plays all its supertype does |
| Settings | `[database.sql]` | `[database.cql]` | `[database.typeql]` |
| Pool | `SqlPool` | `CqlPool` | [`TypeqlPool`](crate::TypeqlPool) |
| Repository | `SqlRepository` | `CqlRepository` | [`TypeqlRepository`](crate::TypeqlRepository), [`TypeqlRelationRepository`](crate::TypeqlRelationRepository) |
| Typed queries | `fundamental_db`'s `QueryBuilder` (`Filter`, `OrderBy`) | by partition and clustering key | [`EntityQuery`](crate::EntityQuery): filters, traversals, joins, aggregates |
| By hand | SQL through `sqlx` | `Cql` statements | [`typeql!`](crate::typeql!), checked at compile time |
| Stored logic | none in the framework | none | functions: `#[typeql::function]` |
| Transactions | yes | batches | yes, snapshot isolation only |
| Migrations | SQL files, generated | CQL files, generated | TypeQL files, generated; forward-only |
| Test fixture | a container, or `fundamental_sql_memory` | a container | a container; an in-process backend is coming |

# What is different on purpose

**An attribute is a type, not a column.** A field of a plain type gets an attribute type
of its owner's own (`person-name`), so two models never share one by accident. Sharing is
a decision: a `#[derive(Attribute)]` newtype is one type whoever owns it.

**A relation is a model, not a column.** There is no foreign key to add to an entity. What
ties two entities is a relation with roles, which can own attributes of its own
(`Employment::since`), take any number of players, and be queried from either side. A
player that is not stored is refused, and deleting an entity takes it out of its
relations: there is no dangling reference to clean up, and no `ON DELETE` to choose.

**Many is a set.** `BTreeSet<T>`, never `Vec<T>`: TypeDB has no lists, and an entity owns
a value once. Order is asked for by a sort, not stored.

**No `NULL`.** An `Option` field that is `None` owns nothing. A comparison on it matches
no instance without a value, and `is_none` asks for exactly those.

**Constraints hold at two moments.** A taken key and a bad value are refused by the
statement, as in SQL. A cardinality is held when the transaction commits, so a transaction
may pass through states that are not valid, and the refusal arrives from `commit`.

**One isolation level, and conflicts are normal.** Every transaction is a snapshot. There
are no row locks and no `SELECT … FOR UPDATE`: two writers that touch the same data are
settled when the second commits, with a [`Conflict`](crate::TypeqlError::Conflict) that
[`TypeqlPool::transaction`](crate::TypeqlPool::transaction) waits out by running the
closure again. Write closures that can run twice.

**One connection, not a pool of them.** A [`TypeqlPool`](crate::TypeqlPool) carries every
transaction on one connection. There is no pool size, and no checkout to wait for.

**A repository reads its exact type; a query reads subtypes too.** SQL and CQL have no
subtypes to ask about. Here `repository::<Company>().all()` leaves start-ups out, and
`repository::<Company>().query().all()` answers them.

**Migrations are forward-only, and never guess.** There are no down files, and no
`resolve`: a migration's statements and its ledger row commit together, so a failure
leaves nothing half done. A rename or a drop is declared on the model (`was`, `retired`);
the generator refuses a diff it would have to guess at. `fun migrate regenerate` and
`rebase` rewrite SQL files only.

**Two engines are two transactions.** A TypeDB transaction cannot be joined to a SQL one.
Where both must change, make the TypeDB write one that can be run again, and let the SQL
side decide whether it is run.

# What is not there

- No offline store: `fundamental_offline` is SQLite, and TypeDB models live on the server.
- No decimal, duration or struct values in a model field.
- Encrypted fields, soft delete and the in-process test backend are coming in this
  release, and are not described yet: see [`modelling`](crate::guide::modelling),
  [`repositories`](crate::guide::repositories) and [`testing`](crate::guide::testing).
