//! The [`Authorizer`]: the framework's permission API, its in-process [`NativeEngine`], the
//! object-safe [`DynAuthorizer`] and the [`HasAuthorizer`] seam.
//!
//! # Drawing a page from a many-question check
//!
//! A guard decides whether a request may pass. A page also has to decide what to draw: which of
//! its buttons, menu items and cards this person gets. Ask all of it in one call with
//! [`can_each`](AuthorizerExt::can_each), map the answers onto a struct of booleans, and let the
//! view hide what they rule out. A page with a dozen buttons then costs one read, not one read
//! per button.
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
//! use fundamental_authz::middleware::{Authorized, authorize};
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
//!     let answers = authz
//!         .can_each(me.clone(), [Document::Editor, Document::Owner], document)
//!         .and_can(me.clone(), Folder::Editor, "drafts")
//!         .and_can(me.clone(), Team::Member, "writers")
//!         .await?;
//!     let [edit, delete, move_to_drafts, share_with_writers] = answers[..] else {
//!         unreachable!("one answer per question, in the order asked");
//!     };
//!     Ok(DocumentActions { edit, delete, move_to_drafts, share_with_writers })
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
//!         let document = Authorized::<Document>::from_context(&ctx)
//!             .expect("the guard of this route authorized one document");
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
//! - **One zookie.** [`response`](CheckManyBuilder::response) returns the answers with the one
//!   [`Zookie`](crate::zookie::Zookie) they were all evaluated at.
//! - **The answers in the order asked.** One `bool` per question, a duplicate answered each
//!   time, so the answers map onto a struct by position.
//! - **At most [`Questions::LIMIT`] (256) questions.** More is refused with
//!   [`AuthzError::TooManyQuestions`](crate::AuthzError::TooManyQuestions) before any read;
//!   nothing is truncated. A page that needs more asks once per section.
//! - **An error fails the whole call.** An unknown relation, a bound hit or a storage failure
//!   is the call's error, with no answers. A question that could not be decided is never
//!   answered `false`, so a backend problem never draws as "this person may do nothing".
//!
//! **Pin the freshness after a write.** A page drawn right after a write that changes what it
//! shows (a grant, a revoke, a new owner) passes the write's zookie to
//! [`at_least_as_fresh`](CheckManyBuilder::at_least_as_fresh), so the answers reflect it.
//! Otherwise the call reads at the same default freshness as [`can`](AuthorizerExt::can):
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

#[allow(clippy::module_inception)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "readability baseline"
)]
mod authorizer;
mod authorizer_ext;
mod check_builder;
mod check_many_builder;
mod check_many_response;
mod check_response;
mod dyn_authorizer;
mod expand_response;
mod has_authorizer;
mod list_builder;
mod list_objects_response;
#[cfg(feature = "sql")]
mod locked_decision;
#[cfg(feature = "sql")]
mod locked_questions;
mod native_engine;
mod questions;
#[cfg(feature = "sql")]
mod transactional_authorizer;

pub use authorizer::Authorizer;
pub use authorizer_ext::AuthorizerExt;
pub use check_builder::CheckBuilder;
pub use check_many_builder::CheckManyBuilder;
pub use check_many_response::CheckManyResponse;
pub use check_response::CheckResponse;
pub use dyn_authorizer::DynAuthorizer;
pub use expand_response::ExpandResponse;
pub use has_authorizer::HasAuthorizer;
pub use list_builder::ListBuilder;
pub use list_objects_response::ListObjectsResponse;
#[cfg(feature = "sql")]
pub use locked_decision::LockedDecision;
#[cfg(feature = "sql")]
pub use locked_questions::LockedQuestions;
pub use native_engine::NativeEngine;
pub use questions::Questions;
#[cfg(feature = "sql")]
pub use transactional_authorizer::TransactionalAuthorizer;
