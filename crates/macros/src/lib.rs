//! Derive and attribute macros for the [Fundamental](https://docs.rs/fundamental) framework.
//!
//! Depend on the umbrella `fundamental` crate, which re-exports them, rather than on this crate.
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]
#![warn(rustdoc::all)]

mod attr;
mod derives;
mod lints_macro;
mod migrations_macro;
mod slugs_macro;
#[cfg(feature = "typeql")]
mod typeql_macro;

use proc_macro::TokenStream;

/// An owner's migrations embedded from its crate: every `migrations/sql/*.up.sql` in name
/// order, the models whose tables they make, and the committed `migrations/schema.json`.
///
/// ```ignore
/// pub static LEASE_MIGRATIONS: EmbeddedMigrations =
///     fundamental_macros::migrations!(owner = "fundamental_lease", models = [LeaseRow, LeaseWorkRow]);
/// ```
///
/// # Attributes
/// - `retired = ["…"]`: tables its files made that no model holds any more; the next
///   generated file drops them.
/// - `drops_by_hand = ["…"]`: hand-written files whose drops no model declares.
/// - `needs_createrole = ["…"]`: files that make a role without looking it up in `pg_roles`.
///
/// A drop or rename passes the migration guard only when a model declares it
/// (`#[model(retired(columns = […]))]`, `#[model(was = "…")]`) or its table is in `retired`.
/// The files are held to the lint levels of the project's `fun.toml` (`[migrations.lints]`).
#[proc_macro]
pub fn migrations(input: TokenStream) -> TokenStream {
    migrations_macro::migrations(input)
}

/// The project's migration lint levels, compiled in from the nearest `fun.toml` at or above
/// the invoking crate, as a `Result<Lints, LintsError>`; the defaults when there is none.
///
/// Compiled in because a migrator runs where its source is not.
///
/// ```ignore
/// guard = MigrationGuard::new(1_000, lints!()?, &[]),
/// ```
#[proc_macro]
pub fn lints(input: TokenStream) -> TokenStream {
    lints_macro::lints(input)
}

/// Declare a page's path segment in each language it is addressed in, as a `pub const
/// PAGE_SLUGS`.
///
/// Each spelling is the word in its own script; the address percent-encodes it. A slug that
/// cannot be read from an address bar is a compile error. A `retired` spelling keeps
/// resolving and is never emitted.
///
/// # Example
/// ```ignore
/// // pages/why.rs  ->  /why, /nl/waarom, /sv/varfor, /ja/%E3%81%AA%E3%81%9C
/// fundamental::slugs! {
///     nl = "waarom",
///     sv = "varfor",
///     ja = "なぜ",
///     retired nl = "waarom-acme",
/// }
///
/// pub fn page() -> impl IntoView { view! { <h1>"Why"</h1> } }
/// ```
#[proc_macro]
pub fn slugs(input: TokenStream) -> TokenStream {
    slugs_macro::slugs(input)
}

/// Derive `fundamental_core::error::Error` for an error enum: a code, message, HTTP status
/// and retryability per variant.
///
/// # Attributes
///
/// - `#[error(code = "...", message = "...", status = N)]` - Error metadata
/// - `#[error(..., retryable)]` - Mark error as retryable
/// - `#[error(..., field = "email")]` - The input field this variant refuses, answered by
///   `field_errors()`
/// - `#[source]` - Mark the source error field for error chaining. An `Option<E>` field is a
///   cause that may be absent: `source()` is the `E` when it holds one and `None` when empty.
/// - `#[from]` - Generate `From<T>` impl for automatic conversion (enables `?` operator)
/// - `#[overrides]` - A field whose value refines the variant's metadata: any Fundamental
///   `Error`, any `ErrorOverride`, or an `Option` of these. The first `Some` wins, in field
///   order.
/// - `#[error_into(Target)]` on the enum - `impl From<Self> for Target` through `AnyError`,
///   losslessly; `Target` needs an `AnyError` catch-all variant.
///
/// A variant without `#[error(...)]` whose sole field is an `AnyError` is the catch-all, with
/// `#[from]` and `#[overrides]` implied; one per enum. Generic bounds are inferred from use;
/// lifetime parameters are refused.
///
/// # Example
///
/// ```ignore
/// use fundamental::Error;
///
/// #[derive(Debug, Error)]
/// pub enum UserError {
///     #[error(code = "USER_001", message = "User not found", status = 404)]
///     NotFound { id: String },
///
///     #[error(code = "USER_002", message = "Email already in use", status = 409)]
///     EmailExists,
///
///     #[error(code = "VALIDATION", message = "Validation failed", status = 400)]
///     Validation(#[from] #[source] ValidationErrors),
/// }
/// ```
///
/// A variant whose cause is present only on some paths keeps one code with an optional source:
///
/// ```
/// use std::error::Error as _;
/// use std::io;
///
/// use fundamental::Error;
///
/// #[derive(Debug, Error)]
/// pub enum PromptError {
///     #[error(code = "PROMPT_001", message = "Prompt failed: {reason}", status = 400)]
///     Failed {
///         reason: String,
///         #[source]
///         source: Option<io::Error>,
///     },
/// }
///
/// let held = PromptError::Failed {
///     reason: "not a terminal".into(),
///     source: Some(io::Error::other("not a terminal")),
/// };
/// assert!(held.source().is_some());
///
/// let empty = PromptError::Failed { reason: "answered 3 of 2".into(), source: None };
/// assert!(empty.source().is_none());
/// ```
///
/// Two variants with the same code do not build:
///
/// ```compile_fail
/// use fundamental::Error;
///
/// #[derive(Debug, Error)]
/// pub enum TwiceError {
///     #[error(code = "TWICE_001", message = "Denied", status = 403)]
///     Denied,
///     #[error(code = "TWICE_001", message = "Missing", status = 403)]
///     Missing,
/// }
/// ```
///
/// ```
/// use fundamental::Error;
///
/// #[derive(Debug, Error)]
/// pub enum OnceError {
///     #[error(code = "ONCE_001", message = "Denied", status = 403)]
///     Denied,
///     #[error(code = "ONCE_002", message = "Missing", status = 403)]
///     Missing,
/// }
/// ```
///
/// ```ignore
/// #[derive(Debug, Error)]
/// #[error_into(DatabaseError)]
/// pub enum SqlError { ... }
///
/// // in DatabaseError:
/// Other(AnyError),
/// ```
#[proc_macro_derive(Error, attributes(error, error_into, source, from, overrides))]
pub fn derive_fundamental_error(input: TokenStream) -> TokenStream {
    derives::error::derive(input)
}

/// Derive `fundamental_core::error::ErrorOverride` for an enum that refines a
/// `#[derive(Error)]` variant's metadata as its `#[overrides]` field.
///
/// A Fundamental `Error` is already an override source and must not derive this.
///
/// # Attributes
///
/// Per-variant `#[overrides(...)]`; every key is optional, and an undeclared key never
/// overrides:
///
/// - `code = "..."` - Override the machine-readable error code
/// - `message = "..."` - Override the user-facing message (static literal)
/// - `developer_message = "..."` - Override the developer message
/// - `status = N` - Override the HTTP status code
/// - `retryable` / `retryable = false` - Override the retryable flag
/// - `exit_code = N` - Override the process exit code
///
/// # Example
///
/// ```no_run
/// use fundamental::{Error, ErrorOverride};
///
/// #[derive(Debug, Clone, Copy, ErrorOverride)]
/// pub enum ConstraintKind {
///     #[overrides(status = 409)]
///     Unique,
///     ForeignKey,
///     NotNull,
///     Check,
/// }
///
/// #[derive(Debug, Error)]
/// pub enum DatabaseError {
///     #[error(code = "DB_003", message = "Query failed", status = 500)]
///     ConstraintViolation {
///         constraint: String,
///         #[overrides]
///         kind: ConstraintKind, // Unique refines the status to 409
///     },
/// }
/// ```
#[proc_macro_derive(ErrorOverride, attributes(overrides))]
pub fn derive_error_override(input: TokenStream) -> TokenStream {
    derives::error_override::derive(input)
}

/// Derive `fundamental_core::Validate` from field attributes, collecting every failure.
///
/// Derivable on a struct with named fields, or on an enum whose variants have named fields;
/// only the active variant's rules run. An error names the field as the wire does
/// (`contact_email`). A tuple variant is refused.
///
/// # Validation Attributes
///
/// - `#[validate(required)]` - Field must not be empty (for strings) or None (for Option)
/// - `#[validate(length(min = N, max = M))]` - String length bounds
/// - `#[validate(range(min = N, max = M))]` - Numeric range bounds
/// - `#[validate(email)]` - Email format validation
/// - `#[validate(url)]` - URL format validation
/// - `#[validate(uuid)]` - UUID format validation
/// - `#[validate(pattern = "regex")]` - Regex pattern validation
/// - `#[validate(alphanumeric)]` - Alphanumeric characters only
/// - `#[validate(ascii)]` - ASCII characters only
/// - `#[validate(one_of("a", "b", "c"))]` - Value must be one of the listed
/// - `#[validate(nested)]` - Validate nested types that implement Validate
/// - `#[validate(custom = "function_name")]` - Custom validation function, named by path
/// - `#[validate(skip)]` - Skip validation for this field
///
/// # Example
///
/// ```no_run
/// use fundamental::Validate;
///
/// #[derive(Validate)]
/// pub struct CreateUserInput {
///     #[validate(email)]
///     pub email: String,
///
///     #[validate(length(min = 8, max = 100))]
///     pub password: String,
///
///     #[validate(length(min = 1, max = 50))]
///     pub name: String,
/// }
/// ```
///
/// ```no_run
/// use fundamental::Validate;
///
/// #[derive(Validate)]
/// pub enum Enquiry {
///     Product {
///         #[validate(required, length(min = 2, max = 200))]
///         organisation: String,
///         #[validate(required, email)]
///         contact_email: String,
///     },
///     MarketOpening {
///         #[validate(required, email)]
///         contact_email: String,
///     },
/// }
/// ```
///
/// A `custom` name that is not a path is a compile error:
///
/// ```
/// # use fundamental::Validate;
/// # use fundamental::core::validate::ValidationErrors;
/// mod rules {
///     pub fn any(_: &str) -> Result<(), fundamental::core::validate::ValidationErrors> { Ok(()) }
/// }
/// #[derive(Validate)]
/// struct Checked {
///     #[validate(custom = "rules::any")]
///     name: String,
/// }
/// ```
///
/// ```compile_fail
/// # use fundamental::Validate;
/// mod rules {
///     pub fn any(_: &str) -> Result<(), fundamental::core::validate::ValidationErrors> { Ok(()) }
/// }
/// #[derive(Validate)]
/// struct Checked {
///     #[validate(custom = "rules::any extra")]
///     name: String,
/// }
/// ```
#[proc_macro_derive(Validate, attributes(validate))]
pub fn derive_validate(input: TokenStream) -> TokenStream {
    derives::validate::derive(input)
}

/// Derive [`Model`] for a domain entity, and its backend traits when a backend is named.
///
/// # Attributes
///
/// Struct-level `#[model(...)]`; `sql` and `cql` are mutually exclusive, `offline` combines
/// with either:
///
/// - `#[model(sql)]` / `#[model(cql)]` / `#[model(offline)]` - Backend binding
/// - `#[model(table = "name")]` - Override the table name (otherwise inferred from the struct name)
/// - `#[model(domain = "name")]` - Named connection / routing key (keyspace or schema comes from that connection)
/// - `#[model(retired(columns = […]))]` - Columns, indexes or checks the model no longer has
/// - `#[model(accept(<lint> = "why"))]` - Accept a warning migration lint on this table
/// - `#[model(colocated = false)]`, `#[model(tablets = N)]`, `#[model(written_by(role = "…"))]` -
///   Placement and writer of the table
///
/// Field-level `#[model(...)]`:
///
/// - `#[model(id)]` - Mark the primary-key field
/// - `#[model(indexed)]` - Add a secondary index on the field
/// - `#[model(partition_key)]` / `#[model(clustering_key)]` - YCQL key parts
/// - `#[model(encrypted)]` - Encrypt the field at rest (see `fundamental_encryption`). On
///   `sql` the column carries the check `fundamental_sealed_<column>`, which only an envelope
///   passes, and on `cql` the migrator records it for the table; either way a stored column
///   that changes between plain and encrypted is refused
/// - `#[model(sealing)]` - On a `SecretString` that was a `String`, on `sql` or `cql`: its
///   stored column is being sealed where it is. The field reads either form and writes
///   envelopes, `seal_stored` on its repository seals what is stored, then `sealing` is
///   removed
/// - `#[model(unsealing)]` - On a `String` that was a `SecretString`, on `sql` or `cql`: the
///   other way, with `open_stored`. Both, the route through a new column, and what `cql`
///   cannot enforce, are in `fundamental_db::migration::generate`
/// - `#[model(unbound)]` - Leave a bookkeeping column out of what the model's encrypted
///   fields are sealed to. On `sql` and `cql`, changing which columns those are is refused
/// - `#[model(rebinding)]` - On `sql` or `cql`: the column is entering what the encrypted
///   fields are sealed to, or with `unbound` leaving it. The model opens either binding and
///   seals to the new one, `rebind` on its repository seals what is stored again, then
///   `rebinding` is removed
/// - `#[model(was = "old")]` - The column's previous name
///
/// # Example
///
/// The primary-key accessor lives on the backend trait (e.g. `SqlModel::id`), so a model
/// without a backend exposes its fields directly:
///
/// ```
/// use fundamental::Model;
///
/// type UserId = u64;
///
/// #[derive(Model)]
/// pub struct User {
///     #[model(id)]
///     pub id: UserId,
///     pub email: String,
/// }
///
/// // The derive generates the base `Model` impl: the `TYPE_NAME` constant.
/// assert_eq!(User::TYPE_NAME, "User");
/// let user = User { id: 1, email: "ada@example.com".into() };
/// assert_eq!(user.id, 1); // a base model exposes its fields directly
/// ```
///
/// Backend examples are tested in [`fundamental_db`] and the per-backend crates:
///
/// ```ignore
/// #[derive(Model)]
/// #[model(sql, table = "users")]   // distributed SQL
/// pub struct User {
///     #[model(id)]
///     pub id: UserId,
///     #[model(indexed)]
///     pub email: String,
/// }
/// ```
///
/// [`Model`]: fundamental_core::Model
/// [`fundamental_db`]: ../fundamental_db/index.html
#[proc_macro_derive(Model, attributes(id, model))]
pub fn derive_model(input: TokenStream) -> TokenStream {
    derives::model::derive(input)
}

/// Derive `fundamental_authz::schema::Namespace` for an enum of relations: a typed Zanzibar
/// object type.
///
/// The namespace is the enum's name in `snake_case` (`#[namespace("…")]` overrides it); each
/// relation is its variant in `snake_case`.
///
/// # Attributes
/// - `#[relation(direct(User, Group#member))]` — tuples stored directly, restricted to these subject shapes.
/// - `#[relation(computed_userset(rel))]` (or a bare `Rel`) — the subjects of another relation on the same object.
/// - `#[relation(tuple_to_userset(tupleset, Target::relation))]` — the cross-object hop.
/// - `union(...)`, `intersection(...)`, `exclusion(include, exclude)`.
/// - `#[relation(skip)]` — no relation, for a verb that is only a [`Scope`](macro@Scope);
///   checking it fails with `AuthzError::UndefinedRelation`.
/// - `#[locked]` — the relation is checked by `TransactionalAuthorizer::check_in_locked`;
///   it must not reach an `exclusion` (`AUTHZ_021`).
///
/// # Example
/// ```ignore
/// #[derive(Namespace)]
/// enum Document {
///     #[relation(direct(User))]                                        Owner,
///     #[relation(union(Owner, tuple_to_userset(Parent, Folder::Viewer)))] Viewer,
///     #[relation(direct(Folder))]                                      Parent,
/// }
/// ```
#[proc_macro_derive(Namespace, attributes(namespace, relation, locked))]
pub fn derive_namespace(input: TokenStream) -> TokenStream {
    derives::namespace::derive(input)
}

/// Derive `fundamental_auth::ScopeSet` for an enum of authorization scopes, each unit
/// variant named `"{prefix}:{variant}"` in `snake_case`, plus `ALL_SCOPES`.
///
/// A route requires them with [`scope(…)`](../fundamental_server/fn.scope.html) and a token
/// grants them with `fundamental_auth::scopes!`. The prefix is the enum's name in
/// `snake_case` less a trailing `Scope` or `Scopes`.
///
/// # Attributes
/// - `#[scope(prefix = "…")]` on the enum — override the prefix.
/// - `#[scope(all = [A, B])]` — a named conjunction of the listed variants.
/// - `#[scope(skip)]` — not grantable and absent from `ALL_SCOPES`; a route guarding on it
///   fails closed. Its mirror is [`#[relation(skip)]`](macro@Namespace).
///
/// # Example
/// ```ignore
/// #[derive(Scope)]
/// enum Credential {
///     Offer,                                  // "credential:offer"
///     Revoke,                                 // "credential:revoke"
///     Suspend,
///     #[scope(all = [Revoke, Suspend])]
///     Lifecycle,                              // both of the above
/// }
/// ```
#[proc_macro_derive(Scope, attributes(scope))]
pub fn derive_scope(input: TokenStream) -> TokenStream {
    derives::scope::derive(input)
}

/// Derive [`TypeqlAttribute`](fundamental_core::model::TypeqlAttribute) for a newtype: one
/// TypeDB attribute type, shared by every model with a field of this type.
///
/// A plain field (`name: String`) is stored under an attribute type of its owner's own. A field
/// of a derived newtype is stored under the newtype's one type, so two models that own it share
/// its values and its constraints. The label is the type's name in kebab case.
///
/// In a typed query a field of the newtype behaves as the value it wraps: it is ordered, text
/// and a number exactly when that value is, and a comparison takes the newtype or the value
/// (`p.email.eq("ada@example.com")`). The derive implements
/// [`ValueNewtype`](fundamental_core::model::typeql::ValueNewtype) for that; an `Ordered` or
/// `Text` impl written by hand for the newtype is one too many.
///
/// # Attributes
/// - `#[attribute(name = "…")]` — the TypeQL label, instead of the type's name.
/// - `#[attribute(was = "…")]` — the label the type had before it was renamed, which a
///   migration reads as a rename and not as a new type.
/// - `#[attribute(independent)]` — a value outlives its last owner.
/// - `#[attribute(abstract)]` — the type has no values of its own, only its subtypes'. A model
///   field of an abstract type does not compile: give it one of the subtypes.
/// - `#[attribute(sub(Supertype))]` — the type is a subtype of `Supertype`, another derived
///   attribute, abstract or not. Checked while the crate compiles: both hold the same value
///   type, and an abstract type has an abstract supertype.
/// - `#[attribute(regex = "…")]` — a string must match the pattern, written as the regex
///   engine reads it (`regex = r"^\d+$"`). An empty pattern, one that ends in a lone backslash
///   and a backslash before a double quote do not compile: TypeDB reads `\"` in a `@regex`
///   as the quote alone, so write the quote bare.
/// - `#[attribute(values("a", "b"))]` — the value is one of these. A string that holds one
///   backslash (any odd run) right before a double quote, or ends in one, does not compile,
///   here or as a bound of `range`: TypeDB prints the schema that holds it as text it cannot
///   read back. A number is written as TypeDB spells it (`1e3` is `1000.0`); an integer past
///   64 bits, a double that is not finite and a list naming one value twice do not compile.
/// - `#[attribute(range(min = 0, max = 150))]` — the value lies between the bounds; either may
///   be left out.
///
/// # Example
/// ```rust
/// use fundamental_core::model::TypeqlAttribute;
/// use fundamental_macros::Attribute;
///
/// #[derive(Attribute)]
/// #[attribute(regex = "^.+@.+$")]
/// struct Email(String);
///
/// assert_eq!(
///     Email::TYPE.to_string(),
///     r#"attribute email, value string @regex("^.+@.+$");"#
/// );
/// ```
///
/// A subtype names its supertype, and holds what it does:
///
/// ```rust
/// use fundamental_core::model::TypeqlAttribute;
/// use fundamental_macros::Attribute;
///
/// #[derive(Attribute)]
/// #[attribute(abstract)]
/// struct Id(String);
///
/// #[derive(Attribute)]
/// #[attribute(sub(Id))]
/// struct PageId(String);
///
/// assert_eq!(Id::TYPE.to_string(), "attribute id @abstract, value string;");
/// assert_eq!(PageId::TYPE.to_string(), "attribute page-id, sub id;");
/// ```
#[proc_macro_derive(Attribute, attributes(attribute))]
pub fn derive_attribute(input: TokenStream) -> TokenStream {
    derives::typeql::attribute::derive(input)
}

/// Derive [`TypeqlEntity`](fundamental_core::model::TypeqlEntity) for a struct: a TypeDB entity
/// type, with each field an attribute it owns.
///
/// The entity's label is the struct's name in kebab case, and a field's attribute type is named
/// after both (`person-name`), so two entities with a `name` field share nothing. A field whose
/// type derives [`Attribute`](macro@Attribute) is stored under that shared type instead. A field
/// is required, an `Option<T>` holds none or one, and a `BTreeSet<T>` any number; a `Vec<T>` is
/// refused, because TypeDB has no lists.
///
/// An entity declares the roles it plays in relations, each as the relation's type and the role's
/// field: `#[entity(plays(Employment::employee))]`. Both sides are checked while the crate
/// compiles: the role must be a `#[relation(role(...))]` field of a [`Relation`](macro@Relation)
/// that names this entity as its player, and a relation whose role names this entity does not
/// compile until the entity declares the role here.
///
/// # Subtypes
/// An entity that is a subtype of another embeds that one's model in a field marked
/// `#[entity(sub)]`, and declares only what it adds: TypeDB gives it everything its supertype
/// owns and plays. Its id is its supertype's, so it has no `#[entity(id)]` of its own; its
/// values are its supertype's, then its own. A chain may be as long as needed:
/// [`ANCESTORS`](fundamental_core::model::TypeqlEntity::ANCESTORS) lists every type above one.
///
/// `#[entity(abstract)]` declares a type with no instances of its own. An abstract type cannot
/// be a subtype of one that is not.
///
/// A role is played by the entity it names and by every subtype of it. The `plays` may be
/// declared by the entity the role names or by any of its supertypes, and a role field holds
/// the same id type whichever of them it names. A query on a supertype returns the instances of
/// its subtypes: [`Subtypes`](macro@Subtypes) reads each as its own type.
///
/// # Soft delete
/// `#[entity(soft_delete)]` makes the entity one that is deleted by marking it. The type owns
/// one more attribute, `<label>-deleted-at`, a `datetime-tz` it holds none or one of, declared
/// after the fields: it is part of [`TYPE`](fundamental_core::model::TypeqlEntity::TYPE) and
/// [`ATTRIBUTES`](fundamental_core::model::TypeqlEntity::ATTRIBUTES), so a definition and a
/// migration carry it, and no field holds it. A field stored under that label does not compile.
/// [`SOFT_DELETE`](fundamental_core::model::TypeqlEntity::SOFT_DELETE) names the marker; the
/// adapter sets it, takes it away, and leaves the instances that own it out of every read
/// unless asked. A subtype is deleted by its supertype's marker, and repeating `soft_delete`
/// on it does not compile.
///
/// ```rust
/// use fundamental_core::model::TypeqlEntity;
/// use fundamental_macros::Entity;
///
/// #[derive(Entity)]
/// #[entity(soft_delete)]
/// struct Draft {
///     #[entity(id)]
///     id: String,
/// }
///
/// assert_eq!(
///     Draft::TYPE.to_string(),
///     "entity draft, owns draft-id @key, owns draft-deleted-at @card(0..1);"
/// );
/// assert_eq!(
///     <Draft as TypeqlEntity>::SOFT_DELETE.marker(),
///     Some("draft-deleted-at")
/// );
/// ```
///
/// # Encrypted fields
/// A field whose type is a secret, `SecretString` or `SecretBytes`, bare or in an `Option`, is
/// encrypted: the type alone says so, as for an SQL model. It is stored as ciphertext under one
/// `string` attribute of the entity's own, and `#[entity(encrypted = "…")]` names the key it is
/// sealed under, `"default"` when it names none. `encrypted` on a field of another type does
/// not compile.
///
/// That attribute type carries the marker of an encrypted field,
/// [`SealedField::MARKER`](fundamental_core::model::typeql::SealedField::MARKER): a `@regex`
/// the derive writes, which only the envelope of a ciphertext matches. TypeDB then refuses
/// plain text written there by hand, and the schema tells an encrypted field from a plain
/// `String`: a stored field that becomes encrypted, or plain again, under the label it has is
/// refused when its migration is generated (`TYPEQL_MIG_012`). The marker is not declared and
/// cannot be taken away.
///
/// ## A field in transition
/// A stored field changes between a `String` and a `SecretString` where it is, under its
/// label, through a transition it declares while both forms are stored:
///
/// - `#[entity(sealing)]` on the `SecretString` a `String` is becoming, with `encrypted = "…"`
///   beside it if it names a key: a stored value that is plain text is read as it is, an
///   envelope is opened, and what is written is sealed.
/// - `#[entity(unsealing)]` on the `String` a `SecretString` is becoming, without `encrypted`:
///   both forms are read the same way, each envelope under the held key it names, and what is
///   written is plain text.
///
/// Its attribute type carries the marker of the transition,
/// [`SealedField::SEALING`](fundamental_core::model::typeql::SealedField::SEALING) or
/// [`UNSEALING`](fundamental_core::model::typeql::SealedField::UNSEALING), which every string
/// matches, and the field is among
/// [`each_field_in_transition`](fundamental_core::model::TypeqlEntity::each_field_in_transition).
/// A stored value is an envelope when
/// [`SealedField::is_envelope`](fundamental_core::model::typeql::SealedField::is_envelope)
/// says so, and one that then does not open is refused, never read as text. A field in
/// transition refuses what an encrypted field refuses, and `sealing` on a type other than
/// `SecretString`, `unsealing` on one other than `String` or beside `encrypted`, or both on
/// one field, do not compile.
///
/// ```rust
/// use fundamental_core::model::TypeqlEntity;
/// use fundamental_core::secrets::SecretString;
/// use fundamental_macros::Entity;
///
/// #[derive(Entity)]
/// struct Patient {
///     #[entity(id)]
///     id: String,
///     #[entity(sealing)]
///     diagnosis: SecretString,
///     #[entity(unsealing)]
///     ward: Option<String>,
/// }
///
/// assert_eq!(
///     Patient::ATTRIBUTES[1].to_string(),
///     r#"attribute patient-diagnosis, value string @regex("^|fundamental-sealing");"#
/// );
/// assert_eq!(
///     Patient::ATTRIBUTES[2].to_string(),
///     r#"attribute patient-ward, value string @regex("^|fundamental-unsealing");"#
/// );
/// ```
///
/// The plaintext is no [`Value`](fundamental_core::model::typeql::Value):
/// [`each_owned`](fundamental_core::model::TypeqlEntity::each_owned) leaves the field out, and
/// [`each_sealed`](fundamental_core::model::TypeqlEntity::each_sealed) hands it to the adapter
/// with the [`SealedField`](fundamental_core::model::typeql::SealedField) it is bound to: the
/// label of the type that declares it, the label of its attribute, and the entity's key.
///
/// TypeDB holds only the ciphertext, a new one for each write, so nothing it would check
/// against the value can be declared: an encrypted field cannot be the id, `unique`,
/// constrained with `regex`, `values` or `range`, or a set. Its query handle is an
/// [`EncryptedField`](fundamental_core::model::typeql::query::EncryptedField) or an
/// [`OptionalEncryptedField`](fundamental_core::model::typeql::query::OptionalEncryptedField):
/// a comparison, a search or a sort key on it does not compile, and says why; an optional one
/// answers `is_some()` and `is_none()`.
///
/// ```rust
/// use fundamental_core::model::TypeqlEntity;
/// use fundamental_core::secrets::SecretString;
/// use fundamental_macros::Entity;
///
/// #[derive(Entity)]
/// struct Patient {
///     #[entity(id)]
///     id: String,
///     #[entity(encrypted = "pii")]
///     diagnosis: SecretString,
///     insurance_number: Option<SecretString>,
/// }
///
/// // A `string` attribute that takes only the envelope of a ciphertext.
/// assert_eq!(
///     Patient::ATTRIBUTES[1].to_string(),
///     r#"attribute patient-diagnosis, value string @regex("^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"");"#
/// );
/// assert_eq!(
///     Patient::TYPE.to_string(),
///     "entity patient, owns patient-id @key, owns patient-diagnosis @card(1..1), \
///      owns patient-insurance-number @card(0..1);"
/// );
/// ```
///
/// # The query handle
///
/// The derive also implements
/// [`Queryable`](fundamental_core::model::typeql::query::Queryable), whose `Fields` is a
/// generated handle a typed query's closures are handed: a field for each field of the struct,
/// named and typed as it is, and a method for each role the entity plays, which leads to the
/// relations it plays it in. The handle is as visible as the struct, its fields as the struct's
/// fields, and it has no name outside the derive: it adds nothing to the module or to the
/// struct.
///
/// The method for a role is named after the relation and the role, both as written in `plays`
/// and in snake case: `plays(Employment::employee)` gives `employment_employee()`. That is
/// never a guess at a plural and never clashes when an entity plays two roles of one relation.
/// `plays(Employment::employee as employments)` names it `employments()` instead; two roles
/// under one name do not compile.
///
/// A subtype's handle has its supertypes' fields and role methods too, and
/// `EntityQuery::all_as` reads a query on a supertype as a [`Subtypes`](macro@Subtypes) enum.
///
/// # Attributes
/// - `#[entity(name = "…")]` on the struct — the TypeQL label, instead of the struct's name.
/// - `#[entity(abstract)]` on the struct — the type has no instances of its own.
/// - `#[entity(soft_delete)]` on the struct — the entity is deleted by marking it with a
///   `<label>-deleted-at` attribute the type then owns.
/// - `#[entity(domain = "…")]` or `#[entity(connection = Type)]` on the struct — the named
///   connection the model is stored through, as the SQL and CQL derives name it; not both.
/// - `#[entity(was = "…")]` on the struct — the label the type had before it was renamed.
///   Refused on an entity with an encrypted field, whose ciphertext is bound to the label.
/// - `#[entity(retired(owns = ["label", …]))]` on the struct — attribute types the entity owned
///   and gave up on purpose, which a migration may then remove.
/// - `#[entity(was = "…")]` on a field — the label its attribute type had before. Only for a
///   type of the entity's own: a shared one says it with `#[attribute(was = "…")]`. Refused
///   on an encrypted field, whose ciphertext is bound to the label.
/// - `#[entity(plays(Relation::role, …))]` on the struct — the roles the entity plays, written
///   into its type in the order declared. The attribute may be repeated.
/// - `#[entity(plays(Relation::role as name))]` — the same, with the query handle's method for
///   the role named `name`.
/// - `#[entity(id)]` on one field — the entity's id, stored as its `@key`. A typed id from
///   [`Identifier`](macro@Identifier) is one, stored as the value it wraps.
/// - `#[entity(sub)]` on one field — the model of the supertype, embedded whole, instead of an
///   id.
/// - `#[entity(unique)]` — no two entities share a value.
/// - `#[entity(name = "…")]` on a field — the label of its attribute type.
/// - `#[entity(regex = "…")]`, `values(…)`, `range(min = …, max = …)` — limits on the values
///   this entity owns. A `regex` is the pattern as the regex engine reads it
///   (`regex = r"^\d{3}-\d{2}$"`), and is held to what
///   [`#[attribute(regex = "…")]`](macro@Attribute) is.
/// - `#[entity(encrypted)]`, `#[entity(encrypted = "…")]` on a field of a secret type — the id
///   of the key it is sealed under, `"default"` without one.
/// - `#[entity(sealing)]` on a `SecretString` — the field was a `String`, and is being
///   encrypted where it is stored: plain text is read too.
/// - `#[entity(unsealing)]` on a `String` — the field was a `SecretString`, and is being
///   decrypted where it is stored: envelopes are read too.
///
/// # Example
/// ```rust
/// use std::collections::BTreeSet;
///
/// use fundamental_core::model::TypeqlEntity;
/// use fundamental_macros::Entity;
///
/// #[derive(Entity)]
/// struct Person {
///     #[entity(id)]
///     id: String,
///     name: String,
///     nickname: Option<String>,
///     tags: BTreeSet<String>,
/// }
///
/// assert_eq!(
///     Person::TYPE.to_string(),
///     "entity person, owns person-id @key, owns person-name @card(1..1), \
///      owns person-nickname @card(0..1), owns person-tags @card(0..);"
/// );
/// ```
///
/// A subtype embeds its supertype and declares what it adds:
///
/// ```rust
/// use fundamental_core::model::TypeqlEntity;
/// use fundamental_macros::Entity;
///
/// #[derive(Entity)]
/// #[entity(abstract)]
/// struct Content {
///     #[entity(id)]
///     id: String,
///     title: String,
/// }
///
/// #[derive(Entity)]
/// struct Post {
///     #[entity(sub)]
///     content: Content,
///     body: String,
/// }
///
/// assert_eq!(
///     Content::TYPE.to_string(),
///     "entity content @abstract, owns content-id @key, owns content-title @card(1..1);"
/// );
/// assert_eq!(
///     Post::TYPE.to_string(),
///     "entity post, sub content, owns post-body @card(1..1);"
/// );
/// assert_eq!(Post::ANCESTORS, [Content::TYPE]);
///
/// let post = Post {
///     content: Content {
///         id: "p1".to_owned(),
///         title: "Notes".to_owned(),
///     },
///     body: "On engines.".to_owned(),
/// };
/// assert_eq!(post.id(), "p1");
/// let mut labels = Vec::new();
/// post.each_owned(&mut |label, _| labels.push(label));
/// assert_eq!(labels, ["content-id", "content-title", "post-body"]);
/// ```
#[proc_macro_derive(Entity, attributes(entity))]
pub fn derive_entity(input: TokenStream) -> TokenStream {
    derives::typeql::entity::derive(input)
}

/// Derive [`TypeqlRelation`](fundamental_core::model::TypeqlRelation) for a struct: a TypeDB
/// relation type, with a field for each role it relates and for each attribute it owns.
///
/// A role field is marked `#[relation(role(Player))]`, where `Player` is the
/// [`Entity`](macro@Entity) that plays the role, and holds that entity's id: bare for exactly
/// one player, in an `Option` for none or one, in a `BTreeSet` for any number. The role is
/// named after its field in kebab case. Every other field is an attribute the relation owns,
/// exactly as an entity's field is: under `employment-since` for a plain value, under the
/// shared type for a field that derives [`Attribute`](macro@Attribute).
///
/// A relation is identified by its players. Mark one owned field `#[relation(id)]` to give it
/// an id of its own, stored as its `@key`. Which of the two it is, is the model's
/// [`Identity`](fundamental_core::model::TypeqlRelation::Identity): a repository finds and
/// deletes a keyed relation by a value of the key's type, and one without a key by its players.
///
/// The derive generates the model's [`Roles`](fundamental_core::model::TypeqlRelation::Roles):
/// a [`RoleHandle`](fundamental_core::model::typeql::RoleHandle) for each role field, named as
/// the field and typed by the id it holds, which a repository's closures name a role by
/// (`|roles| roles.employee`). A subtype's roles include its supertypes'.
///
/// What is checked while the crate compiles: a relation has at least one role; a role field's
/// type is its player's id type; and the player, or a supertype of it, declares the role with
/// `#[entity(plays(Relation::role))]`.
///
/// # Subtypes
/// A relation that is a subtype of another embeds that one's model in a field marked
/// `#[relation(sub)]`, and declares only the roles and attributes it adds. It inherits the
/// others, and its id if its supertype has one. `#[relation(abstract)]` declares a type with
/// no instances of its own, and `abstract` on a role a role that takes players only through a
/// role that specialises it, so no entity has to declare that it plays it. A concrete relation
/// may relate an abstract role too.
///
/// A role may narrow one the relation inherits: `specialises = Supertype::role` names the
/// supertype's field. The relation's players are then in the narrowing role and no longer in
/// the inherited one, so the two fields describe the same players, and **the subtype's field
/// is the one that is stored**: the embedded supertype's field is not written, and is read
/// back as a copy of the subtype's. Checked while the crate compiles: the named field is a
/// role the relation inherits; the narrowing role's player is that role's player or a subtype
/// of it; and it holds no number of players that role does not (a required role cannot be
/// narrowed by an `Option`).
///
/// # Soft delete
/// `#[relation(soft_delete)]` makes the relation one that is deleted by marking it, as
/// `#[entity(soft_delete)]` does an entity: the type owns one more attribute,
/// `<label>-deleted-at`, declared after what it owns. Its
/// [`SOFT_DELETE`](fundamental_core::model::TypeqlRelation::SOFT_DELETE) also names the
/// marker of each player that is soft-deletable, whether the relation is or not: a relation is
/// left out of a read while any of its players is deleted.
///
/// # Encrypted fields
/// An owned field whose type is a secret is encrypted, as [`Entity`](macro@Entity) says. Its
/// ciphertext is bound to the relation's key, so the relation has a `#[relation(id)]`, its own
/// or its supertype's: an encrypted field on a relation identified by its players does not
/// compile. `#[relation(sealing)]` and `#[relation(unsealing)]` put an owned field in
/// transition between a `String` and a `SecretString`, as on an entity, and need the key too.
///
/// # The query handle
/// The derive also implements
/// [`Queryable`](fundamental_core::model::typeql::query::Queryable), as [`Entity`](macro@Entity)
/// does: its handle has a field for each owned field, and for each role a method named as the
/// role's field, which leads to the role's players (`employment.employer()`).
///
/// # Attributes
/// - `#[relation(name = "…")]` on the struct — the TypeQL label, instead of the struct's name.
/// - `#[relation(abstract)]` on the struct — the type has no instances of its own.
/// - `#[relation(soft_delete)]` on the struct — the relation is deleted by marking it with a
///   `<label>-deleted-at` attribute the type then owns.
/// - `#[relation(domain = "…")]` or `#[relation(connection = Type)]` on the struct — the named
///   connection the model is stored through; not both.
/// - `#[relation(was = "…")]` on the struct — the label the type had before it was renamed.
///   Refused on a relation with an encrypted field, whose ciphertext is bound to the label.
/// - `#[relation(retired(owns = ["label", …], roles = ["role", …]))]` on the struct — what the
///   relation owned or related and gave up on purpose.
/// - `#[relation(role(Player), was = "…")]` — the name the role had before it was renamed.
/// - `#[relation(was = "…")]` on an owned field — the label its own attribute type had before.
///   Refused on an encrypted field.
/// - `#[relation(sub)]` on one field — the model of the supertype, embedded whole.
/// - `#[relation(role(Player))]` on a field — a role, played by the entity `Player`.
/// - `#[relation(role(Player), name = "…")]` — the role's name, instead of the field's.
/// - `#[relation(role(Player), abstract)]` — an abstract role.
/// - `#[relation(role(Player), specialises = Supertype::role)]` — the role narrows the one the
///   field `role` of the supertype declares.
/// - `#[relation(id)]` on at most one owned field — the relation's own id, stored as its `@key`.
/// - `#[relation(unique)]` — no two relations share a value.
/// - `#[relation(name = "…")]` on an owned field — the label of its attribute type.
/// - `#[relation(regex = "…")]`, `values(…)`, `range(min = …, max = …)` — limits on the values
///   this relation owns, as on an entity's field.
/// - `#[relation(encrypted)]`, `#[relation(encrypted = "…")]` on an owned field of a secret type
///   — the id of the key it is sealed under, `"default"` without one.
/// - `#[relation(sealing)]` on a `SecretString`, `#[relation(unsealing)]` on a `String` — the
///   owned field is being encrypted, or decrypted, where it is stored.
///
/// # Example
/// ```rust
/// use std::collections::BTreeSet;
///
/// use fundamental_core::model::{TypeqlEntity, TypeqlRelation};
/// use fundamental_macros::{Entity, Relation};
///
/// #[derive(Entity)]
/// #[entity(plays(Employment::employee, Employment::witnesses))]
/// struct Person {
///     #[entity(id)]
///     id: String,
/// }
///
/// #[derive(Entity)]
/// #[entity(plays(Employment::employer))]
/// struct Company {
///     #[entity(id)]
///     id: String,
/// }
///
/// #[derive(Relation)]
/// struct Employment {
///     #[relation(role(Person))]
///     employee: String,
///     #[relation(role(Company))]
///     employer: String,
///     #[relation(role(Person))]
///     witnesses: BTreeSet<String>,
///     since: i64,
/// }
///
/// assert_eq!(
///     Employment::TYPE.to_string(),
///     "relation employment, relates employee @card(1..1), relates employer @card(1..1), \
///      relates witnesses @card(0..), owns employment-since @card(1..1);"
/// );
/// assert_eq!(
///     Person::TYPE.to_string(),
///     "entity person, owns person-id @key, plays employment:employee, \
///      plays employment:witnesses;"
/// );
/// // A player is matched as its entity type, by the attribute that is its key.
/// let employer = Employment::PLAYERS[1];
/// assert_eq!((employer.entity, employer.key), ("company", "company-id"));
/// ```
///
/// A subtype embeds its supertype, and narrows a role of it:
///
/// ```rust
/// use fundamental_core::model::typeql::{OwnedValues, RolePlayers, Value};
/// use fundamental_core::model::{TypeqlEntity, TypeqlRelation};
/// use fundamental_macros::{Entity, Relation};
///
/// #[derive(Entity)]
/// #[entity(plays(Viewing::viewer))]
/// struct Person {
///     #[entity(id)]
///     id: String,
/// }
///
/// #[derive(Relation, Debug, PartialEq)]
/// #[relation(abstract)]
/// struct Interaction {
///     #[relation(role(Person), abstract)]
///     subject: String,
/// }
///
/// #[derive(Relation, Debug, PartialEq)]
/// struct Viewing {
///     #[relation(sub)]
///     interaction: Interaction,
///     #[relation(role(Person), specialises = Interaction::subject)]
///     viewer: String,
/// }
///
/// assert_eq!(
///     Interaction::TYPE.to_string(),
///     "relation interaction @abstract, relates subject @abstract @card(1..1);"
/// );
/// assert_eq!(
///     Viewing::TYPE.to_string(),
///     "relation viewing, sub interaction, relates viewer as subject @card(1..1);"
/// );
///
/// // The narrowing role is the one that is stored, and the supertype's field is read back
/// // as a copy of it.
/// let viewing = Viewing {
///     interaction: Interaction { subject: "ada".to_owned() },
///     viewer: "ada".to_owned(),
/// };
/// let mut players = Vec::new();
/// viewing.each_player(&mut |role, id| players.push((role.to_owned(), id)));
/// assert_eq!(players, [("viewer".to_owned(), Value::String("ada".to_owned()))]);
/// let read = Viewing::from_parts(&mut RolePlayers::new(players), &mut OwnedValues::default());
/// assert_eq!(read, Ok(viewing));
/// ```
#[proc_macro_derive(Relation, attributes(relation))]
pub fn derive_relation(input: TokenStream) -> TokenStream {
    derives::typeql::relation::derive(input)
}

/// Derive [`TypeqlSubtypes`](fundamental_core::model::TypeqlSubtypes) for an enum: the entity
/// or relation types a read of their supertype is decoded into.
///
/// A TypeDB query on a type returns the instances of its subtypes too. The enum has one
/// variant for each type an instance can be, which holds that type's [`Entity`](macro@Entity)
/// or [`Relation`](macro@Relation) model; `from_parts` takes the label of an instance's exact
/// type and builds the variant that holds it. A repository's and a typed query's `all_as` read
/// a supertype this way.
///
/// What is checked while the crate compiles: every variant holds the supertype or a model
/// below it, however many types lie between; none holds an abstract type, which no instance is
/// of exactly; and no model is listed twice.
///
/// What cannot be checked is that the list is complete. Subtypes are open: another crate, or
/// the database, may hold one the enum does not list. An instance of an unlisted type is
/// refused when it is read, with
/// [`DecodeRefusal::UnlistedType`](fundamental_core::model::typeql::DecodeRefusal::UnlistedType),
/// which names the type.
///
/// # Attributes
/// - `#[subtypes(of = Supertype)]` on the enum — the entity or relation whose subtypes the
///   variants are.
///
/// # Example
/// ```rust
/// use fundamental_core::model::typeql::{DecodeRefusal, OwnedValues, RolePlayers, Value};
/// use fundamental_core::model::{TypeqlEntity, TypeqlSubtypes};
/// use fundamental_macros::{Entity, Subtypes};
///
/// #[derive(Entity, Debug, PartialEq)]
/// #[entity(abstract)]
/// struct Content {
///     #[entity(id)]
///     id: String,
/// }
///
/// #[derive(Entity, Debug, PartialEq)]
/// struct Post {
///     #[entity(sub)]
///     content: Content,
///     body: String,
/// }
///
/// #[derive(Entity, Debug, PartialEq)]
/// struct Page {
///     #[entity(sub)]
///     content: Content,
/// }
///
/// #[derive(Subtypes, Debug, PartialEq)]
/// #[subtypes(of = Content)]
/// enum AnyContent {
///     Post(Post),
///     Page(Page),
/// }
///
/// assert_eq!(AnyContent::VARIANTS, ["post", "page"]);
///
/// let nobody = || RolePlayers::new(Vec::new());
/// let owned = OwnedValues::new(vec![("content-id".to_owned(), Value::String("c1".to_owned()))]);
/// let read = AnyContent::from_parts("page", nobody(), owned);
/// assert_eq!(
///     read,
///     Ok(AnyContent::Page(Page { content: Content { id: "c1".to_owned() } }))
/// );
///
/// // A subtype the enum does not list is refused by its label.
/// let unlisted = AnyContent::from_parts("video", nobody(), OwnedValues::default());
/// assert_eq!(unlisted, Err(DecodeRefusal::unlisted_type("content", "video")));
/// ```
#[proc_macro_derive(Subtypes, attributes(subtypes))]
pub fn derive_subtypes(input: TokenStream) -> TokenStream {
    derives::typeql::subtypes::derive(input)
}

/// Derive [`Identifier`](fundamental_core::model::Identifier) for a newtype id, with
/// `From<Inner>`, `Display`, the detected sqlx and CQL bindings, and
/// [`ValueNewtype`](fundamental_core::model::typeql::ValueNewtype), so a TypeDB model's id or
/// role field of this type is queried as the value it wraps.
///
/// # Attributes
/// - `#[identifier(generate = "uuid_v4" | "uuid_v7")]` — implement `GeneratedId`.
/// - `#[identifier(no_display)]` / `no_sql` / `no_cql` — opt out of an impl.
///
/// # Backend bindings
/// The sqlx and CQL bindings are written only where they can be used: in a crate that
/// depends on `fundamental_sql` or `fundamental_cql` directly, or, through the umbrella, in
/// a crate that declares a `sql` or `cql` feature of its own and builds with it on. A crate
/// with neither, such as one that stores its ids in TypeDB alone, gets neither and needs no
/// opt-out.
#[proc_macro_derive(Identifier, attributes(identifier))]
pub fn derive_identifier(input: TokenStream) -> TokenStream {
    derives::identifier::derive(input)
}

/// Derive every codec of a one-spelling text type through one parse function.
///
/// The type implements [`CanonicalText`](fundamental_core::model::CanonicalText). Emitted:
/// `Display`, `Serialize`, `RowBound`, `FromStr`, `Deserialize` and the detected sqlx and CQL
/// codecs, each decoder bounded by `MAX_LEN`. No `From<Inner>` is emitted.
///
/// # Attributes
/// - `#[canonical_text(parse = Self::parse_stored)]` — the function that reads it; may be
///   private.
/// - `admit` — withhold `FromStr` and `Deserialize` for an
///   [`Admit`](fundamental_core::model::Admit) type, read as `Unadmitted<T>`.
///
/// ```
/// # use fundamental::CanonicalText;
/// # use fundamental::core::model::{Admit, Unadmitted};
/// #[derive(CanonicalText)]
/// #[canonical_text(parse = Self::read)]
/// struct Word(String);
/// impl Word {
///     fn read(text: &str) -> Result<Self, &'static str> {
///         if text.bytes().all(|b| b.is_ascii_lowercase()) { Ok(Self(text.into())) } else { Err("not a word") }
///     }
/// }
/// impl fundamental::core::model::CanonicalText for Word {
///     const MAX_LEN: usize = 8;
///     fn as_canonical(&self) -> &str { &self.0 }
/// }
/// #[derive(CanonicalText)]
/// #[canonical_text(parse = Self::read, admit)]
/// struct Local(String);
/// impl Local {
///     fn read(text: &str) -> Result<Self, &'static str> { Word::read(text).map(|w| Self(w.0)) }
/// }
/// impl fundamental::core::model::CanonicalText for Local {
///     const MAX_LEN: usize = 8;
///     fn as_canonical(&self) -> &str { &self.0 }
/// }
/// impl Admit for Local {
///     type Context = str;
///     type Refusal = &'static str;
///     fn admit(text: &str, here: &str) -> Result<Self, &'static str> {
///         Self::read(text).and_then(|l| if l.0 == here { Ok(l) } else { Err("elsewhere") })
///     }
/// }
/// fn deserializable<T: fundamental::core::__serde::de::DeserializeOwned>() {}
/// assert!("core".parse::<Word>().is_ok());
/// deserializable::<Word>();
/// deserializable::<Unadmitted<Local>>();
/// ```
///
/// There is no `From<String>`:
///
/// ```compile_fail
/// # use fundamental::CanonicalText;
/// # use fundamental::core::model::{Admit, Unadmitted};
/// #[derive(CanonicalText)]
/// #[canonical_text(parse = Self::read)]
/// struct Word(String);
/// impl Word {
///     fn read(text: &str) -> Result<Self, &'static str> {
///         if text.bytes().all(|b| b.is_ascii_lowercase()) { Ok(Self(text.into())) } else { Err("not a word") }
///     }
/// }
/// impl fundamental::core::model::CanonicalText for Word {
///     const MAX_LEN: usize = 8;
///     fn as_canonical(&self) -> &str { &self.0 }
/// }
/// #[derive(CanonicalText)]
/// #[canonical_text(parse = Self::read, admit)]
/// struct Local(String);
/// impl Local {
///     fn read(text: &str) -> Result<Self, &'static str> { Word::read(text).map(|w| Self(w.0)) }
/// }
/// impl fundamental::core::model::CanonicalText for Local {
///     const MAX_LEN: usize = 8;
///     fn as_canonical(&self) -> &str { &self.0 }
/// }
/// impl Admit for Local {
///     type Context = str;
///     type Refusal = &'static str;
///     fn admit(text: &str, here: &str) -> Result<Self, &'static str> {
///         Self::read(text).and_then(|l| if l.0 == here { Ok(l) } else { Err("elsewhere") })
///     }
/// }
/// fn deserializable<T: fundamental::core::__serde::de::DeserializeOwned>() {}
/// let _ = Word::from(String::from("core"));
/// ```
///
/// And an admitted type has no `Deserialize` of its own:
///
/// ```compile_fail
/// # use fundamental::CanonicalText;
/// # use fundamental::core::model::{Admit, Unadmitted};
/// #[derive(CanonicalText)]
/// #[canonical_text(parse = Self::read)]
/// struct Word(String);
/// impl Word {
///     fn read(text: &str) -> Result<Self, &'static str> {
///         if text.bytes().all(|b| b.is_ascii_lowercase()) { Ok(Self(text.into())) } else { Err("not a word") }
///     }
/// }
/// impl fundamental::core::model::CanonicalText for Word {
///     const MAX_LEN: usize = 8;
///     fn as_canonical(&self) -> &str { &self.0 }
/// }
/// #[derive(CanonicalText)]
/// #[canonical_text(parse = Self::read, admit)]
/// struct Local(String);
/// impl Local {
///     fn read(text: &str) -> Result<Self, &'static str> { Word::read(text).map(|w| Self(w.0)) }
/// }
/// impl fundamental::core::model::CanonicalText for Local {
///     const MAX_LEN: usize = 8;
///     fn as_canonical(&self) -> &str { &self.0 }
/// }
/// impl Admit for Local {
///     type Context = str;
///     type Refusal = &'static str;
///     fn admit(text: &str, here: &str) -> Result<Self, &'static str> {
///         Self::read(text).and_then(|l| if l.0 == here { Ok(l) } else { Err("elsewhere") })
///     }
/// }
/// fn deserializable<T: fundamental::core::__serde::de::DeserializeOwned>() {}
/// deserializable::<Local>();
/// ```
#[proc_macro_derive(CanonicalText, attributes(canonical_text))]
pub fn derive_canonical_text(input: TokenStream) -> TokenStream {
    derives::canonical_text::derive(input)
}

/// Derive `message(&self)` and `Display` for a fieldless enum, each variant said by its crate's
/// message of the same name.
///
/// `#[messages(path::to::module)]` names the generated module with one function per variant,
/// in `snake_case`; a missing one is a compile error.
///
/// # Example
/// ```ignore
/// #[derive(Variant, Messages)]
/// #[messages(crate::m::article::kind)]
/// enum ArticleKind { Milestone, ImportantChange }
/// assert_eq!(ArticleKind::Milestone.to_string(), "Milestone");
/// ```
#[proc_macro_derive(Messages, attributes(messages))]
pub fn derive_messages(input: TokenStream) -> TokenStream {
    derives::messages::derive(input)
}

/// Derive [`Variant`](fundamental_core::Variant) for a fieldless enum: a stable `KEY`, its
/// `OPTIONS`, `value(&self)` and `from_value`, all in `snake_case`.
///
/// # Attributes
/// - `#[variant(key = "…")]` on the enum — override the axis key.
/// - `#[variant(value = "…")]` on a variant — override that option's string value.
///
/// # Example
/// ```
/// use fundamental::Variant;
///
/// #[derive(Clone, Copy, PartialEq, Eq, Debug, Variant)]
/// #[variant(key = "loc")]
/// enum Locale {
///     EnUs,
///     #[variant(value = "nl")]
///     NlNl,
/// }
///
/// assert_eq!(Locale::KEY, "loc");
/// assert_eq!(Locale::OPTIONS.len(), 2);
/// assert_eq!(Locale::EnUs.value(), "en_us");
/// assert_eq!(Locale::from_value("nl"), Some(Locale::NlNl));
/// assert_eq!(Locale::from_value("xx"), None);
/// ```
#[proc_macro_derive(Variant, attributes(variant))]
pub fn derive_variant(input: TokenStream) -> TokenStream {
    derives::variant::derive(input)
}

/// Derive [`Connection`](fundamental_core::model::Connection) for a unit struct: the logical
/// name of the database a model routes to with `#[model(connection = …)]`.
///
/// # Attributes
/// - `#[connection(name = "…")]` — override the routing name (defaults to the
///   type's name in `snake_case`).
///
/// # Example
/// ```
/// use fundamental::Connection;
///
/// #[derive(Connection)]
/// struct Reports;
///
/// #[derive(Connection)]
/// #[connection(name = "analytics_v2")]
/// struct Analytics;
///
/// assert_eq!(Reports::NAME, "reports");
/// assert_eq!(Analytics::NAME, "analytics_v2");
/// ```
#[proc_macro_derive(Connection, attributes(connection))]
pub fn derive_connection(input: TokenStream) -> TokenStream {
    derives::connection::derive(input)
}

/// Derive `PublicSegment` for a fieldless enum: a path segment from a fixed set of words,
/// which a page policy may declare public.
///
/// Each word is the variant's name in kebab-case, or `#[segment("…")]`. A shape that could
/// carry a value is a compile error, so a public segment never carries a record's id.
///
/// # Example
/// ```ignore
/// #[derive(PublicSegment)]
/// enum Step {
///     Company,
///     #[segment("betalen")]
///     Payment,
/// }
/// ```
#[proc_macro_derive(PublicSegment, attributes(segment))]
pub fn derive_public_segment(input: TokenStream) -> TokenStream {
    derives::public_segment::derive(input)
}

/// Derive `fundamental_nats::Message`, binding a type to a NATS subject.
///
/// # Attributes
/// Exactly one of:
/// - `#[subject = "events.user.created"]` — a static subject, validated at compile time.
/// - `#[subject_fn = "method_name"]` — a `fn(&self) -> impl Into<String>` computing the
///   subject per value; `SUBJECT` is then `"__dynamic__"`.
///
/// # Example
/// ```ignore
/// #[derive(Serialize, Deserialize, Message)]
/// #[subject = "events.user.created"]
/// struct UserCreated { user_id: String }
/// ```
#[proc_macro_derive(Message, attributes(subject, subject_fn, event_id))]
pub fn derive_message(input: TokenStream) -> TokenStream {
    derives::message::derive(input)
}

/// Derive `fundamental_nats::MessageSet` and `Publish` for an enum of an app's messages,
/// one `Variant(Payload)` per message.
///
/// A variant's subject is `#[subject = "…"]` or the enum and variant names dotted together;
/// the payload alone goes on the wire. Duplicate subjects are refused.
///
/// # Example
/// ```ignore
/// #[derive(MessageSet)]
/// enum Events {
///     UserCreated(UserCreated),          // subject "events.user.created"
///     #[subject = "shop.orders.placed"]  // explicit override replaces the default
///     OrderPlaced(OrderPlaced),
/// }
/// ```
#[proc_macro_derive(MessageSet, attributes(subject))]
pub fn derive_message_set(input: TokenStream) -> TokenStream {
    derives::message_set::derive(input)
}

/// Derive `fundamental_nats::RpcSet` for an enum of an app's request/reply RPCs, one
/// `Variant(Request, Reply)` per RPC.
///
/// The request subject is `#[subject = "…"]` or the enum and variant names dotted together;
/// the reply uses it with a `.reply` suffix. Every payload gets its `Message` impl.
/// Duplicate request subjects are refused.
///
/// # Example
/// ```ignore
/// #[derive(RpcSet)]
/// enum RpcLayer1 {
///     Erase(EraseRpcRequest, EraseRpcReply),  // request "rpc.layer1.erase", reply ".reply"
/// }
/// ```
#[proc_macro_derive(RpcSet, attributes(subject))]
pub fn derive_rpc_set(input: TokenStream) -> TokenStream {
    derives::rpc_set::derive(input)
}

/// Derive `fundamental_schema::Schema`: a type's shape as JSON Schema 2020-12.
///
/// A struct with named fields, a newtype or a fieldless enum; any other shape is a compile
/// error. Serde's `rename`, `rename_all`, `skip` and `skip_serializing` are honoured.
///
/// # Example
/// ```
/// use fundamental::Schema;
///
/// #[derive(Schema)]
/// struct CreateUser {
///     name: String,
///     nickname: Option<String>,
/// }
/// ```
#[proc_macro_derive(Schema, attributes(schema, serde))]
pub fn derive_schema(input: TokenStream) -> TokenStream {
    derives::schema::derive(input)
}

/// Derive `fundamental_nats::Queue` for a unit struct: a typed NATS queue group whose `NAME`
/// is its name in `snake_case`, or `#[queue(name = "…")]`.
///
/// # Example
/// ```ignore
/// #[derive(Queue)]
/// struct LogWriters;               // NAME = "log_writers"
///
/// #[respond(queue = LogWriters)]
/// async fn audit_rpc(log: &Log, req: Req) -> Reply { /* … */ }
/// ```
#[proc_macro_derive(Queue, attributes(queue))]
pub fn derive_queue(input: TokenStream) -> TokenStream {
    derives::queue::derive(input)
}

/// Derive `fundamental_nats::Stream` for a unit struct: a typed JetStream stream whose `NAME`
/// is its name in `snake_case`, or `#[stream(name = "…")]`.
#[proc_macro_derive(Stream, attributes(stream))]
pub fn derive_stream(input: TokenStream) -> TokenStream {
    derives::stream::derive(input)
}

/// Derive `fundamental_nats::Consumer` for a unit struct: a typed JetStream consumer whose
/// `NAME` is its name in `snake_case`, or `#[consumer(name = "…")]`.
#[proc_macro_derive(Consumer, attributes(consumer))]
pub fn derive_consumer(input: TokenStream) -> TokenStream {
    derives::consumer::derive(input)
}

/// Attach an `async` handler to a transport, emitting a `{fn}_listener` that runs it and
/// returns a `fundamental_nats::Listener`.
///
/// # Attributes
/// One transport, by the keys present:
/// - core NATS: `#[subscribe]` (subject from `<T as Message>::SUBJECT`) or
///   `#[subscribe(subject = "events.user.>")]`, with an optional `queue = "…"`;
/// - JetStream: `#[subscribe(stream = "ORDERS", consumer = "proc", ..)]`, with one of:
///   - `inbox = "billing.book-deposit", isolation = Serializable` — the handler takes
///     `(tx: &mut EffectTransaction<'_>, event: &Inbound<M>)` and its effect commits once
///     per event (`fundamental_inbox`);
///   - `without_inbox = "<why a redelivery is harmless>"` — takes `ReceivedMessage<T>`;
///     `auto_ack` acks on `Ok` and nacks on `Err`;
/// - WebSocket messages: `#[subscribe(socket)]` — takes `(WsContext, P)` for a mounted
///   `Message` (the `ws` feature);
/// - WebSocket raw: `#[subscribe(socket = "chat")]` — any `Deserialize` payload, ungated.
///
/// Except the raw socket, the message must be listed in `mount_messages!`.
///
/// # Example
/// ```ignore
/// #[subscribe(stream = Deposits, consumer = Booker, inbox = "billing.book-deposit", isolation = Serializable)]
/// async fn book(tx: &mut EffectTransaction<'_>, event: &Inbound<DepositPaid>) -> Result<(), BillingError> {
///     tx.insert(&Booking::for_deposit(event.event_id(), event.payload())).await?;
///     Ok(())
/// }
/// // generated: book_listener(&jetstream, &inbox).await? -> Listener
///
/// #[subscribe(stream = "ORDERS", consumer = "order-processor", auto_ack, without_inbox = "keyed by order id")]
/// async fn on_order(msg: ReceivedMessage<Order>) -> NatsResult<()> {
///     process(msg.payload).await
/// }
/// // generated: on_order_listener(&jetstream).await? -> Listener
/// ```
#[proc_macro_attribute]
pub fn subscribe(attr: TokenStream, item: TokenStream) -> TokenStream {
    attr::expand_subscribe(attr, item)
}

/// Attach an `async` request-reply handler to a NATS subject; its return value is published
/// to the caller's reply inbox.
///
/// The subject defaults to the request type's `#[subject]`; `queue = "…"` shares the RPC
/// across a queue group.
///
/// ```ignore
/// #[respond(subject = "audit.rpc", queue = "log-writers")]
/// async fn audit_rpc(log: &WitnessedLog, req: AuditRpcRequest) -> AuditRpcReply {
///     match log.apply(req).await {
///         Ok(reply) => reply,
///         Err(e) => AuditRpcReply::Failure { code: e.error_code().into(), message: e.to_string() },
///     }
/// }
/// // generated: audit_rpc_responder(Arc<NatsClient>, Arc<WitnessedLog>).await? -> Listener
/// ```
///
/// An optional third parameter, `meta: &RespondMeta`, gives the request's headers and
/// subject; a bearer token travels there, never in the payload.
///
/// ```ignore
/// #[respond(queue = Erasers)]
/// async fn erase_rpc(state: &State, req: EraseRequest, meta: &RespondMeta) -> EraseReply {
///     let Some(token) = meta.bearer_token() else {
///         return EraseReply::Failure { /* unauthenticated */ };
///     };
///     // …
/// }
/// ```
#[proc_macro_attribute]
pub fn respond(attr: TokenStream, item: TokenStream) -> TokenStream {
    attr::expand_respond(attr, item)
}

/// Bind an `async fn (ctx: HttpContext<S>, input: I) -> Result<O, AnyError>` to a method and
/// path, emitting a `{fn}_route` that returns its `fundamental_server::Route`.
///
/// In a web crate (one depending on `leptos`) it also emits a same-named browser stub,
/// `async fn {fn}(input: I) -> Result<O, AnyError>`, that calls the route.
///
/// # Attributes
/// - `METHOD` — `GET`, `POST`, `PUT`, `PATCH` or `DELETE` (any case).
/// - `content_type = "…"` — return the `String` output verbatim under that media type.
/// - `bytes` — with `content_type`, return a `Vec<u8>` body raw.
/// - `reactive`, `reactive(query)`, `reactive(mutation)` — the role of the
///   `actions::use_<name>()` hook [`mount_actions!`](macro@mount_actions) generates for it;
///   `GET` defaults to query, other methods to mutation. A query's hook goes to `<Query>` and is
///   how a page reads its data (`.blocking()` for the page's own data); a mutation's goes to
///   `<Mutation>`. See "Page data" in the `fundamental_web` crate documentation, which also
///   says when a page loader is the exception.
/// - any other name after the path — a [`middleware`](macro@middleware), run in order.
///
/// A handler may be generic over its state, bounded by what it reads; the state is then its
/// only parameter, and its input and output may not name it.
///
/// ```ignore
/// pub trait NewsroomReader: Clone + Send + Sync + 'static {
///     fn reader(&self) -> &SqlPool;
/// }
///
/// #[action(GET, "/newsroom/articles")]
/// pub async fn browse<S: NewsroomReader>(
///     ctx: HttpContext<S>,
///     query: ArticleQuery,
/// ) -> Result<ArticlePage, AnyError> {
///     ArticlePage::read(ctx.state().reader(), query).await
/// }
/// // generated: impl<S: NewsroomReader> ServerAction<S> for Browse,
/// //   and browse_route::<S>() -> Route<S>.
///
/// // in the application:
/// impl NewsroomReader for WwwState {
///     fn reader(&self) -> &SqlPool { &self.reader }
/// }
/// mount_actions! { newsroom::Browse }
/// ```
///
/// # Example
/// ```ignore
/// #[action(POST, "/users", auth, rate_limit, audit_log)]
/// async fn create_user(ctx: HttpContext<AppState>, input: NewUser) -> Result<User, AnyError> {
///     ctx.state().db.insert(input).await
/// }
/// // generated: create_user_route() -> Route<AppState>
/// //   runs auth, then rate_limit, then audit_log, then the handler.
/// // in a web crate, also: async fn create_user(NewUser) -> Result<User, AnyError>
/// ```
#[proc_macro_attribute]
pub fn action(attr: TokenStream, item: TokenStream) -> TokenStream {
    attr::expand_action(attr, item)
}

/// Bind a server resolver to a syncable model, emitting a marker type (the resolver's name in
/// PascalCase) that implements `fundamental::sync::Slice` and, off wasm, `ServerSlice`.
///
/// The slice is known to devices by the resolver's name. `name = "…"` gives it another: when
/// you rename the function, pin the old name so devices in the field still find the slice. The
/// earlier form with the name alone, `#[slice(Animal, "mine")]`, means the same. The name must
/// be a stored name: a lowercase letter, then at most 63 of `a-z`, `0-9`, `.`, `_` and `-`.
///
/// Without a params argument the slice's `Params` is `fundamental::sync::NoParams`. List the
/// marker in `mount_slices!` to serve it.
///
/// # Example
/// ```
/// use fundamental::sync::Slice;
/// use fundamental::{Model, slice};
///
/// #[derive(Clone, Debug, Model)]
/// #[model(offline, syncable, table = "animals")]
/// struct Animal {
///     #[model(id)]
///     id: String,
///     owner_id: String,
///     herd_id: String,
/// }
///
/// #[slice(Animal)]
/// async fn mine(ctx: SliceContext) -> Result<Filter, SliceError> {
///     Ok(Filter::eq("owner_id", ctx.user_id().as_str()))
/// }
///
/// // Once `herd`; the name devices know is kept.
/// #[slice(Animal, name = "herd")]
/// async fn in_my_herd(ctx: SliceContext) -> Result<Filter, SliceError> {
///     Ok(Filter::eq("herd_id", ctx.user_id().as_str()))
/// }
///
/// // generated: struct Mine; impl Slice for Mine; impl ServerSlice for Mine (off wasm).
/// assert_eq!(<Mine as Slice>::NAME, "mine");
/// assert_eq!(<InMyHerd as Slice>::NAME, "herd");
/// ```
#[proc_macro_attribute]
pub fn slice(attr: TokenStream, item: TokenStream) -> TokenStream {
    attr::expand_slice(attr, item)
}

/// Mount a surface's actions: `register_actions(router)` and `describe_actions()` off wasm,
/// and in a web crate a `pub mod actions` with a stub per action.
///
/// Beside each stub, `actions::use_<name>()` is the action's hook for `<Query>` or
/// `<Mutation>`, the way a page reads and writes its data; see "Page data" in the
/// `fundamental_web` crate documentation.
///
/// An action not listed has no stub. Every listed action shares the router's state type.
///
/// # Example
/// ```
/// use fundamental::{action, mount_actions, AnyError};
/// use fundamental::server::HttpContext;
///
/// #[action(POST, "/double")]
/// async fn double(ctx: HttpContext<()>, input: u64) -> Result<u64, AnyError> {
///     Ok(input * 2)
/// }
///
/// mount_actions! { Double }
///
/// let actions = describe_actions();
/// assert_eq!(actions[0].method, "POST");
/// assert_eq!(actions[0].path, "/double");
/// ```
#[proc_macro]
pub fn mount_actions(input: TokenStream) -> TokenStream {
    attr::expand_mount_actions(input)
}

/// Declare the messages an app handles: a crate-local `MountedMessage` trait that
/// [`#[subscribe]`](macro@subscribe) requires, and `describe_messages()` off wasm.
///
/// Invoke it once at the crate root. Each message is a path, so one a domain crate declares is
/// named where it lives: `mount_messages! { domain_shop::events::OrderPlaced }`.
///
/// # Example
/// ```ignore
/// mount_messages! { UserCreated, OrderPlaced }
/// // generated: trait MountedMessage + impls; fn describe_messages() -> Vec<MessageDescriptor>
/// ```
#[proc_macro]
pub fn mount_messages(input: TokenStream) -> TokenStream {
    attr::expand_mount_messages(input)
}

/// Declare the [`#[respond]`](macro@respond) handlers an app serves, by path, emitting
/// `describe_responders()` off wasm.
///
/// # Example
/// ```ignore
/// mount_responders! { audit_rpc }
/// // generated: fn describe_responders() -> Vec<MessageDescriptor>
/// ```
#[proc_macro]
pub fn mount_responders(input: TokenStream) -> TokenStream {
    attr::expand_mount_responders(input)
}

/// Declare the [`#[subscribe]`](macro@subscribe) handlers an app's worker runs, by path,
/// emitting `register_workers(&WorkerContext)` and `describe_workers()` off wasm.
///
/// A path that names no `#[subscribe]` handler does not compile. See also
/// [`mount_responders!`] and [`mount_messages!`].
///
/// # Example
/// ```ignore
/// mount_workers! { on_hello, billing::book }
/// // generated: fn register_workers(&WorkerContext) -> WorkersFuture; fn describe_workers()
/// ```
#[proc_macro]
pub fn mount_workers(input: TokenStream) -> TokenStream {
    attr::expand_mount_workers(input)
}

/// Mount a surface's slices: `register_slices(registry)` off wasm, and in a web crate a
/// `pub mod slices` with a binder per slice.
///
/// # Stored names
/// Devices in the field know a slice by its name, so a name that has shipped must not vanish
/// by accident. An app commits a `names.lock` beside its `Cargo.toml`, with a line
/// `slice <name>` for each slice it has mounted; `fun dev` and `fun build` add new names to it,
/// and `fun names check` fails while the committed file is behind. When the file holds a
/// slice name that this list no longer mounts, the crate does not compile, and the error names
/// the two ways on:
///
/// - the function was renamed: pin the old name on it, `#[slice(Animal, name = "mine")]`;
/// - the slice is gone on purpose: list its name here, `retired = ["mine"]`.
///
/// A name that is not in the file yet compiles. One list per crate is checked against the
/// file, the server's; `mount_device_slices!` is not. A macro sees its own list only, so a
/// crate that has a `names.lock` and two `mount_slices!` lists does not compile, and the error
/// names the files that hold them: mount every slice of the crate from one list. Lists are
/// counted as written in the crate's `src`, not as compiled, which is how `fun` reads the
/// names it records: a second list under a `#[cfg]`, in a test module or in the file of
/// another target (`src/lib.rs` and `src/bin/worker.rs`, say) is a second list. The same
/// holds for `mount_projections!` and `mount_jobs!`.
///
/// `fun` reads the names from the sources: it traces each marker listed here to its
/// `#[slice]` function in the app or in a `domain/` or `crates/` crate of the project. A
/// marker declared anywhere else, as in a crate taken from a registry or a git repository,
/// cannot be traced, so its name is not recorded and `fun names check` fails with `CLI_108`.
///
/// # Example
/// ```
/// use fundamental::sync_server::SliceRegistry;
/// use fundamental::{Model, mount_slices, slice};
///
/// #[derive(Clone, Debug, Model)]
/// #[model(offline, syncable, table = "animals")]
/// struct Animal {
///     #[model(id)]
///     id: String,
///     owner_id: String,
///     status: String,
/// }
///
/// #[slice(Animal)]
/// async fn mine(ctx: SliceContext) -> Result<Filter, SliceError> {
///     Ok(Filter::eq("owner_id", ctx.user_id().as_str()))
/// }
///
/// #[slice(Animal)]
/// async fn active(_ctx: SliceContext) -> Result<Filter, SliceError> {
///     Ok(Filter::eq("status", "active"))
/// }
///
/// // `theirs` was served once and is not any more.
/// mount_slices! { Mine, Active, retired = ["theirs"] }
///
/// // generated (server): fn register_slices(SliceRegistry) -> SliceRegistry
/// // generated (web):    mod slices { fn mine(..); fn active(..); }
/// let registry = register_slices(SliceRegistry::new());
/// assert!(registry.contains("mine"));
/// assert!(registry.contains("active"));
/// assert!(!registry.contains("theirs"));
/// ```
#[proc_macro]
pub fn mount_slices(input: TokenStream) -> TokenStream {
    attr::expand_mount_slices(input)
}

/// Mount a native host's device slices, emitting `device_slices()` off wasm; a slice not
/// listed answers `NATIVE_016`.
///
/// # Example
/// ```ignore
/// mount_device_slices! { Mine, Channel }
/// // generated: fn device_slices() -> fundamental::native::DeviceSliceRegistry
/// ```
#[proc_macro]
pub fn mount_device_slices(input: TokenStream) -> TokenStream {
    attr::expand_mount_device_slices(input)
}

/// Bind a recompute handler to a projection model and its source tables, emitting a marker
/// type (the handler's name in PascalCase) that implements `ServerProjection` off wasm.
///
/// The projection is known by the handler's name. `name = "…"` gives it another: when you
/// rename the function, pin the old name. The earlier form with the name alone,
/// `#[projection(ChannelSummary, sources(Message), "channel_summary")]`, means the same. The
/// name must be a stored name: a lowercase letter, then at most 63 of `a-z`, `0-9`, `.`, `_`
/// and `-`.
///
/// List the marker in `mount_projections!`.
///
/// # Example
/// ```
/// use fundamental::sync_server::{ProjectionRegistry, ServerProjection};
/// use fundamental::{Model, projection};
///
/// #[derive(Clone, Debug, Model)]
/// #[model(offline, syncable, table = "channel_summaries")]
/// struct ChannelSummary {
///     #[model(id)]
///     id: String,
///     #[model(owner)]
///     channel_id: String,
///     message_count: i64,
/// }
///
/// #[derive(Clone, Debug, Model)]
/// #[model(offline, syncable, table = "messages")]
/// struct Message {
///     #[model(id)]
///     id: String,
///     #[model(owner)]
///     channel_id: String,
/// }
///
/// #[projection(ChannelSummary, sources(Message))]
/// async fn summarize_channel(
///     _ctx: ProjectionContext,
///     _change: SyncChange,
/// ) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
///     Ok(Vec::new())
/// }
///
/// // Once `message_totals`; the name it was known by is kept.
/// #[projection(ChannelSummary, sources(Message), name = "message_totals")]
/// async fn count_messages(
///     _ctx: ProjectionContext,
///     _change: SyncChange,
/// ) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
///     Ok(Vec::new())
/// }
///
/// // generated: struct SummarizeChannel; impl ServerProjection for SummarizeChannel (off wasm).
/// let registry = SummarizeChannel::register(ProjectionRegistry::new());
/// let registry = CountMessages::register(registry);
/// assert!(registry.watches("messages"));
/// ```
#[proc_macro_attribute]
pub fn projection(attr: TokenStream, item: TokenStream) -> TokenStream {
    attr::expand_projection(attr, item)
}

/// Mount a surface's projections, emitting `register_projections(registry)` off wasm.
///
/// # Stored names
/// A projection's name is stored, as a slice's is. The app's committed `names.lock` holds a
/// line `projection <name>` for each projection it has mounted, and a name in the file that
/// this list no longer mounts does not compile: pin it on the renamed function with
/// `name = "…"`, or list it here in `retired = ["…"]`. See [`mount_slices!`] for the file.
///
/// # Example
/// ```
/// use fundamental::sync_server::ProjectionRegistry;
/// use fundamental::{Model, mount_projections, projection};
///
/// #[derive(Clone, Debug, Model)]
/// #[model(offline, syncable, table = "channel_summaries")]
/// struct ChannelSummary {
///     #[model(id)]
///     id: String,
///     #[model(owner)]
///     channel_id: String,
///     message_count: i64,
/// }
///
/// #[derive(Clone, Debug, Model)]
/// #[model(offline, syncable, table = "messages")]
/// struct Message {
///     #[model(id)]
///     id: String,
///     #[model(owner)]
///     channel_id: String,
/// }
///
/// #[projection(ChannelSummary, sources(Message))]
/// async fn summarize_channel(
///     _ctx: ProjectionContext,
///     _change: SyncChange,
/// ) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
///     Ok(Vec::new())
/// }
///
/// // `message_totals` was kept once and is not any more.
/// mount_projections! { SummarizeChannel, retired = ["message_totals"] }
///
/// // generated (server): fn register_projections(ProjectionRegistry) -> ProjectionRegistry
/// let registry = register_projections(ProjectionRegistry::new());
/// assert!(registry.watches("messages"));
/// ```
#[proc_macro]
pub fn mount_projections(input: TokenStream) -> TokenStream {
    attr::expand_mount_projections(input)
}

/// Declare a durable job as a function, emitting a marker type named after it in PascalCase:
/// what a caller schedules, moves and cancels the job by, and what `mount_jobs!` lists to fire
/// it.
///
/// The function is `async fn name(ctx: JobContext<'_, State>, job: &FiringJob<Name>) ->
/// Result<Fire, AnyError>`. It runs inside the transaction that marks the job fired, reached
/// through `ctx.tx()`, and may run again on a retry. `Fire::Done`, `Fire::NotBefore` and
/// `Fire::Defer` mean what they do for a `JobHandler`, and an `Err` leaves the job pending, to
/// be retried after a backoff. The function stays callable, so a test fires it with
/// `JobContext::new`.
///
/// The marker implements `fundamental_jobs::JobFunction`, where the runnable examples are.
///
/// # Attributes
/// - `name = "…"`: the job's stored name, the function's name when absent. It must be
///   `[a-z][a-z0-9._-]{0,63}`; a name that is not fails to compile. Pin it before renaming the
///   function, since pending jobs are stored under it.
/// - `isolation = …`: the `IsolationLevel` the fire transaction runs at, `RepeatableRead` when
///   absent.
/// - `every = "…"`: makes the job repeat on a fixed grid at that interval, a whole number and
///   one unit (`s`, `m`, `h` or `d`) from `"1s"` to `"366d"`, as in `"15m"`. Any other spelling,
///   or a value that is not a string literal, fails to compile. The marker then reports the
///   interval as `JobKind::every`; see the `JobFunction` examples.
///
/// # Example
/// ```
/// use fundamental::core::AnyError;
/// use fundamental::jobs::{Fire, FiringJob, JobContext, JobFunction};
/// use fundamental::job;
///
/// struct AppState;
///
/// #[job(name = "hold.lapse", isolation = Serializable)]
/// async fn lapse_hold(
///     _ctx: JobContext<'_, AppState>,
///     _job: &FiringJob<LapseHold>,
/// ) -> Result<Fire, AnyError> {
///     Ok(Fire::Done)
/// }
///
/// assert_eq!(LapseHold::NAME, "hold.lapse");
/// ```
#[proc_macro_attribute]
pub fn job(attr: TokenStream, item: TokenStream) -> TokenStream {
    attr::expand_job(attr, item)
}

/// Mount an app's `#[job]` functions, emitting `register_jobs(JobMounts<S>) -> JobMounts<S>`.
///
/// The app passes the result to `JobsSurface::mounting`, or to `JobsSurface::serving_mounted`
/// beside its enum-based kinds. A job listed twice, or two jobs of one name, are refused when
/// the surface is built.
///
/// # Stored names
/// Pending jobs are stored under their job's name, so a job that is renamed or removed strands
/// them. The app's committed `names.lock`, beside its `Cargo.toml`, holds a line `job <name>`
/// for each job it has mounted; `fun dev` and `fun build` add new names to it, and
/// `fun names check` fails while the committed file is behind. A name in the file that this
/// list no longer mounts does not compile, and the error names the two ways on: pin the old
/// name on the renamed function with `#[job(name = "…")]`, or, when the job is gone on
/// purpose, list its name as retired, as in
/// `mount_jobs! { LapseHold, retired = ["send_reminder"] }`.
///
/// A name that is both mounted and retired does not compile either, and one that is not in
/// the file yet does. Retire a job only once none is pending under its name: the jobs surface
/// logs an error at start for pending jobs nothing serves.
///
/// # Example
/// ```
/// use fundamental::core::AnyError;
/// use fundamental::jobs::{Fire, FiringJob, JobContext, JobMounts};
/// use fundamental::{job, mount_jobs};
///
/// struct AppState;
///
/// #[job]
/// async fn lapse_hold(
///     _ctx: JobContext<'_, AppState>,
///     _job: &FiringJob<LapseHold>,
/// ) -> Result<Fire, AnyError> {
///     Ok(Fire::Done)
/// }
///
/// mount_jobs! { LapseHold }
///
/// let mounts = register_jobs(JobMounts::new(AppState));
/// assert_eq!(
///     format!("{mounts:?}"),
///     r#"JobMounts { jobs: ["lapse_hold"], .. }"#
/// );
/// ```
#[proc_macro]
pub fn mount_jobs(input: TokenStream) -> TokenStream {
    attr::expand_mount_jobs(input)
}

/// Turn `async fn name(ctx: HttpContext<S>, body: Vec<u8>, next: Next<S>) -> MiddlewareResult`
/// into a unit `struct name` implementing `fundamental_server::Middleware`.
///
/// Call `next.run(ctx, body)` to continue the chain, or return early.
///
/// # Example
/// ```ignore
/// #[middleware]
/// async fn auth<S>(ctx: HttpContext<S>, body: Vec<u8>, next: Next<S>) -> MiddlewareResult {
///     if ctx.principal_opt().is_none() {
///         return Err(AnyError::new(ServerError::unauthenticated()));
///     }
///     next.run(ctx, body).await
/// }
/// // generated: struct auth; impl Middleware<S> for auth { … }
/// ```
///
/// # Attributes
/// - `on = Type` — implement `Middleware` for the caller's `Type`, taking `&self`; `&mut self`
///   is refused.
///
/// ```ignore
/// pub struct HttpMetrics { requests: IntCounterVec }
///
/// #[middleware(on = HttpMetrics)]
/// async fn record<S>(&self, ctx: HttpContext<S>, body: Vec<u8>, next: Next<S>) -> MiddlewareResult {
///     let route = ctx.route_template().unwrap_or("unmatched").to_owned();
///     let result = next.run(ctx, body).await;
///     self.requests.with_label_values(&[&route]).inc();
///     result
/// }
///
/// // registered once, as a value: `router.middleware(metrics.clone())`
/// ```
#[proc_macro_attribute]
pub fn middleware(attr: TokenStream, item: TokenStream) -> TokenStream {
    attr::expand_middleware(attr, item)
}

/// Mark `async fn name(ctx: &Context) -> Result<(), SeedError>` as a database seed, emitting
/// a `name_seed()` accessor for `seed_main!`.
///
/// # Attributes
/// - `name = "…"` — the seed's name (defaults to the function name); also the
///   target another seed references with `after`.
/// - `order = N` — run order among independent seeds, lower first (default `100`).
/// - `after = "…"` — names a seed that must run before this one.
///
/// # Example
/// ```ignore
/// #[seed(order = 10)]
/// async fn bootstrap(ctx: &AppContext) -> Result<(), SeedError> {
///     ctx.db.repository::<User>().upsert(&admin).await?;
///     Ok(())
/// }
/// // generated: bootstrap_seed() -> Seed<AppContext>
/// ```
#[proc_macro_attribute]
pub fn seed(attr: TokenStream, item: TokenStream) -> TokenStream {
    attr::expand_seed(attr, item)
}

/// Generate a seeder `fn main` for `src/bin/seed.rs` that loads `app`, applies the
/// environment gate, builds `context` and runs the listed `#[seed]` functions.
///
/// `context` runs in an `async` block and may borrow `app`. Requires a multi-thread `tokio`.
///
/// # Example
/// ```ignore
/// // src/bin/seed.rs
/// fundamental::seed_main! {
///     app = fundamental::config::AppSettings::load("main")?,
///     context = AppContext::connect(app).await?,
///     seeds = [bootstrap, demo],
/// }
/// ```
#[proc_macro]
pub fn seed_main(input: TokenStream) -> TokenStream {
    attr::expand_seed_main(input)
}

/// Mark `async fn name(ctx: &Context[, args: CommandArgs]) -> Result<(), CommandError>` as a
/// developer command, emitting a `name_command()` accessor for `commands_main!`.
///
/// # Attributes
/// - `name = "…"` — the command's name for `fun run <name>` (defaults to the function name).
/// - `description = "…"` — the one-line help shown by `fun run --list`.
///
/// # Example
/// ```ignore
/// #[command(description = "Recompute the search index")]
/// async fn reindex(ctx: &AppContext, args: CommandArgs) -> Result<(), CommandError> {
///     ctx.search().rebuild(args.first()).await?;
///     Ok(())
/// }
/// // generated: reindex_command() -> Command<AppContext>
/// ```
#[proc_macro_attribute]
pub fn command(attr: TokenStream, item: TokenStream) -> TokenStream {
    attr::expand_command(attr, item)
}

/// Generate a commands runner `fn main` for `src/bin/commands.rs` that lists the `#[command]`
/// functions or runs the named one.
///
/// Listing returns before `context` is built, so it needs no database. `context` runs in an
/// `async` block. Requires a multi-thread `tokio`.
///
/// A framework command that serves a whole namespace is listed the same way, by the path of its
/// `<name>_command` function without the suffix: `fundamental::jobs::jobs` serves
/// `jobs:<name>` for every job the context mounts.
///
/// # Example
/// ```ignore
/// // src/bin/commands.rs
/// fundamental::commands_main! {
///     context = AppContext::connect().await?,
///     commands = [reindex, backfill],
/// }
/// ```
#[proc_macro]
pub fn commands_main(input: TokenStream) -> TokenStream {
    attr::expand_command_main(input)
}

/// Generate a migration runner `fn main` for `src/bin/migrate.rs` with the `apply`, `status`,
/// `check`, `verify <base>` and `resolve <name>` subcommands.
///
/// Each backend's connection expression runs in an `async` block, may read `app`, and is
/// evaluated only for the subcommand run. A failure exits `1` with its code; an unknown or
/// missing subcommand exits `2`. Requires `tokio` and `fundamental`'s `observability`
/// feature.
///
/// # Attributes
/// - `app = "<name>"` — required; its configuration and telemetry are loaded first.
/// - `telemetry = |builder| …` — adjust the `ObservabilityBuilder`.
/// - `migrations_dir = <expr>`.
/// - `guard = <MigrationGuard>` — required; its lint levels come from `lints!()?`.
/// - `embedded = [&A, &B]` or a `&'static [&'static EmbeddedMigrations]` — libraries'
///   migrations, applied first, in order.
/// - `sql = (<conn>, [Model, …])`, `cql = …`, `offline = …` — a table engine and its models.
/// - `typeql = (<conn>, <schema fn>)` — a TypeDB pool and a `fn() -> TypeqlSchema`, the registry
///   the crate's `tests/migrations.rs` generates `migrations/typeql/*.up.tql` from. Needs the
///   migrator's `typeql` feature.
/// - At least one backend. `verify` replays `sql`, and for `typeql` checks that the models, the
///   snapshot and the files agree; with neither it is refused.
/// - `keys = <expr>` — optional: the `SharedKeyManager` the app seals with, for `stale` and
///   `reseal`. It may read `app` and may `.await?`, as a connection does.
///
/// # Encryption keys: `stale` and `reseal`
/// The binary also runs the two commands that retire a key version (`fun keys stale` and
/// `fun keys reseal` call them), over every model it already lists that has an encrypted
/// field: the `sql` and `cql` models, and the entities and relations of the `typeql` schema
/// (`TypeqlSchema::sealed_models`). No model is listed a second time, and one with no
/// encrypted field is left out.
///
/// - `stale [--model <name>]… [--engine <sql | cql | typeql>]` prints, per model, how many
///   rows or instances hold a value that is not under its field's current key, then the
///   total. Nothing is decrypted or written.
/// - `reseal [--model <name>]… [--engine …] [--batch-size <n>] [--max-batches <n>]` seals
///   each such value again under the current key, in batches, and prints per model what was
///   rewritten, skipped and failed, with each key that is not held.
/// - Exit status: `0` when nothing is stale (`stale`) or every model's run was clean
///   (`reseal`); `3` when values are stale or were left stale (`MIGRATE_KEYS_005`,
///   `MIGRATE_KEYS_006`); `1` for a failure; `2` for a command line it cannot run.
/// - The key manager is `keys = <expr>` when given. Without it one is built from the app's
///   `[encryption]` settings (`KeyManager::from_settings`, with a Vault client when the keys
///   are Vault-wrapped), and the commands refuse with `MIGRATE_KEYS_002` when that yields
///   none. Keys carried as configuration values need their purposes, which only code
///   declares: such an app gives `keys`.
/// - A listed `sql` or `cql` model with an encrypted column and no row conversion
///   (`no_from_row`) has no repository to be read through: it is reported on its line, and
///   neither command is clean while it is listed.
/// - Not covered: an `offline` store, whose rows are sealed on the device; the tables of an
///   `embedded` set; a TypeDB type registered by hand.
/// - A TypeDB subtype is a model of its own: its instances, with the fields they inherit,
///   are read once, through it.
///
/// # TypeDB
/// `apply` runs the files the database's ledger does not name, each in one schema transaction
/// with its ledger row. `check` refuses models no file makes (`TYPEQL_MIG_005`, listing the
/// statements) and files not applied (`MIGRATE_008`), and reports the statements the live
/// schema is short of. `status` lists each migration as applied, with its time and checksum,
/// or pending. `resolve` of a TypeDB migration is refused (`MIGRATE_TYPEQL_002`): a failed file
/// applied nothing, so there is nothing to settle.
///
/// # Example
/// The whole of a migrate binary, shown as text: it stands for `fn main`, and its
/// connections and models are the app's own.
///
/// ```text
/// // src/bin/migrate.rs
/// fundamental::migrate_main! {
///     app = "main",
///     migrations_dir = "apps/main/migrations",
///     guard = MigrationGuard::new(1_000, lints!()?, &[]),
///     sql = (connect_pool(app).await?, [User, Post]),
///     offline = (open_offline().await?, [CachedDoc]),
///     typeql = (connect_typedb(app).await?, my_app::graph::schema),
///     keys = my_app::keys(app).await?,
/// }
/// ```
#[proc_macro]
pub fn migrate_main(input: TokenStream) -> TokenStream {
    attr::expand_migrate_main(input)
}

/// A hand-written TypeQL query, checked where it is written: its syntax by TypeDB's own
/// grammar, its Rust paths by the compiler. A value is bound, never written into the text.
///
/// The result is a `TypedQuery`, which a pool or a transaction runs with `query`.
///
/// ```rust
/// use fundamental::typeql::typeql;
/// use fundamental_macros::{Entity, Relation};
///
/// #[derive(Entity, Debug, PartialEq)]
/// #[entity(plays(Employment::employee))]
/// struct Person {
///     #[entity(id)]
///     id: String,
///     name: String,
/// }
///
/// #[derive(Relation, Debug, PartialEq)]
/// struct Employment {
///     #[relation(role(Person))]
///     employee: String,
/// }
///
/// let name = "Ada";
/// let query = typeql! {
///     match
///         $p isa {Person}, has {Person::name} $n;
///         $e isa {Employment}, links ({Employment::employee}: $p);
///         $n == {name};
///     select $p, $n;
/// };
///
/// assert_eq!(
///     query.to_typeql(),
///     "given $bound_0: string;\n\
///      match\n\
///      $p isa person, has person-name $n;\n\
///      $e isa employment, links (employee: $p);\n\
///      $n == $bound_0;\n\
///      select $p, $n;"
/// );
/// ```
///
/// # What `{…}` means
///
/// A `{…}` holding Rust is read by where it stands:
///
/// - after `isa`, `isa!`, `has`, `sub`, `sub!`, `owns` or `label`, and after the `.` of a
///   fetched attribute, it is a **label**: `{Type}` is the label of an entity, a relation or a
///   `#[derive(Attribute)]` type, `{Type::field}` the attribute type the field is stored
///   under;
/// - before a `:`, and after `relates`, it is a **role**: `{Relation::role}`;
/// - before a `(`, it is a **function**: `{colleagues}`, a `#[typeql::function]`;
/// - everywhere else it is a **value**: any Rust expression of a type a model field can be,
///   or a `&str`, bound under a variable of the macro's own. After `has` and its attribute
///   type it is the value the attribute holds, as a literal there would be:
///   `has {Person::age} {age}` is `has person-age == $bound_0`.
///
/// A `{…}` that is empty, holds a `$variable` or a `;` at its top level, or starts with
/// `"key":` is a block of TypeQL, not Rust. An expression with a `;` of its own goes in
/// parentheses.
///
/// # Soft delete
///
/// A hand-written query is sent as written: it matches a soft-deleted instance like any
/// other. One statement asks for what a repository and a typed query leave out on their own.
/// `{Type::alive($v)}` keeps `$v` when the instance of the model `Type` it stands for is not
/// deleted, and `{Type::deleted($v)}` when it is. It is read by how it is written, wherever a
/// statement may stand: in a `match`, inside a `not`, a `try` or a branch of an `or`, in a
/// fetched subquery and in the body of a `#[typeql::function]`.
///
/// ```rust
/// use fundamental::typeql::typeql;
/// use fundamental_macros::{Entity, Relation};
///
/// #[derive(Entity, Debug, PartialEq)]
/// #[entity(soft_delete, plays(Authorship::author))]
/// struct Author {
///     #[entity(id)]
///     id: String,
/// }
///
/// #[derive(Relation, Debug, PartialEq)]
/// #[relation(soft_delete)]
/// struct Authorship {
///     #[relation(role(Author))]
///     author: String,
/// }
///
/// let alive = typeql! { match $a isa {Author}; {Author::alive($a)}; };
/// assert_eq!(
///     alive.to_typeql(),
///     "match $a isa author; not { $a has author-deleted-at $_; };"
/// );
///
/// // A relation is hidden with any of its players, as a typed query hides it.
/// let kept = typeql! { match $w isa {Authorship}; {Authorship::alive($w)}; };
/// assert_eq!(
///     kept.to_typeql(),
///     "match $w isa authorship; not { $w has authorship-deleted-at $_; }; \
///      not { $w links ($d_w); $d_w has author-deleted-at $_; };"
/// );
///
/// // Only what is deleted itself: what `only_deleted()` reads.
/// let gone = typeql! { match $w isa {Authorship}; {Authorship::deleted($w)}; };
/// assert_eq!(
///     gone.to_typeql(),
///     "match $w isa authorship; $w has authorship-deleted-at $_;"
/// );
/// ```
///
/// The statements are those a typed query writes, from the model's `SOFT_DELETE`: the marker
/// is the supertype's for a subtype, and a relation has one denial more for each marker a
/// player of it can have. The form does not check that the variable is an instance of the
/// model it names, and the model is a type, not a generic parameter. What does not compile: `alive` of a model that is not soft-deletable and
/// has no soft-deletable player, `deleted` of a model with no marker, and a query that names
/// `$d_w` beside an `alive($w)`, the variable the form names a deleted player by.
///
/// # What is checked
///
/// - The syntax, by the grammar of the pinned TypeDB: an error is the parser's own message.
/// - Every path: `{Persn}` is an unknown type, `{Person::nmae}` an unknown field.
/// - Every value: a type TypeDB cannot hold does not compile.
/// - A schema query (`define`, `redefine`, `undefine`) is refused: the schema changes through
///   migrations.
/// - A comparison of two literals (`1 == 0;`) is refused, in any pattern of the query: it
///   crashes TypeDB 3.15.0. Bind one side with `let`, or drop the statement. A query built by
///   hand with `Query::new` is refused the same way when it is run, before it is sent.
/// - The variables of the last `select` or `reduce` are kept in the query's type, so a
///   `#[derive(TypeqlRow)]` struct that reads another does not compile.
///
/// # What cannot be written in tokens
///
/// The query is lexed by Rust first. A `'single-quoted'` string, a `#` comment (write `//`)
/// and a string with an escape Rust refuses (`\b`, `\f`) cannot be written. Hand such a
/// query over as a string, and its values by name:
///
/// ```rust
/// use fundamental::typeql::typeql;
///
/// let wanted = "Ada";
/// let query = typeql!(
///     "match $p isa person, has name $n; $n like '^[A-Z]'; $n == $wanted; # one name
///      select $n;",
///     wanted = wanted,
/// );
/// assert_eq!(query.bindings().len(), 1);
/// ```
///
/// The string is checked by the grammar all the same; its labels are written out, and so is
/// what `{Type::alive($v)}` stands for.
#[cfg(feature = "typeql")]
#[proc_macro]
pub fn typeql(input: TokenStream) -> TokenStream {
    typeql_macro::expand_query(input)
}

/// Derive `TypeqlRow` for a struct: one answer row of a TypeQL query, each field read from
/// the variable of its name.
///
/// It implements the trait of the same name, `fundamental_typeql::TypeqlRow`
/// (`fundamental::typeql::TypeqlRow`), which is re-exported beside this derive: one `use`
/// brings both, as with `serde::Serialize`.
///
/// A field is a value (`String`, `i64`, a `#[derive(Attribute)]` newtype, …) for a variable
/// that holds an attribute or a value, an entity or a relation model for one that holds an
/// instance, or an `Option` of either for a variable a `try` block may leave unbound.
///
/// Read from a `typeql!` query, the struct is checked against the query's last `select` or
/// `reduce`: a field named after no selected variable does not compile.
///
/// # Attributes
/// - `#[row(variable = "…")]`: the variable the field is read from, instead of the field's
///   name.
///
/// # Example
/// ```rust,no_run
/// use fundamental::typeql::{TypeqlError, TypeqlPool, TypeqlRow, typeql};
/// use fundamental_macros::Entity;
///
/// #[derive(Entity, Debug, PartialEq)]
/// struct Person {
///     #[entity(id)]
///     id: String,
///     name: String,
///     age: Option<i64>,
/// }
///
/// #[derive(TypeqlRow)]
/// struct Named {
///     p: Person,
///     n: String,
///     #[row(variable = "a")]
///     age: Option<i64>,
/// }
///
/// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
/// let query = typeql! {
///     match $p isa {Person}, has {Person::name} $n; try { $p has {Person::age} $a; };
///     select $p, $n, $a;
/// };
/// let rows: Vec<Named> = pool.query(&query).rows().await?;
/// # let _ = rows;
/// # Ok(())
/// # }
/// ```
#[cfg(feature = "typeql")]
#[proc_macro_derive(TypeqlRow, attributes(row))]
pub fn derive_typeql_row(input: TokenStream) -> TokenStream {
    typeql_macro::derive_row(input)
}

/// Declare a TypeDB function: a Rust signature, and a `typeql!` body that ends in a
/// `return`. Used as `#[typeql::function]`.
///
/// Each argument is a variable of the body, `$name`. An argument and a returned type is a
/// value (`i64` is `integer`, `String` is `string`, …), a `#[derive(Attribute)]` newtype (its
/// attribute type) or a model (its entity or relation type; an argument only an entity). The
/// return type says how many answers there are:
///
/// - `Stream<T>` is `-> { T }`, and the body ends in `return { $x };`;
/// - `Option<T>` and `T` are `-> T`, and the body ends in `return first $x;`,
///   `return last $x;`, `return check;` (a `bool`) or a reduction such as `return count;`;
/// - a tuple returns several values an answer: `Stream<(Person, i64)>` is `-> { person,
///   integer }`.
///
/// The attribute generates three things under the function's name:
///
/// - a type that implements `TypeqlFunction`, with the function's `fun` definition: register
///   it with `TypeqlSchema::function::<name>()` and migrations define, redefine and undefine
///   it;
/// - an `async fn` that calls the function on a pool or a transaction, its arguments bound:
///   `name(&pool, arguments…).await`. A `Stream` answers a `Vec`;
/// - the name `{name}` in `typeql!`: `let $c in {colleagues}($p);`.
///
/// The body is checked as `typeql!` checks a query, and its `return` is held to the return
/// type. It binds no value: what it needs, it takes as an argument. `typeql!` and `Stream`
/// are in scope where the function is written, as for any other use of them.
///
/// # Attributes
/// - `name = "…"`: the function's name in the schema, instead of the Rust name.
///
/// # Example
/// ```rust
/// // The module, for `#[typeql::function]`, and the macro `typeql!`, in one import.
/// use fundamental::typeql;
/// use fundamental::typeql::{Stream, TypeqlFunction};
/// use fundamental_macros::{Entity, Relation};
///
/// #[derive(Entity, Debug, PartialEq)]
/// #[entity(plays(Employment::employee))]
/// struct Person {
///     #[entity(id)]
///     id: String,
/// }
///
/// #[derive(Relation, Debug, PartialEq)]
/// struct Employment {
///     #[relation(role(Person))]
///     employee: String,
/// }
///
/// /// Everyone employed alongside `person`.
/// #[typeql::function]
/// fn colleagues(person: &Person) -> Stream<Person> {
///     typeql! {
///         match
///             $e isa {Employment}, links ({Employment::employee}: $person);
///             $e links ({Employment::employee}: $c);
///             not { $c is $person; };
///         return { $c };
///     }
/// }
///
/// assert_eq!(
///     colleagues::definition(),
///     "fun colleagues($person: person) -> { person }:\n\
///      match\n\
///      $e isa employment, links (employee: $person);\n\
///      $e links (employee: $c);\n\
///      not { $c is $person; };\n\
///      return { $c };"
/// );
/// // let found: Vec<Person> = colleagues(&pool, &ada).await?;
/// ```
#[cfg(feature = "typeql")]
#[proc_macro_attribute]
pub fn typeql_function(attr: TokenStream, item: TokenStream) -> TokenStream {
    typeql_macro::expand_function(attr, item)
}
