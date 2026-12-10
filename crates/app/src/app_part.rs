use std::future::Future;
use std::pin::Pin;

use fundamental_auth::SharedVerifier;
use fundamental_config::AppSettings;
use fundamental_core::{AnyError, ReadinessProbe};
use fundamental_runtime::{MetricsRenderer, Surface};
use fundamental_server::{Router, ServerConfig};

use crate::Served;

/// The future an [`AppPart::prepare`] returns: the part prepared, or why it could not be.
pub type PrepareFuture<'a> = Pin<Box<dyn Future<Output = Result<(), AnyError>> + Send + 'a>>;

/// What a library adds to an [`App`](crate::App) beside its pages, added with [`App::part`](crate::App::part).
pub trait AppPart<S>: Send + Sync + 'static {
    /// Adds this part's routes and settings to `router` and `server`, once per serve or check.
    ///
    /// # Errors
    /// Whatever this part refuses: its settings, a path another route already serves. The app
    /// returns it as [`AppError::PartFailed`](crate::AppError::PartFailed), naming the part and
    /// `install`, with this error as its source.
    fn install(
        &self,
        served: &Served,
        router: Router<S>,
        server: ServerConfig,
    ) -> Result<(Router<S>, ServerConfig), AnyError>;

    /// Prepares this part, awaited once per serve before any listener opens; does nothing by
    /// default.
    ///
    /// It runs once the state is built and `router`, the router the web listener serves, is
    /// built with every part's [`install`](Self::install), and before the admin port, the
    /// session verifier and every surface are built, so it may await what the first request
    /// needs: an address registry loaded over the network, a cache warmed from the database.
    /// `router` is `None` when the process runs no web listener. Parts are prepared one after
    /// another, in the order they were added, each in a `prepare` span naming it and its
    /// `the part is prepared` event saying how long it took. A failure stops the start with
    /// [`AppError::PreparationFailed`](crate::AppError::PreparationFailed), naming the part,
    /// its cause kept, and nothing is served. A [`check`](crate::App::check) never prepares a
    /// part, since preparing does I/O.
    ///
    /// ```
    /// # extern crate fundamental_app;
    /// # extern crate fundamental_server;
    /// # extern crate tracing;
    /// use std::sync::{Arc, OnceLock};
    ///
    /// use fundamental_app::{App, AppPart, PrepareFuture, Served};
    /// use fundamental_core::AnyError;
    /// use fundamental_server::{Router, ServerConfig};
    /// use tracing::debug;
    ///
    /// /// Learns every page the app serves before the first request.
    /// struct Sitemap {
    ///     pages: Arc<OnceLock<Vec<String>>>,
    /// }
    ///
    /// impl AppPart<()> for Sitemap {
    ///     fn install(
    ///         &self,
    ///         _served: &Served,
    ///         router: Router<()>,
    ///         server: ServerConfig,
    ///     ) -> Result<(Router<()>, ServerConfig), AnyError> {
    ///         Ok((router, server))
    ///     }
    ///
    ///     fn prepare<'a>(
    ///         &'a self,
    ///         _served: &'a Served,
    ///         router: Option<&'a Router<()>>,
    ///     ) -> PrepareFuture<'a> {
    ///         Box::pin(async move {
    ///             // Await what the first request needs here.
    ///             let pages = router.map(Router::page_paths).unwrap_or_default();
    ///             let pages = pages.into_iter().map(str::to_owned).collect();
    ///             if self.pages.set(pages).is_err() {
    ///                 debug!("the sitemap was prepared by an earlier serve, so its pages are kept");
    ///             }
    ///             Ok(())
    ///         })
    ///     }
    /// }
    ///
    /// let app: App<()> = App::new("www").part(Sitemap { pages: Arc::default() });
    /// # let _ = app;
    /// ```
    ///
    /// # Errors
    /// Whatever keeps this part from serving its first request.
    fn prepare<'a>(
        &'a self,
        served: &'a Served,
        router: Option<&'a Router<S>>,
    ) -> PrepareFuture<'a> {
        let _ = (served, router);
        Box::pin(async { Ok(()) })
    }

    /// The surfaces this part runs beside the web listener; none by default.
    ///
    /// Built from `served` alone, in every process the app runs, whether or not it builds the
    /// state; a surface that needs the state comes from [`background`](Self::background).
    ///
    /// # Errors
    /// A surface this part cannot build from `served`. The app returns it as
    /// [`AppError::PartFailed`](crate::AppError::PartFailed), naming the part and `surfaces`, with
    /// this error as its source.
    fn surfaces(&self, served: &Served) -> Result<Vec<Box<dyn Surface>>, AnyError> {
        let _ = served;
        Ok(Vec::new())
    }

    /// The background surfaces this part runs over the app's state; none by default.
    ///
    /// A worker, an outbox pump or any other long-running task that needs what the
    /// [`async_state`](crate::App::async_state) (or [`state`](crate::App::state)) built. They
    /// are built once per serve, once the state is built and every part is
    /// [prepared](Self::prepare), after this part's [`surfaces`](Self::surfaces), and the
    /// `the part's background surfaces are built` event, in a `background` span naming the
    /// part, names them and says how long building them took. They start with the app's other
    /// surfaces, each logged as it starts, and stop on the same shutdown signal, each logged as
    /// it drains. One that fails to start stops the app with
    /// [`RuntimeError::Start`](fundamental_runtime::RuntimeError::Start), its cause kept and
    /// logged once, on the line that says the app stopped; a surface this part cannot build
    /// stops the start with [`AppError::BackgroundUnbuilt`](crate::AppError::BackgroundUnbuilt),
    /// naming the part, before any listener opens.
    ///
    /// The state is built only by a process that serves over it, one that runs the web or the
    /// API listener, so a process that runs neither builds no background surface; nor does a
    /// [`check`](crate::App::check) of an `async_state`, which it never builds. A check of a
    /// [`state`](crate::App::state) builds them and starts none.
    ///
    /// ```
    /// # extern crate fundamental_app;
    /// # extern crate fundamental_runtime;
    /// # extern crate fundamental_server;
    /// # extern crate tokio;
    /// use std::time::Duration;
    ///
    /// use fundamental_app::{App, AppPart, Served};
    /// use fundamental_core::AnyError;
    /// use fundamental_runtime::{SpawnedSurface, Surface};
    /// use fundamental_server::{Router, ServerConfig};
    /// use tokio::time::interval;
    ///
    /// /// What the app awaits before serving: here, how often to sweep expired sessions.
    /// #[derive(Clone)]
    /// struct State {
    ///     sweep_every: Duration,
    /// }
    ///
    /// /// Sweeps expired sessions while the app runs.
    /// struct Sweeper;
    ///
    /// impl AppPart<State> for Sweeper {
    ///     fn install(
    ///         &self,
    ///         _served: &Served,
    ///         router: Router<State>,
    ///         server: ServerConfig,
    ///     ) -> Result<(Router<State>, ServerConfig), AnyError> {
    ///         Ok((router, server))
    ///     }
    ///
    ///     fn background(
    ///         &self,
    ///         _served: &Served,
    ///         state: &State,
    ///     ) -> Result<Vec<Box<dyn Surface>>, AnyError> {
    ///         let every = state.sweep_every;
    ///         let sweeper = SpawnedSurface::new("session-sweeper", async move {
    ///             let mut ticker = interval(every);
    ///             loop {
    ///                 ticker.tick().await;
    ///                 // Sweep here.
    ///             }
    ///         });
    ///         Ok(vec![Box::new(sweeper)])
    ///     }
    /// }
    ///
    /// let app: App<State> = App::new("www")
    ///     .async_state(|_served| async {
    ///         Ok::<_, AnyError>(State { sweep_every: Duration::from_secs(60) })
    ///     })
    ///     .part(Sweeper);
    /// # let _ = app;
    /// ```
    ///
    /// # Errors
    /// A surface this part cannot build from `served` and `state`.
    fn background(&self, served: &Served, state: &S) -> Result<Vec<Box<dyn Surface>>, AnyError> {
        let _ = (served, state);
        Ok(Vec::new())
    }

    /// The readiness probes this part adds to the admin port; none by default.
    ///
    /// Each is checked on every `/ready`, and readiness answers not-ready, naming it, while it
    /// fails. Built once per serve or check, only when the app runs its admin listener; a
    /// probe's name must differ from every other probe's.
    ///
    /// # Errors
    /// A probe this part cannot build from `served`. The app returns it as
    /// [`AppError::PartFailed`](crate::AppError::PartFailed), naming the part and `probes`, with
    /// this error as its source.
    fn probes(&self, served: &Served) -> Result<Vec<Box<dyn ReadinessProbe>>, AnyError> {
        let _ = served;
        Ok(Vec::new())
    }

    /// The renderers whose Prometheus text the admin port's `/metrics` adds after the
    /// process's own metrics; none by default.
    ///
    /// Built once per serve or check, only when the app runs its admin listener. A renderer
    /// that fails fails the scrape, its error logged once as `the metrics scrape failed`.
    ///
    /// ```
    /// # extern crate fundamental_app;
    /// # extern crate fundamental_runtime;
    /// # extern crate fundamental_server;
    /// use std::sync::Arc;
    ///
    /// use fundamental_app::{App, AppPart, Served};
    /// use fundamental_core::AnyError;
    /// use fundamental_runtime::MetricsRenderer;
    /// use fundamental_server::{Router, ServerConfig};
    ///
    /// /// Counts the parcels the app has sent.
    /// struct Parcels;
    ///
    /// impl AppPart<()> for Parcels {
    ///     fn install(
    ///         &self,
    ///         _served: &Served,
    ///         router: Router<()>,
    ///         server: ServerConfig,
    ///     ) -> Result<(Router<()>, ServerConfig), AnyError> {
    ///         Ok((router, server))
    ///     }
    ///
    ///     fn metrics(&self, _served: &Served) -> Result<Vec<MetricsRenderer>, AnyError> {
    ///         let sent: MetricsRenderer =
    ///             Arc::new(|| Ok("# TYPE parcels_sent_total counter\nparcels_sent_total 3\n".to_owned()));
    ///         Ok(vec![sent])
    ///     }
    /// }
    ///
    /// let app: App<()> = App::new("www").part(Parcels);
    /// # let _ = app;
    /// ```
    ///
    /// # Errors
    /// A renderer this part cannot build from `served`. The app returns it as
    /// [`AppError::PartFailed`](crate::AppError::PartFailed), naming the part and `metrics`, with
    /// this error as its source.
    fn metrics(&self, served: &Served) -> Result<Vec<MetricsRenderer>, AnyError> {
        let _ = served;
        Ok(Vec::new())
    }

    /// The session verifier this part attaches to the web listener; none by default.
    ///
    /// A part that reads the session from a cookie (a cookie
    /// [`CredentialSource`](fundamental_server::CredentialSource) set in
    /// [`install`](Self::install)) returns the verifier that turns it into a signed-in
    /// principal. It is built once per serve, from `served` and the app's state, once the state
    /// is built; a check builds it only when it builds the state, which it never does for an
    /// [`async_state`](crate::App::async_state). One verifier at most may be attached across
    /// the app's [`verifier`](crate::App::verifier) and every part's: more is refused with
    /// [`AppError::VerifierGivenTwice`](crate::AppError::VerifierGivenTwice), naming each part
    /// by its type, and a verifier this part cannot build refuses the start with
    /// [`AppError::VerifierUnbuilt`](crate::AppError::VerifierUnbuilt), its cause kept.
    ///
    /// ```
    /// # extern crate fundamental_app;
    /// # extern crate fundamental_auth;
    /// # extern crate fundamental_server;
    /// use fundamental_app::{App, AppPart, Served};
    /// use fundamental_auth::{
    ///     AuthError, AuthenticatedPrincipal, InvalidToken, PrincipalVerifier, SharedVerifier,
    /// };
    /// use fundamental_core::AnyError;
    /// use fundamental_core::secrets::SecretString;
    /// use fundamental_server::{CredentialSource, Router, ServerConfig};
    ///
    /// /// Knows no session yet.
    /// struct Nobody;
    ///
    /// impl PrincipalVerifier for Nobody {
    ///     async fn verify(&self, _: &SecretString) -> Result<AuthenticatedPrincipal, AuthError> {
    ///         Err(AuthError::Invalid(InvalidToken::Unrecognised))
    ///     }
    /// }
    ///
    /// /// Signs readers in with the `__Host-session` cookie.
    /// struct Sessions;
    ///
    /// impl AppPart<()> for Sessions {
    ///     fn install(
    ///         &self,
    ///         _served: &Served,
    ///         router: Router<()>,
    ///         server: ServerConfig,
    ///     ) -> Result<(Router<()>, ServerConfig), AnyError> {
    ///         Ok((router, server.with_credential_source(CredentialSource::cookie("__Host-session"))))
    ///     }
    ///
    ///     fn verifier(&self, _served: &Served, _state: &()) -> Result<Option<SharedVerifier>, AnyError> {
    ///         Ok(Some(SharedVerifier::new(Nobody)))
    ///     }
    /// }
    ///
    /// let app: App<()> = App::new("www").part(Sessions);
    /// # let _ = app;
    /// ```
    ///
    /// # Errors
    /// A verifier this part cannot build from `served` and `state`.
    fn verifier(&self, served: &Served, state: &S) -> Result<Option<SharedVerifier>, AnyError> {
        let _ = (served, state);
        Ok(None)
    }

    /// What a release check asks of this part beyond building it; nothing by default.
    ///
    /// # Errors
    /// What this part would refuse at start-up. The app returns it as
    /// [`AppError::PartFailed`](crate::AppError::PartFailed), naming the part and `check`, with
    /// this error as its source.
    fn check(&self, settings: &AppSettings) -> Result<(), AnyError> {
        let _ = settings;
        Ok(())
    }
}
