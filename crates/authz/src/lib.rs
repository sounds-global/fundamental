//! Native relationship-based authorization for the
//! [Fundamental](https://docs.rs/fundamental) framework: a Zanzibar-style engine that answers
//! "may this subject do this to this object?" from stored relation tuples.
//!
//! A schema ([`SchemaIr`](schema::SchemaIr)) is written as typed Rust
//! (`#[derive(Namespace)]`) or loaded from config. This crate emits `tracing` spans and events
//! but installs no subscriber.
//!
//! # Drawing a page from a many-question check
//!
//! A guard decides whether a request may pass. A page also has to decide what to draw: which of
//! its buttons, menu items and cards this person gets. Ask all of it in one call with
//! [`can_each`](authorizer::AuthorizerExt::can_each), map the answers onto a struct of booleans,
//! and let the view hide what they rule out. A page with a dozen buttons then costs one read, not
//! one read per button.
//!
//! The example declares a few relations, guards the document page and the delete action each
//! with its own `authorize(...)`, asks the page's questions in one call for the request's
//! subject, and draws only the buttons the answers allow:
//!
//! ```rust
//! # extern crate fundamental_auth;
//! # extern crate fundamental_authz;
//! # extern crate fundamental_core;
//! # extern crate fundamental_macros;
//! # extern crate fundamental_server;
//! # extern crate fundamental_sql_memory;
//! # extern crate tokio;
//! use std::sync::Arc;
//!
//! use fundamental_authz::AuthzError;
//! use fundamental_authz::authorizer::{AuthorizerExt, DynAuthorizer, HasAuthorizer};
//! use fundamental_authz::middleware::{Authorized, Forbidden, authorize};
//! use fundamental_authz::schema::NamespaceExt;
//! use fundamental_authz::tuple::SubjectRef;
//! use fundamental_core::AnyError;
//! use fundamental_macros::Namespace;
//! use fundamental_server::{HttpContext, Route};
//! # use fundamental_auth::{AuthenticatedPrincipal, UserId};
//! # use fundamental_authz::authorizer::NativeEngine;
//! # use fundamental_authz::backend::MemoryTupleStore;
//! # use fundamental_authz::schema::SchemaIr;
//! # use fundamental_server::PathParams;
//! # use fundamental_sql_memory::MemoryDatabase;
//!
//! #[derive(Namespace)]
//! enum User {}
//!
//! #[derive(Namespace)]
//! enum Team {
//!     #[relation(direct(User))]
//!     Member,
//! }
//!
//! #[derive(Namespace)]
//! enum Folder {
//!     #[relation(direct(User))]
//!     Editor,
//! }
//!
//! #[derive(Namespace)]
//! enum Document {
//!     #[relation(direct(User))]
//!     Owner,
//!     #[relation(union(Owner, direct(User)))]
//!     Editor,
//!     #[relation(union(Editor, direct(User)))]
//!     Viewer,
//! }
//!
//! #[derive(Clone)]
//! struct AppState {
//!     authz: Arc<dyn DynAuthorizer>,
//! }
//!
//! impl HasAuthorizer for AppState {
//!     fn authorizer(&self) -> &dyn DynAuthorizer {
//!         self.authz.as_ref()
//!     }
//! }
//!
//! /// What the person may do on one document. The view draws from it and knows no relation.
//! struct DocumentActions {
//!     edit: bool,
//!     delete: bool,
//!     move_to_drafts: bool,
//!     share_with_writers: bool,
//! }
//!
//! /// The page's questions, asked in one call: one read point, one zookie, the answers in the
//! /// order asked.
//! async fn document_actions(
//!     authz: &dyn DynAuthorizer,
//!     me: &SubjectRef,
//!     document: &str,
//! ) -> Result<DocumentActions, AuthzError> {
//!     let mut answers = authz
//!         .can_each(me.clone(), [Document::Editor, Document::Owner], document)
//!         .and_can(me.clone(), Folder::Editor, "drafts")
//!         .and_can(me.clone(), Team::Member, "writers")
//!         .await?
//!         .into_iter();
//!     // Read in the order asked. A missing answer draws its button hidden, never shown.
//!     let mut next = move || answers.next() == Some(true);
//!     Ok(DocumentActions {
//!         edit: next(),
//!         delete: next(),
//!         move_to_drafts: next(),
//!         share_with_writers: next(),
//!     })
//! }
//!
//! /// The view hides every button the answers rule out.
//! fn view(can: &DocumentActions) -> String {
//!     let mut page = String::from("<h1>Document</h1>");
//!     for (shown, button) in [
//!         (can.edit, "<button>Edit</button>"),
//!         (can.delete, "<button>Delete</button>"),
//!         (can.move_to_drafts, "<button>Move to drafts</button>"),
//!         (can.share_with_writers, "<button>Share with writers</button>"),
//!     ] {
//!         if shown {
//!             page.push_str(button);
//!         }
//!     }
//!     page
//! }
//!
//! /// `GET /documents/{id}`: the page, behind its own guard.
//! fn document_page() -> Route<AppState> {
//!     Route::get("/documents/{id}", |ctx: HttpContext<AppState>, _input: ()| async move {
//!         // The subject is the request's principal, never a value from the body or the query.
//!         let me = User::subject(ctx.principal()?.user_id.as_str())?;
//!         // The guard leaves the document it authorized in the context; without it, refuse.
//!         let document =
//!             Authorized::<Document>::from_context(&ctx).ok_or(Forbidden::MissingObject)?;
//!         let can = document_actions(ctx.state().authz.as_ref(), &me, document.id()).await?;
//!         Ok::<_, AnyError>(view(&can))
//!     })
//!     .middleware(authorize(Document::Viewer))
//! }
//!
//! /// `POST /documents/{id}/delete`: the action the delete button calls keeps its own guard.
//! fn delete_document() -> Route<AppState> {
//!     Route::post("/documents/{id}/delete", |_ctx: HttpContext<AppState>, _input: ()| async move {
//!         Ok::<_, AnyError>(())
//!     })
//!     .middleware(authorize(Document::Owner))
//! }
//! # fn as_user(state: AppState, user: &str) -> HttpContext<AppState> {
//! #     HttpContext::new(state, "req-1")
//! #         .with_params(PathParams::from_iter([("id".to_string(), "readme".to_string())]))
//! #         .with_principal(Some(AuthenticatedPrincipal {
//! #             user_id: UserId::new(user),
//! #             device_id: None,
//! #             scopes: Vec::new(),
//! #             expires_at: 0,
//! #         }))
//! # }
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() {
//! # let schema = SchemaIr::builder()
//! #     .namespace::<User>()
//! #     .namespace::<Team>()
//! #     .namespace::<Folder>()
//! #     .namespace::<Document>()
//! #     .build()
//! #     .expect("a valid schema");
//! # let store = MemoryTupleStore::new(MemoryDatabase::new());
//! # let authz: Arc<dyn DynAuthorizer> = Arc::new(NativeEngine::new(store, Arc::new(schema)));
//! # authz
//! #     .grant(User::subject("alice"), Document::Editor, "readme")
//! #     .await
//! #     .expect("grant");
//! # let state = AppState { authz };
//!
//! // Alice edits the readme but does not own it: her page has no delete button.
//! let page = document_page()
//!     .dispatch(as_user(state.clone(), "alice"), Vec::new())
//!     .await
//!     .expect("alice views the readme");
//! let page = String::from_utf8(page).expect("utf-8");
//! assert!(page.contains("Edit") && !page.contains("Delete"));
//!
//! // A hidden button protects nothing: the delete action refuses her on its own.
//! let refused = delete_document()
//!     .dispatch(as_user(state, "alice"), Vec::new())
//!     .await
//!     .expect_err("alice does not own the readme");
//! assert_eq!(refused.get().http_status_code(), 403);
//! # }
//! ```
//!
//! **The call draws; it never protects.** A hidden button is not a permission: anyone can send
//! the request the button would have sent. Every action a button leads to is its own endpoint
//! and keeps its own `authorize(...)` guard, as `delete_document` does above. Never leave an
//! action protected only by a button the page did not draw.
//!
//! What one call guarantees:
//!
//! - **One read point.** Every question is answered from one read scope, so a role that
//!   changes while the page is drawn never gives a page that no single state of the
//!   permissions allows.
//! - **One zookie.** [`response`](authorizer::CheckManyBuilder::response) returns the answers
//!   with the one [`Zookie`](zookie::Zookie) they were all evaluated at.
//! - **The answers in the order asked.** One `bool` per question, a duplicate answered each
//!   time, so the answers map onto a struct by position.
//! - **At most [`Questions::LIMIT`](authorizer::Questions::LIMIT) (256) questions.** More is
//!   refused with [`AuthzError::TooManyQuestions`] before any read; nothing is truncated. A page
//!   that needs more asks once per section.
//! - **An error fails the whole call.** An unknown relation, a bound hit or a storage failure
//!   is the call's error, with no answers. A question that could not be decided is never
//!   answered `false`, so a backend problem never draws as "this person may do nothing".
//!
//! **Pin the freshness after a write.** A page drawn right after a write that changes what it
//! shows (a grant, a revoke, a new owner) passes the write's zookie to
//! [`at_least_as_fresh`](authorizer::CheckManyBuilder::at_least_as_fresh), so the answers
//! reflect it. Otherwise the call reads at the same default freshness as
//! [`can`](authorizer::AuthorizerExt::can):
//!
//! ```rust
//! # extern crate fundamental_authz;
//! # extern crate fundamental_macros;
//! # use fundamental_authz::AuthzError;
//! # use fundamental_authz::authorizer::{AuthorizerExt, DynAuthorizer};
//! # use fundamental_authz::schema::NamespaceExt;
//! # use fundamental_macros::Namespace;
//! # #[derive(Namespace)] enum User {}
//! # #[derive(Namespace)] enum Document {
//! #     #[relation(direct(User))] Owner,
//! #     #[relation(union(Owner, direct(User)))] Editor,
//! # }
//! # async fn demo(authz: &dyn DynAuthorizer) -> Result<(), AuthzError> {
//! let written = authz.grant(User::subject("bob"), Document::Owner, "roadmap").await?;
//! let answers = authz
//!     .can_each(User::subject("bob"), [Document::Editor, Document::Owner], "roadmap")
//!     .at_least_as_fresh(written)
//!     .await?;
//! # Ok(())
//! # }
//! ```
//!
//! # Testing permissions in memory
//!
//! An app's permission tests run its real authorizer, over its real schema, on
//! `MemoryTupleStore`: a tuple store held in a `MemoryDatabase`, with no container and no SQLite.
//! It reads, writes and deletes as `SqlTupleStore` does. A stub that answers from a list of
//! strings evaluates none of the declared relations, so it cannot prove them.
//!
//! The store is behind the `sql-memory` feature. Turn it on under `[dev-dependencies]` only:
//!
//! ```toml
//! [dev-dependencies]
//! fundamental = { workspace = true, features = ["sql-memory"] }
//! ```
//!
//! The store forgets everything when its database is dropped, so it is for tests. It must never
//! be an app's store in production: every grant and revocation would be gone at the next
//! restart. `OfflineTupleStore` is not the test store either: it holds the on-device mirror.
//!
//! The examples below name each crate directly. An app reaches them through the umbrella, as
//! `fundamental::authz`, `fundamental::sql_memory`, `fundamental::sql`, `fundamental::db` and so
//! on, and the derives as `fundamental::Namespace` and `fundamental::Model`.
//!
//! ## Decisions, guards and the approved table
//!
//! The test builds the app's state over the memory store with the `authorizer(store)` function
//! that `fun add authz` writes into `src/authz.rs`, grants through the usual API and asks. Each
//! `async fn` below that checks something is a `#[tokio::test]` in an app:
//!
//! ```rust
//! use std::sync::Arc;
//!
//! use fundamental_auth::{AuthenticatedPrincipal, UserId};
//! use fundamental_authz::authorizer::{
//!     AuthorizerExt, DynAuthorizer, HasAuthorizer, NativeEngine,
//! };
//! use fundamental_authz::backend::MemoryTupleStore;
//! use fundamental_authz::middleware::authorize;
//! use fundamental_authz::schema::{NamespaceExt, Relation, SchemaIr};
//! use fundamental_authz::tuple::TupleStore;
//! use fundamental_core::AnyError;
//! use fundamental_macros::Namespace;
//! use fundamental_server::{HttpContext, PathParams, Route};
//! use fundamental_sql_memory::MemoryDatabase;
//!
//! #[derive(Namespace)]
//! enum User {}
//!
//! /// Three roles, and the permissions derived from them.
//! #[derive(Namespace, Clone, Copy, Debug, PartialEq)]
//! enum Team {
//!     #[relation(direct(User))]
//!     Owner,
//!     #[relation(union(Owner, direct(User)))]
//!     Editor,
//!     #[relation(union(Editor, direct(User)))]
//!     Member,
//!     #[relation(Member)]
//!     Read,
//!     #[relation(Editor)]
//!     Write,
//!     #[relation(Owner)]
//!     Delete,
//! }
//!
//! // `src/authz.rs`, as `fun add authz` writes it (the schema list shortened).
//! fn authorizer<S: TupleStore + 'static>(store: S) -> Arc<dyn DynAuthorizer> {
//!     let schema = SchemaIr::builder()
//!         .namespace::<User>()
//!         .namespace::<Team>()
//!         .build()
//!         .expect("the authorization schema compiles");
//!     Arc::new(NativeEngine::new(store, Arc::new(schema)))
//! }
//!
//! #[derive(Clone)]
//! struct AppState {
//!     authz: Arc<dyn DynAuthorizer>,
//! }
//!
//! impl HasAuthorizer for AppState {
//!     fn authorizer(&self) -> &dyn DynAuthorizer {
//!         self.authz.as_ref()
//!     }
//! }
//!
//! /// The guarded action under test.
//! fn delete_team() -> Route<AppState> {
//!     Route::post("/teams/{id}/delete", |_ctx: HttpContext<AppState>, _input: ()| async move {
//!         Ok::<_, AnyError>(())
//!     })
//!     .middleware(authorize(Team::Delete))
//! }
//!
//! /// A request for the team `design`, by `user` or signed out.
//! fn request(state: &AppState, user: Option<&str>) -> HttpContext<AppState> {
//!     let principal = user.map(|user| AuthenticatedPrincipal {
//!         user_id: UserId::new(user),
//!         device_id: None,
//!         scopes: Vec::new(),
//!         expires_at: 0,
//!     });
//!     HttpContext::new(state.clone(), "req-1")
//!         .with_params(PathParams::from_iter([("id".to_string(), "design".to_string())]))
//!         .with_principal(principal)
//! }
//!
//! fn state() -> AppState {
//!     AppState {
//!         authz: authorizer(MemoryTupleStore::new(MemoryDatabase::new())),
//!     }
//! }
//!
//! async fn only_an_owner_deletes_a_team() -> Result<(), AnyError> {
//!     let state = state();
//!     state.authz.grant(User::subject("olivia"), Team::Owner, "design").await?;
//!     state.authz.grant(User::subject("max"), Team::Member, "design").await?;
//!     assert!(state.authz.can(User::subject("olivia"), Team::Delete, "design").await?);
//!
//!     // 200 for the holder.
//!     let allowed = delete_team()
//!         .dispatch(request(&state, Some("olivia")), Vec::new())
//!         .await;
//!     assert!(allowed.is_ok());
//!     // 401 signed out, 403 without the relation.
//!     for (user, status) in [(None, 401), (Some("max"), 403)] {
//!         let refused = delete_team()
//!             .dispatch(request(&state, user), Vec::new())
//!             .await
//!             .expect_err("refused");
//!         assert_eq!(refused.get().http_status_code(), status, "{user:?}");
//!     }
//!     Ok(())
//! }
//!
//! /// Every role against every permission: the declared relations match the approved table,
//! /// both in what they allow and in what they refuse.
//! async fn roles_match_the_approved_table() -> Result<(), AnyError> {
//!     use Team::{Delete, Editor, Member, Owner, Read, Write};
//!     let approved = [
//!         (Member, Read),
//!         (Editor, Read),
//!         (Editor, Write),
//!         (Owner, Read),
//!         (Owner, Write),
//!         (Owner, Delete),
//!     ];
//!     let authz = state().authz;
//!     for role in [Member, Editor, Owner] {
//!         // One person per role, named after it.
//!         let who = User::subject(role.relation_name())?;
//!         authz.grant(who.clone(), role, "design").await?;
//!         for permission in [Read, Write, Delete] {
//!             let may = authz.can(who.clone(), permission, "design").await?;
//!             assert_eq!(may, approved.contains(&(role, permission)), "{role:?} {permission:?}");
//!         }
//!     }
//!     Ok(())
//! }
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> Result<(), AnyError> {
//! #     only_an_owner_deletes_a_team().await?;
//! #     roles_match_the_approved_table().await
//! # }
//! ```
//!
//! ## A row and its tuple in one transaction
//!
//! A domain function generic over `Repositories` writes a row and its tuple together with
//! `write_tuples`. It runs on a pool in production and, unchanged, on the memory database the
//! tuple store holds its tuples in, so "both or neither" is a fast test:
//!
//! ```rust
//! use std::slice::from_ref;
//! use std::sync::Arc;
//!
//! use fundamental_authz::AuthzError;
//! use fundamental_authz::authorizer::{AuthorizerExt, DynAuthorizer, NativeEngine};
//! use fundamental_authz::backend::{MemoryTupleStore, write_tuples};
//! use fundamental_authz::schema::{NamespaceExt, Relation, RelationName, SchemaIr};
//! use fundamental_authz::tuple::RelationTuple;
//! use fundamental_core::{AnyError, Error as _};
//! use fundamental_db::{
//!     ConstraintKind, DatabaseError, IsolationLevel, KeyedRepository as _,
//!     RepositoryTransaction as _,
//! };
//! use fundamental_macros::{Model, Namespace};
//! use fundamental_sql::{Repositories, RepositoriesTransaction as _};
//! use fundamental_sql_memory::MemoryDatabase;
//!
//! #[derive(Namespace)]
//! enum User {}
//!
//! #[derive(Namespace)]
//! enum Document {
//!     #[relation(direct(User))]
//!     Owner,
//! }
//!
//! #[derive(Clone, Model)]
//! #[model(sql, table = "documents")]
//! struct DocumentRow {
//!     #[model(id)]
//!     id: String,
//!     title: String,
//! }
//!
//! /// The row and its owner's tuple: both are written, or neither is.
//! async fn create<R: Repositories>(
//!     rows: &R,
//!     document: &DocumentRow,
//!     owner: &str,
//! ) -> Result<(), AuthzError> {
//!     let tuple = RelationTuple::new(
//!         Document::object(document.id.as_str())?,
//!         RelationName::new(Document::Owner.relation_name())?,
//!         User::subject(owner)?,
//!     );
//!     rows.transaction(IsolationLevel::Serializable, async |tx| {
//!         // The tuple first: a row the database refuses must take it back.
//!         write_tuples(tx, from_ref(&tuple)).await?;
//!         tx.rows::<DocumentRow>().insert(document).await?;
//!         Ok(())
//!     })
//!     .await
//! }
//!
//! async fn a_document_and_its_owner_are_written_together() -> Result<(), AnyError> {
//!     let database = MemoryDatabase::new();
//!     let schema = SchemaIr::builder()
//!         .namespace::<User>()
//!         .namespace::<Document>()
//!         .build()?;
//!     let authz: Arc<dyn DynAuthorizer> = Arc::new(NativeEngine::new(
//!         MemoryTupleStore::new(database.clone()),
//!         Arc::new(schema),
//!     ));
//!     let mut plan = DocumentRow {
//!         id: "plan".to_owned(),
//!         title: "Plan".to_owned(),
//!     };
//!     let title = async || -> Result<_, AnyError> {
//!         let row = database.repository::<DocumentRow>().find(&"plan".to_owned()).await?;
//!         Ok(row.map(|row| row.title))
//!     };
//!
//!     // Both.
//!     create(&database, &plan, "alice").await?;
//!     assert_eq!(title().await?.as_deref(), Some("Plan"));
//!     assert!(authz.can(User::subject("alice"), Document::Owner, "plan").await?);
//!
//!     // Neither: the id is taken, so the transaction rolls back after the tuple was written.
//!     plan.title = "Mallory's plan".to_owned();
//!     let refused = create(&database, &plan, "mallory").await.expect_err("the id is taken");
//!     assert!(
//!         matches!(
//!             &refused,
//!             AuthzError::Storage(DatabaseError::ConstraintViolation {
//!                 kind: ConstraintKind::Unique,
//!                 ..
//!             })
//!         ),
//!         "{refused:?}"
//!     );
//!     assert_eq!(refused.error_code(), "DB_003");
//!     assert_eq!(title().await?.as_deref(), Some("Plan"));
//!     assert!(!authz.can(User::subject("mallory"), Document::Owner, "plan").await?);
//!     Ok(())
//! }
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> Result<(), AnyError> {
//! #     a_document_and_its_owner_are_written_together().await
//! # }
//! ```
//!
//! ## A time window
//!
//! A relation with a time window is tested at its edges by setting the store's clock with
//! `set_now`, without waiting. Keep a clone of the store to move it with:
//!
//! ```rust
//! use std::collections::BTreeMap;
//! use std::sync::Arc;
//!
//! use fundamental_authz::authorizer::{AuthorizerExt, DynAuthorizer, NativeEngine};
//! use fundamental_authz::backend::MemoryTupleStore;
//! use fundamental_authz::schema::{
//!     CaveatIr, CaveatName, CaveatOperand, CaveatValue, CompareOp, Namespace, NamespaceExt,
//!     Relation, RelationName, SchemaIr,
//! };
//! use fundamental_authz::tuple::{Caveat, CaveatContext, RelationTuple, WallTime};
//! use fundamental_core::AnyError;
//! use fundamental_macros::Namespace;
//! use fundamental_sql_memory::MemoryDatabase;
//!
//! #[derive(Namespace)]
//! enum User {}
//!
//! #[derive(Namespace)]
//! enum Folder {
//!     #[relation(direct(User))]
//!     Reviewer,
//! }
//!
//! /// `from <= now < until`, declared where the app assembles its schema.
//! fn schema() -> Result<SchemaIr, AnyError> {
//!     let compare = |op, bound: &str| CaveatIr::Compare {
//!         left: CaveatOperand::Param("now".into()),
//!         op,
//!         right: CaveatOperand::Param(bound.into()),
//!     };
//!     let window = CaveatIr::And(vec![
//!         compare(CompareOp::Gte, "from"),
//!         compare(CompareOp::Lt, "until"),
//!     ]);
//!     let folder = Folder::ir()
//!         .with_caveats(BTreeMap::from([(CaveatName::new("in_window")?, window)]));
//!     Ok(SchemaIr::builder()
//!         .namespace::<User>()
//!         .namespace_ir(folder)
//!         .build()?)
//! }
//!
//! async fn a_reviewer_reviews_only_inside_the_window() -> Result<(), AnyError> {
//!     const FROM: u64 = 1_790_845_200; // 2026-10-01T09:00:00Z
//!     const UNTIL: u64 = FROM + 8 * 3600;
//!
//!     let store = MemoryTupleStore::new(MemoryDatabase::new());
//!     let authz: Arc<dyn DynAuthorizer> =
//!         Arc::new(NativeEngine::new(store.clone(), Arc::new(schema()?)));
//!     let tuple = RelationTuple::new(
//!         Folder::object("reports")?,
//!         RelationName::new(Folder::Reviewer.relation_name())?,
//!         User::subject("erin")?,
//!     )
//!     .with_caveat(Caveat::new(
//!         CaveatName::new("in_window")?,
//!         CaveatContext::new()
//!             .with("from", CaveatValue::Timestamp(FROM.cast_signed()))
//!             .with("until", CaveatValue::Timestamp(UNTIL.cast_signed())),
//!     ));
//!     authz.write(&[tuple]).await?;
//!
//!     for (now, admits) in [(FROM - 1, false), (FROM, true), (UNTIL - 1, true), (UNTIL, false)] {
//!         store.set_now(WallTime::from_unix_seconds(now));
//!         let may = authz.can(User::subject("erin"), Folder::Reviewer, "reports").await?;
//!         assert_eq!(may, admits, "at {now}");
//!     }
//!     Ok(())
//! }
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> Result<(), AnyError> {
//! #     a_reviewer_reviews_only_inside_the_window().await
//! # }
//! ```
//!
//! ## What memory does not cover
//!
//! The memory database does not simulate a database under load. Its transactions run side by
//! side, and a commit is refused, as a retryable `DatabaseError::Transaction`, when rows of a
//! model the transaction used were written outside it meanwhile. `Repositories::transaction`
//! runs its closure once in memory and does not retry it, so a test that writes beside an open
//! transaction gets that error. These stay with tests against a real database:
//!
//! - **Conflicts and retries.** Memory refuses by whole table, so it can refuse two writes that
//!   a database would both commit, and only a pool runs the closure again.
//! - **Lock waits.** No statement waits on another transaction's row.
//! - **Savepoints.** A memory transaction has none: asking it for one does not compile.
//! - **Decisions inside a transaction.** `check_in`, `check_in_locked` and `expand_in`
//!   (`TransactionalAuthorizer`) exist for the SQL store alone.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]

// Lets `#[derive(Namespace)]`'s `::fundamental_authz::…` paths resolve inside this crate.
extern crate self as fundamental_authz;

pub mod authorizer;
pub mod backend;
pub mod engine;
mod error;
#[cfg(feature = "server")]
pub mod middleware;
pub mod schema;
#[cfg(feature = "service")]
pub mod service;
pub mod tuple;
pub mod zookie;

/// The relation-tuple table as migrations an app's migrator applies; see
/// [`backend::SqlTupleStore::verify_schema`].
#[cfg(feature = "sql")]
pub use backend::SQL_TUPLE_MIGRATIONS;
pub use error::AuthzError;
