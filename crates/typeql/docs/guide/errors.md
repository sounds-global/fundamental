Errors: every code, what it means and what to do.

Every fallible call answers a [`TypeqlError`](crate::TypeqlError), or for migrations a
[`TypeqlMigrationError`](crate::migration::TypeqlMigrationError). Each variant has a
stable code, an HTTP status, a message that is safe to show a user, and a developer
message; the errors convert into `fundamental_db`'s `DatabaseError`, and from there into
an app's own error type, with `?`.

# Reading an error

A server refusal is classified by the server's own stable code (`CNT9`, `STC2`, …), never
by its wording. Three things are kept apart:

- the **message** is for a user, and says nothing of the data;
- the **developer message** names the model, the role or the server's code;
- the **detail** is the server's own account, which can quote the value it refused. It is
  read with [`server_detail`](crate::TypeqlError::server_detail), and is in no log event
  above `trace`. [`server_code`](crate::TypeqlError::server_code) is the server's code.

```rust,no_run
# mod domain { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/people_and_companies/domain.rs")); }
# use domain::*;
# use fundamental_typeql::{TypeqlPool, TypeqlResult};
use fundamental_typeql::TypeqlError;

# async fn sample(pool: &TypeqlPool, person: Person) -> TypeqlResult<bool> {
match pool.repository::<Person>().insert(&person).await {
    Ok(()) => Ok(true),
    // The id or the email is taken: this caller treats it as "already there".
    Err(TypeqlError::UniqueViolation { .. }) => Ok(false),
    Err(other) => Err(other),
}
# }
```

The enum is `#[non_exhaustive]`: a `match` on it keeps a catch-all arm.

# What the data refuses

These reach the caller of an API, as the status says.

| Code | Variant | Status | Meaning | What to do |
|---|---|---|---|---|
| `TYPEQL_001` | `UniqueViolation` | 409 | A key or a `unique` value is owned by another instance (`CNT9`). Refused by the statement. | Tell the user the value is taken, or treat the insert as done. |
| `TYPEQL_002` | `Cardinality` | 400 | An instance owns too few or too many of an attribute, or a role has too few or too many players (`CNT5`). Refused at commit. | Supply what is required. On a delete: remove the relations the entity is required in first. |
| `TYPEQL_003` | `ValueConstraint` | 400 | A value breaks its `regex` (`CNT6`), `range` (`CNT7`) or `values` (`CNT8`). Refused by the statement. | Validate the input; the constraint is on the model's field. |
| `TYPEQL_004` | `TypeMismatch` | 400 | A value is not of the type its attribute holds (`DVL15`). | A hand-written `Query` bound the wrong type, or the schema is behind the models: check `fun migrate check`. |
| `TYPEQL_014` | `NotFound` | 404 | An `update` named an instance that is not stored. | Insert it, or report it gone. |
| `TYPEQL_017` | `PlayerNotFound` | 404 | A relation names, in the role given, the id of an entity that is not stored. Nothing was written. | Store the player first, in the same transaction if need be. |
| `TYPEQL_018` | `NoPlayers` | 400 | A relation has no player in any role; TypeDB would remove it at commit. | Give it a player. |
| `TYPEQL_019` | `DuplicateRelation` | 409 | A relation with no key is already stored with exactly these players. | `update` it instead, or give the relation a `#[relation(id)]` if several are meant. |

# What to wait out

| Code | Variant | Status | Meaning | What to do |
|---|---|---|---|---|
| `TYPEQL_005` | `Conflict` | 409, retryable | The transaction conflicts with one that committed first (`STC2`). Nothing was written. | Run the whole transaction again: [`TypeqlPool::transaction`](crate::TypeqlPool::transaction) does. If it still reaches you, the transactions are too long or too wide. |
| `TYPEQL_007` | `SchemaLocked` | 503, retryable | The schema lock was not free in time (`TXN2`): a migration is running. Nothing ran. | Ask again shortly; `transaction` does. |
| `TYPEQL_006` | `Timeout` | 503 | A transaction or a query outlived its limit (`TXN1`, `TSV17`). Not retryable: the limit says nothing of what ran. | Narrow the query, shorten the transaction, or raise the limit ([`operations`](crate::guide::operations)). |
| `TYPEQL_008` | `Connection` | 503 | The server could not be reached, or the connection or the transaction was closed. Not retryable: a commit whose answer was lost may have been applied. | Check the server and the network; read back before writing again. After a refused write the transaction is closed: begin another. |
| `TYPEQL_033` | `CredentialUnleased` | 503 | A connection leases its credential (`vault_dynamic`) and the vault could not be reached or refused the lease. Nothing was connected. Not retryable; the vault's own error is its source. A served app stops its start with `SERVE_011` over it. | Check the vault, and that the app's policy may read `<mount>/creds/<role>`. |

# What is a defect

These are a 500: the program or the schema is wrong, and a user can do nothing.

| Code | Variant | Meaning | What to do |
|---|---|---|---|
| `TYPEQL_009` | `Decode` | What was stored for an instance is not its model. | The schema and the models drifted: run `fun migrate check`, and migrate. |
| `TYPEQL_010` | `Server` | The server refused with a code that has no variant of its own. With no code and a detail that starts with `the in-process TypeDB engine panicked`, the in-process backend met a query TypeDB panics on: a server would have exited. | Read `server_code()` against TypeDB's error reference. For a panic, the detail names the defect when it is a known one: see [`operations`](crate::guide::operations#known-typedb-defects). |
| `TYPEQL_011` | `UnsupportedValue` | An answer holds a `decimal`, a `duration` or a struct, which no model field can be. | Select something else, or convert it in the query. |
| `TYPEQL_012` | `InvalidBinding` | A `Query` binds a value under a name that is no plain identifier. | Name it with letters, digits and `_`; or use `typeql!`. |
| `TYPEQL_013` | `InvalidModel` | A model cannot be queried: a label TypeQL cannot name, or no key. | Rename the label with `name = "…"`. |
| `TYPEQL_015` | `Config` | The configuration cannot open a connection: the database does not exist, a model's domain has no connection, a CA file is missing. | Fix the settings; the reason says which. |
| `TYPEQL_016` | `UnexpectedAnswer` | A query answered in a shape its caller cannot read. | A `Query` read with the wrong method (`rows` of a `fetch`); otherwise report it. |
| `TYPEQL_020` | `SchemaQuery` | A `define`, `redefine` or `undefine` was handed to a pool as a query. | Change the models and generate a migration. |
| `TYPEQL_021` | `InvalidQuery` | A query's text is not TypeQL, holds a label that cannot be one, or compares two literals (`1 == 0;`), which is refused before it is sent. The transaction stays open. | Only a run-time `Query` and a migration file can be: prefer `typeql!`, which refuses it at compile time. Bind one side of the comparison to a variable, or drop it. |
| `TYPEQL_022` | `Column` | A row could not be read into the type asked for; names the variable. | Make the field's type what the variable holds; `Option` for a `try` variable. |
| `TYPEQL_023` | `Document` | A `fetch` document could not be read into the type asked for; names the path. | Make the type's fields the document's keys. |
| `TYPEQL_024` | `FunctionRecursion` | A function recurses through a negation, a reduction or a single return (`FUN9`). | Rewrite the function so the recursion is in a stream. |
| `TYPEQL_030` | `NotSoftDeletable` | `soft_delete`, `restore` or a read of `only_deleted()` was asked of a model that is not declared `soft_delete`. Nothing was sent. | `delete` it, or declare the model `#[entity(soft_delete)]` / `#[relation(soft_delete)]` and migrate. |
| `TYPEQL_031` | `NoKeyManager` | A model with an encrypted field was written or read through a pool with no key manager, or by a build without the `encryption` feature: by a repository, a typed query, or a hand-written row that reads the model whole ([`hand_written`](crate::guide::hand_written#encrypted-fields-open-only-in-their-model)). Nothing was written. | Attach one with `with_key_manager`, on the pool or on `TypeqlConnections`. |
| `TYPEQL_032` | `Sealed` | An encrypted field was not sealed, or what is stored for it was not opened. Its `refusal` says why: `KeyNotHeld` (the key, or the version an envelope names, is not held by this process), `Decrypt` (the envelope does not authenticate: other key material, another instance or attribute, or a changed value), `Envelope` (the stored value is no envelope), `Unavailable` (the key store failed), `NoKey` (the instance has no key to bind to). | `KeyNotHeld`: give the process the key and every version still in use. `Decrypt`, `Envelope`: the value was written by hand, moved, or its label was changed; write the secret again through a repository. |
| `TYPEQL_034` | `Unconnected` | A pool built only to check configuration ([`TypeqlConnections::unconnected`](crate::TypeqlConnections::unconnected), as `check-config` builds) was asked for a transaction, a health check or the schema. It never connects: nothing was sent, and no server is down. SQL's unconnected pools are lazy and would connect here; a TypeDB one never does. | Do the work with a pool a serve opened, or one from `TypeqlConnections::from_settings`; in a state built for a check, keep the pool and do not use it. |
| `TYPEQL_045` | `ResealInTransaction` | `reseal` was asked of a transaction's repository. A reseal commits batch by batch, in transactions of its own. Nothing was sent. | Ask the pool's repository: `pool.repository::<M>().reseal(&options)`. |
| `TYPEQL_050` | `ConvertInTransaction` | `seal_stored` or `open_stored` was asked of a transaction's repository. A conversion in place commits batch by batch, in transactions of its own. Nothing was sent. | Ask the pool's repository: `pool.repository::<M>().seal_stored(&options)`. |

# Migration errors

[`TypeqlMigrationError`](crate::migration::TypeqlMigrationError), from the generator and
the runner:

| Code | Variant | Meaning | What to do |
|---|---|---|---|
| `TYPEQL_MIG_001` | `InvalidSchema` | The registered models do not make one schema: a label declared two ways, a type named that is not registered, a `regex` registered by hand that a `@regex` cannot hold (empty, or a backslash before a double quote or at its end), a string of a `values` or a `range` registered by hand that TypeDB cannot print back (an odd run of backslashes before a double quote or at its end), a `values` or `range` literal TypeDB does not take (a date there is none of, an offset without minutes) or a `values` that names one value in two spellings, or a rename of a label ciphertexts are bound to (a type with an encrypted field, or the field's attribute). | Fix the registry; the error names the label. Keep the label of what is encrypted. |
| `TYPEQL_MIG_002` | `Reserved` | A label starts with `fundamental-`, which is the ledger's. | Rename the model. |
| `TYPEQL_MIG_003` | `Unparsable` | Schema text (a migration file or the snapshot) is not a `define` query the generator can read. | Fix the hand-written file; never edit the snapshot by hand. |
| `TYPEQL_MIG_004` | `Refused` (409) | The models drop something without saying so; one line for each undeclared change. Nothing is generated. | Declare the rename (`was`) or the retirement (`retired`). |
| `TYPEQL_MIG_005` | `Pending` (409) | The models declare what no migration file makes; lists the statements. | `fun migrate generate <name>`, and commit the files. |
| `TYPEQL_MIG_006` | `Stale` (409) | The snapshot is not the schema after the last migration file; says what disagrees. | Usually two branches each added a migration: generate the later one again on top of the merged files. |
| `TYPEQL_MIG_007` | `Io` | A file could not be read or written. | Check the path and its permissions. |
| `TYPEQL_MIG_008` | `UnsafeName` (400) | A migration's name holds something other than ASCII letters, digits, `.`, `_` and `-`. | Choose another name. |
| `TYPEQL_MIG_009` | `MigrationChanged` (409) | A file was edited after a database ran it. Nothing ran. | Restore the file, and put the change in a new one. |
| `TYPEQL_MIG_010` | `MigrationFailed` | A statement or the commit of a migration was refused; names the migration, the step and the statement. Nothing of it was applied. | Read the server's code below; fix the data or the file, and apply again. |
| `TYPEQL_MIG_011` | `LockHeld` (503, retryable) | The schema lock stayed held for the whole wait. | Another migration or a long write is running: apply again. |
| `TYPEQL_MIG_012` | `Resealed` (409) | A field that is stored became encrypted, or stopped being encrypted, under the label it had; one line for each attribute type. What is stored would not be what the model reads. Nothing is generated. | Convert the field in place, through a transition (`sealing`, `unsealing`), or keep it as it was, add the new one under another name, move each value through a repository, then retire the old one: see [`migrations`](crate::guide::migrations#making-a-stored-field-encrypted). |
| `TYPEQL_MIG_020` | `StillPlain` (409) | A migration gives an attribute type the marker of an encrypted field while a value stored under it is still plain text (`CNT6`); names the migration, the step and the statement. Nothing of it was applied. | Run `seal_stored` on the repository of each model that holds the field marked `sealing`, until `stored_plain()` is 0, and apply again. Code that still writes the field as a plain `String` must be gone first. |
| `TYPEQL_MIG_021` | `StillSealed` (409) | A migration ends the transition of a field that is becoming plain while values stored under it are still envelopes; names the migration, the attribute type and how many. Nothing of it was applied. | Run `open_stored` on the repository of each model that holds the field marked `unsealing`, until `stored_sealed()` is 0, and apply again. Code that still writes the field encrypted must be gone first. |

A refusal outside any one migration (reading the ledger or the schema, opening a
transaction) is the `Database` variant, and carries the [`TypeqlError`](crate::TypeqlError)
above with its own code.

The server's codes a failed migration most often carries:

| Server code | Meaning | What to do |
|---|---|---|
| `SVL46` | A type with instances cannot be removed. | Delete or move the instances in a migration before it. |
| `SVL51` | An ownership or a played role in use cannot be removed. | Remove the values or the links first. |
| `SVL50` | An attribute type's value type cannot change. | Add a new attribute type, copy the values, retire the old one. |
| `CNT5` | A cardinality was tightened below what an instance has. | Fix the data first, or loosen the model. |
| `CNT6` | A `regex` was given to an attribute type that holds a value it does not match. For the marker of an encrypted field: plain text is stored where only ciphertext may be, which a migration reports as `TYPEQL_MIG_020`. | Fix or move the values first. |
| `FUN5` | A hand-written migration defines a function that exists. | Write `redefine fun …` for a function that is already there. Generated migrations and `definition()` choose between `define` and `redefine` themselves. |

From the `fun migrate` commands themselves:

| Code | Meaning | What to do |
|---|---|---|
| `MIGRATE_TYPEQL_001` | The migrate binary was given no TypeDB schema. | Add `typeql = (pool, schema)` to `migrate_main!`. |
| `MIGRATE_TYPEQL_002` | `fun migrate resolve` was asked of a TypeDB migration. | Nothing to resolve: a failed migration applied nothing. Fix it and `apply`. |
| `MIGRATE_008` | `fun migrate check` found files the database has not run. | `fun migrate apply`. |

From `fun keys stale` and `fun keys reseal`, which run the same binary
([retiring a key](crate::guide::operations#retiring-a-key-stale-and-reseal)):

| Code | Meaning | What to do |
|---|---|---|
| `MIGRATE_KEYS_001` | The binary has no SQL, CQL or TypeDB backend. | Nothing to reseal there. |
| `MIGRATE_KEYS_002` | No key manager could be built from the app's `[encryption]` settings. | Configure the keys the models name, or give `migrate_main!` `keys = <expr>`. |
| `MIGRATE_KEYS_003` | `--model` named no model with an encrypted field. | The message lists the models there are. |
| `MIGRATE_KEYS_004` | `--engine` named a backend the binary does not have. | Name one it has, or none. |
| `MIGRATE_KEYS_005` | `stale` counted a stale value. The binary exits 3; `fun keys stale` fails with `CLI_130`. | `fun keys reseal`. |
| `MIGRATE_KEYS_006` | A reseal left a value stale. The binary exits 3; `fun keys reseal` fails with `CLI_131`. | Hold every key its lines name, and run it again. |

# Errors the compiler gives instead

Most mistakes never become one of these. A model that is no TypeDB type, a typed query on
a field that does not exist or on the value of an encrypted one, a `typeql!` query that is
not TypeQL or compares two literals, and a function whose `return` is not its signature do
not compile: see the last section of
[`modelling`](crate::guide::modelling), [`queries`](crate::guide::queries) and
[`hand_written`](crate::guide::hand_written).
