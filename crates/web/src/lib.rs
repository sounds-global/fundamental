//! Server-rendered web surface for the [Fundamental](https://docs.rs/fundamental) framework.
//!
//! A surface can call only the actions it lists in `mount_actions!`:
//!
//! ```compile_fail
//! use fundamental_core::AnyError;
//! use fundamental_macros::{action, mount_actions};
//! use fundamental_web::HttpContext;
//!
//! #[action(POST, "/api/greet")]
//! async fn greet(_c: HttpContext<()>, name: String) -> Result<String, AnyError> { Ok(name) }
//!
//! #[action(POST, "/api/farewell")]
//! async fn farewell(_c: HttpContext<()>, name: String) -> Result<String, AnyError> { Ok(name) }
//!
//! mount_actions! { Greet } // only `Greet` is mounted on this surface
//!
//! // `Farewell` is not mounted, so the `actions` module has no `farewell` stub:
//! let _unmounted = actions::farewell;
//! ```
//!
//! # Page data
//!
//! A page reads its data through a query hook. Declare an action that is a query (a `GET`
//! action is one; `reactive(query)` makes any method one), list it in `mount_actions!`, and give
//! the generated `actions::use_<name>()` to [`Query`]. The same code serves both sides:
//!
//! - On the server the query dispatches the action in process, through its middleware and with
//!   no HTTP round trip, and its value is serialized into the page.
//! - In the browser the query hydrates from that value instead of fetching again. It reads again
//!   when its [`source`](ActionHook::source) changes and, under an [`AsyncDefaults`], after every
//!   write a [`Mutation`] makes that went through.
//!
//! How a page uses a hook depends on what the data is to it:
//!
//! - **The page's own data**, what it is about and what names it: add
//!   [`.blocking()`](ActionHook::blocking). The response waits for it, so the page's head can come
//!   from it ([`PageContext::set_title`] inside the `<Query>`), and a failure answers the whole
//!   page as a loader's [`PageRefusal`] does: the gate for a `401`, the not-found page for any
//!   other client status, the error page for a server status.
//! - **Secondary data** (a count, a sidebar, comments): the plain hook. It does not hold the
//!   response; `<Query>` shows its pending view until the value is there.
//! - **Data only the browser should read**: [`.local()`](ActionHook::local). The server never
//!   runs it, so it cannot be `.blocking()`.
//! - **A write**: an action that is a mutation (`POST`, `PUT`, `PATCH` or `DELETE`, or
//!   `reactive(mutation)`) answering an [`Outcome`](fundamental_core::action::Outcome). Give its
//!   `actions::use_<name>()` to [`Mutation`], whose children get a [`MutationScope`] to
//!   [`submit`](MutationScope::submit) with.
//!
//! An action whose path has captures is called at a filled path with
//! [`.at(..)`](ActionHook::at).
//!
//! ```
//! use fundamental_core::AnyError;
//! use fundamental_core::action::Outcome;
//! use fundamental_macros::{action, mount_actions};
//! use fundamental_web::prelude::*;
//! use fundamental_web::{HttpContext, PageContext};
//!
//! #[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
//! struct CommentPage {
//!     number: u32,
//! }
//!
//! // The page's own data.
//! #[action(GET, "/api/project")]
//! async fn project(_ctx: HttpContext<()>) -> Result<String, AnyError> {
//!     Ok("Apollo".to_owned())
//! }
//!
//! // Secondary data, read again when its input changes.
//! #[action(GET, "/api/comments")]
//! async fn comments(_ctx: HttpContext<()>, page: CommentPage) -> Result<Vec<String>, AnyError> {
//!     Ok(vec![format!("comment on page {}", page.number)])
//! }
//!
//! // A write: under an `<AsyncDefaults>`, every query reads again once it goes through.
//! #[action(POST, "/api/project/name")]
//! async fn rename(_ctx: HttpContext<()>, name: String) -> Result<Outcome<String>, AnyError> {
//!     Ok(Outcome::changed(name))
//! }
//!
//! mount_actions! { Project, Comments, Rename }
//!
//! #[component]
//! fn ProjectPage() -> impl IntoView {
//!     let project = actions::use_project().blocking();
//!     let number = RwSignal::new(1);
//!     let comments = actions::use_comments().source(move || CommentPage { number: number.get() });
//!     let rename = actions::use_rename();
//!     view! {
//!         <Query resource=project let:name>
//!             {expect_context::<PageContext>().set_title(name.clone())}
//!             <h1>{name}</h1>
//!         </Query>
//!         <Query resource=comments let:list>
//!             <ul>{list.into_iter().map(|comment| view! { <li>{comment}</li> }).collect_view()}</ul>
//!         </Query>
//!         <button on:click=move |_| number.update(|n| *n += 1)>"More"</button>
//!         <Mutation mutation=rename let:scope>
//!             <button on:click=move |_| scope.submit("Artemis".to_owned())>"Rename"</button>
//!         </Mutation>
//!     }
//! }
//! # fn main() {}
//! ```
//!
//! ## When a loader instead
//!
//! A `loader.rs` beside a page holds a [`Loader`]: a server function, given a [`LoadCx`], that
//! loads the page's model before its view renders. Prefer a query hook, and write a loader only
//! when one of these holds:
//!
//! 1. **The data must not be a public endpoint.** A query hook calls a mounted action, an HTTP
//!    route the browser calls too; a loader runs only on the server, inside the page's request.
//! 2. **The data depends on an object the page's policy granted.** A loader takes it as an
//!    `Authorized<N, R>` argument ([`Granted`]), which only a guard of the page's route grants.
//! 3. **A layout needs a model.** A `loader.rs` that exports `frame` loads it for the layout
//!    beside it.
//! 4. **It reads what only [`LoadCx`] offers**: the page's own URL query decoded and validated
//!    ([`LoadCx::query`], answered as a `400` when it does not), or a route parameter a policy
//!    declared public ([`LoadCx::public_param`], [`LoadCx::public_segment`]).
//! 5. **The page is static**: its data never changes after a write and no island reads it, so
//!    nothing in the browser would read it again.
//!
//! The same holds for [`PageData`], data a page loads on the server before its view.
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]

pub mod prelude;

#[cfg(feature = "live")]
pub mod live;

// Compiled in both render modes: an island renders on the server before it hydrates.
#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod action_client;
#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod action_request;
#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod web_client_error;

#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use action_client::{WebActionTransport, call_action};
#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use action_request::ActionRequest;
#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use web_client_error::{RemoteFault, WebClientError};

#[cfg(feature = "hydrate")]
mod document_locale;
#[cfg(feature = "hydrate")]
mod first_page_data;
#[cfg(feature = "hydrate")]
mod hydrate;
#[cfg(feature = "hydrate")]
mod hydrate_with;
// Exported to the island bootstrap by `wasm-bindgen`, not to Rust.
#[cfg(feature = "hydrate")]
mod island_owner;
// Its decisions are plain functions, compiled for the tests of either build.
#[cfg(any(feature = "hydrate", test))]
mod navigator;
#[cfg(feature = "hydrate")]
mod prefetch;
#[cfg(feature = "hydrate")]
mod scroll;
#[cfg(feature = "hydrate")]
pub use document_locale::document_locale;
#[cfg(feature = "hydrate")]
pub use hydrate::hydrate;
#[cfg(feature = "hydrate")]
pub use hydrate_with::hydrate_with;
#[cfg(feature = "hydrate")]
pub use navigator::navigate_in_place;
#[cfg(feature = "hydrate")]
pub use prefetch::prefetch_links;
#[cfg(feature = "hydrate")]
pub use scroll::scroll_to_top;

#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use fundamental_core::escape;

#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod hooks;
#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use hooks::*;

#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod async_ui;
#[cfg(any(feature = "ssr", feature = "hydrate"))]
#[doc(hidden)]
pub use async_ui::Writes;
#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use async_ui::{
    ActionHook, AsyncDefaults, AsyncDefaultsConfig, AsyncErrorView, AsyncSuccessView, Mutation,
    MutationScope, MutationSource, Query, QuerySource,
};

#[cfg(all(test, target_arch = "wasm32"))]
mod bootstrap_refuses_a_planted_twin;
#[cfg(feature = "ssr")]
mod default_document;
#[cfg(feature = "ssr")]
mod document;
#[cfg(feature = "ssr")]
mod hydration_bootstrap;
#[cfg(feature = "ssr")]
mod hydration_script;
#[cfg(feature = "ssr")]
mod hydration_script_csp_hash;
#[cfg(feature = "ssr")]
mod share_card;
#[cfg(feature = "ssr")]
mod site_icon;

#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod navigation_render;
#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use navigation_render::{
    BUILD_HEADER, BUILD_META, NAVIGATION_RENDER, NAVIGATION_RENDER_HEADER,
};

#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod page_context;

#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod slot;
#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use slot::slot;

#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod module_script;
#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod page_head;

#[cfg(feature = "ssr")]
mod in_language;
#[cfg(feature = "ssr")]
mod in_request_language;
#[cfg(feature = "ssr")]
mod page_data;
#[cfg(feature = "ssr")]
mod render;
#[cfg(feature = "ssr")]
mod render_options;
#[cfg(feature = "ssr")]
mod render_page;
#[cfg(feature = "ssr")]
mod render_page_stream;
#[cfg(feature = "ssr")]
mod render_page_under;
#[cfg(feature = "ssr")]
mod render_page_with;

#[cfg(any(feature = "ssr", feature = "hydrate"))]
mod page;
#[cfg(feature = "ssr")]
mod rendered_page;
#[cfg(feature = "ssr")]
mod web_server;

#[cfg(feature = "ssr")]
pub use default_document::default_document;
#[cfg(feature = "ssr")]
pub use document::Document;
#[cfg(feature = "ssr")]
pub use hydration_bootstrap::hydration_bootstrap;
#[cfg(feature = "ssr")]
pub use hydration_script::hydration_script;
#[cfg(feature = "ssr")]
pub use hydration_script_csp_hash::hydration_script_csp_hash;
#[cfg(feature = "ssr")]
pub use in_request_language::{InRequestLanguage, in_request_language};
#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use module_script::ModuleScript;
#[cfg(feature = "ssr")]
pub use page::{
    Cache, Granted, GuardState, Guarded, GuardedPolicy, Join, LoadCx, Loader, Loads, Open,
    PageError, PagePolicy, PagePolicyError, PagePolicyGuard, PageRefusal, PageRoute, PendingGuard,
    PolicyChain, Requirement, Sourced, at,
};
#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use page::{GateReason, PublicSegment, Refused};
#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use page_context::PageContext;
#[cfg(feature = "ssr")]
pub use page_data::PageData;
#[cfg(any(feature = "ssr", feature = "hydrate"))]
pub use page_head::PageHead;
#[cfg(feature = "ssr")]
pub use render::render_to_html;
#[cfg(feature = "ssr")]
pub use render_page::render_page;
#[cfg(feature = "ssr")]
pub use render_page_stream::{render_page_stream, render_page_stream_with};
#[cfg(feature = "ssr")]
pub use render_page_under::render_page_under;
#[cfg(feature = "ssr")]
pub use render_page_with::render_page_with;
#[cfg(feature = "ssr")]
pub use rendered_page::RenderedPage;
#[cfg(feature = "ssr")]
pub use share_card::ShareCard;
#[cfg(feature = "ssr")]
pub use site_icon::SiteIcon;
#[cfg(feature = "ssr")]
pub use web_server::WebServer;

/// A running web surface's listener, returned by [`WebServer::serve`].
#[cfg(feature = "ssr")]
pub use fundamental_api::ApiListener as WebListener;

/// The `Referrer-Policy` a surface sends, or a page chooses for its own answer.
pub use fundamental_core::referrer::ReferrerPolicy;

/// The HTTP construction types a web surface is built from.
#[cfg(feature = "ssr")]
pub use fundamental_server::{
    BuildName, ContentSecurityPolicy, CredentialSource, CspHash, CspSource, FrameAncestors,
    FrameSource, Hsts, HstsMaxAge, HttpContext, Indexing, Locale, LocalePolicy, LocaleSource,
    Method, NAVIGATE_HEADER, OpenerPolicy, PathParams, PreferencePolicy, Route, Router,
    SecurityHeaders, ServerConfig, ServerError, ServerListener, StaticAsset, StaticExport,
    StaticExportError, StaticExportReport, StaticParams, StaticSource,
};

/// The address vocabulary a market-addressed surface is built from.
///
/// Not gated on `ssr`: a page file names these and compiles into both bundles.
pub use fundamental_core::address::{
    AbsoluteUrl, AddressError, AddressSpace, LocalePrefixSet, PageLanguage, PageSlug, PrefixScope,
    RequestAddress, ResolvedAddress, SlugStatus, SlugTable, SlugTableBuilder, WebOrigin,
};
