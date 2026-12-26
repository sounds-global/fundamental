use std::any::type_name;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use fundamental_api::ApiServer;
use fundamental_auth::{PrincipalVerifier, SharedVerifier};
use fundamental_config::AppSettings;
use fundamental_core::address::AddressSpace;
use fundamental_core::listen::Listen;
use fundamental_core::{AnyError, ReadinessProbe, ServiceDeclaration, ServiceState};
use fundamental_db::PoolProbe;
use fundamental_i18n::Catalog;
use fundamental_observability::{ObservabilityBuilder, check_release};
use fundamental_runtime::{AdminSurface, Runtime, RuntimeError};
use fundamental_server::{
    ActionDescriptor, CspSource, Indexing, LocaleChoice, LocalePolicy, PreferencePolicy, Router,
    SecurityHeaders, ServerConfig, StaticExport, StaticExportReport, StaticSource,
};
use fundamental_web::{Document, SiteIcon, WebServer, hydration_script_csp_hash};
use prometheus::Registry;
use tokio::runtime::Builder;
use tracing::{debug, error, info, instrument, warn};

use crate::added_part::AddedPart;
use crate::credential_source::CredentialSource;
use crate::declared::Declared;
use crate::launch::Launch;
use crate::part_surfaces::part_surfaces;
use crate::pools::Pools;
use crate::register_app_info::register_app_info;
use crate::scrape::Scrape;
use crate::served_on::ServedOn;
use crate::session_verifier::session_verifier;
use crate::state_source::StateSource;
use crate::unlisted::Unlisted;
use crate::verify::Verify;
use crate::{AppError, AppPart, Served};

const ADMIN: &str = "admin";
const WEB: &str = "web";
const API: &str = "api";
/// Every surface an app may run, in the order it names them.
const SURFACES: [&str; 6] = [ADMIN, WEB, API, "worker", "socket", "sync"];

type Build<T> = Box<dyn Fn() -> Result<T, AnyError> + Send + Sync>;
type Routes<S> = Box<dyn Fn(Router<S>) -> Result<Router<S>, AnyError> + Send + Sync>;
type Admin = Box<dyn Fn(&AppSettings) -> Result<Declared, AnyError> + Send + Sync>;
type Probe = Box<dyn Fn(&Served) -> Result<Box<dyn ReadinessProbe>, AnyError> + Send + Sync>;
type Shutdown = Pin<Box<dyn Future<Output = io::Result<()>> + Send>>;
/// The dev tools' drain of the app's logs and traces, when the app serves them.
#[cfg(feature = "introspect")]
type Drain = Option<fundamental_introspect::Drain>;
#[cfg(not(feature = "introspect"))]
type Drain = Option<()>;

/// One app as one value, served by [`run`](Self::run) and answered in tests by [`router`](Self::router).
///
/// ```
/// # extern crate fundamental_app;
/// # extern crate fundamental_server;
/// use fundamental_server::{HttpContext, Route, Router, ServerError};
/// use fundamental_app::App;
///
/// fn register_pages(router: Router<()>) -> Result<Router<()>, ServerError> {
///     router.route(Route::html("/", |_: HttpContext<()>| async { Ok("<h1>Hi</h1>".to_owned()) }))
/// }
///
/// let app = App::new("www").pages(register_pages).state(|_| Ok(()));
/// assert_eq!(app.router()?.page_paths(), ["/"]);
/// # Ok::<(), fundamental_core::AnyError>(())
/// ```
///
/// # A production-shaped app
///
/// A signed-in site that runs in production uses every hook at once. Its state is awaited
/// before anything serves: the default pool, and the keys session handles are digested under,
/// read from the vault. Its settings name the vault as the credential source of that pool, so
/// the pool never holds a static password, and the admin port's `/metrics` shows the pool's
/// gauges without any code:
///
/// ```toml
/// [vault]
/// enabled = true
/// address = "${VAULT_ADDR}"
/// [vault.auth]
/// method = "app_role"
/// role_id = "www"
/// secret_id = "${VAULT_SECRET_ID}"
///
/// [apps.www.database.sql]
/// url = "postgresql://db.internal:5433/www"
/// [apps.www.database.sql.credentials]
/// source = "vault_dynamic"
/// mount = "database"
/// role = "www"
/// ```
///
/// Over that state the app adds a [readiness probe](Self::probe) for its mail relay and sets
/// its [runtime](Self::thread_stack_size) and its [log directives](Self::log_directives). Its
/// `Accounts` part keeps everything about sessions in one place: it reads the session from its
/// cookie, attaches the [session verifier](AppPart::verifier) for that cookie, adds a
/// [readiness probe](AppPart::probes) for the session table, [prepares](AppPart::prepare) that
/// table before the first request, runs a session sweeper as a
/// [background surface](AppPart::background) over the state, and adds what the sweeper swept to
/// [`/metrics`](AppPart::metrics). An app with no such part attaches its verifier with
/// [`App::verifier`](Self::verifier) instead; one verifier at most is attached either way.
/// Nothing here touches a live resource until the app serves, so the example builds the app
/// and answers its router; `main.rs` is the one line in the last comment.
///
/// ```
/// # extern crate fundamental_app;
/// # extern crate fundamental_auth;
/// # extern crate fundamental_encryption;
/// # extern crate fundamental_runtime;
/// # extern crate fundamental_secrets;
/// # extern crate fundamental_server;
/// # extern crate fundamental_sql;
/// # extern crate tokio;
/// # extern crate tracing;
/// use std::io;
/// use std::sync::Arc;
/// use std::sync::atomic::{AtomicU64, Ordering};
/// use std::time::Duration;
///
/// use fundamental_app::{App, AppPart, PrepareFuture, Served};
/// use fundamental_auth::{
///     AuthError, SessionDigest, SessionHandleKey, SessionRecord, SessionStore, SharedVerifier,
///     StoredSessionVerifier, UserId,
/// };
/// use fundamental_core::{AnyError, ProbeFuture, ReadinessProbe};
/// use fundamental_encryption::Keyring;
/// use fundamental_macros::Error;
/// use fundamental_runtime::{MetricsRenderer, SpawnedSurface, Surface};
/// use fundamental_secrets::KvPath;
/// use fundamental_server::{
///     CredentialSource, HttpContext, Route, Router, ServerConfig, ServerError,
/// };
/// use fundamental_sql::SqlPool;
/// use fundamental_sql::sqlx::{self, Row, query};
/// use tokio::net::TcpStream;
/// use tokio::time::interval;
/// use tracing::{Instrument, debug, debug_span, error, info, instrument, warn};
///
/// /// Why the site cannot start or be ready.
/// #[derive(Debug, Error)]
/// enum SiteError {
///     #[error(code = "SITE_001", message = "The vault is turned off", status = 500)]
///     VaultOff,
///     #[error(
///         code = "SITE_002",
///         message = "The mail relay does not answer",
///         status = 503,
///         retryable
///     )]
///     MailRelayDown(#[source] io::Error),
/// }
///
/// /// What every page is served over, awaited before the app serves.
/// #[derive(Clone)]
/// struct Site {
///     /// The default pool, its credential leased from the vault.
///     pool: SqlPool,
///     /// The keys session handles are digested under.
///     session_keys: Arc<Keyring<SessionHandleKey>>,
/// }
///
/// /// The site's state: the pool the app opened, and the session keys read from the vault.
/// #[instrument(skip_all, fields(pool = "default", session_keys = "secret/www/session-keys"))]
/// async fn build_site(served: Served) -> Result<Site, AnyError> {
///     // Opened by the app through the credential source the settings name.
///     let pool = served.pool("default")?;
///     let vault = served.vault().await?.ok_or(SiteError::VaultOff)?;
///     let keys = Keyring::from_vault(&vault, &KvPath::new("secret", "www/session-keys")?).await?;
///     Ok(Site { pool, session_keys: Arc::new(keys) })
/// }
///
/// /// The live sessions, one row per signed-in reader.
/// struct Sessions(SqlPool);
///
/// impl SessionStore for Sessions {
///     #[instrument(skip_all, fields(table = "sessions"))]
///     async fn find(&self, digest: &SessionDigest) -> Result<Option<SessionRecord>, AuthError> {
///         let pool = self.0.inner();
///         let row = query("SELECT subject, not_after FROM sessions WHERE digest = $1")
///             .bind(digest.as_bytes().as_slice())
///             .fetch_optional(&pool)
///             .await
///             .map_err(store_unavailable)?;
///         let Some(row) = row else { return Ok(None) };
///         let subject: String = row.try_get("subject").map_err(store_unavailable)?;
///         let not_after = row.try_get("not_after").map_err(store_unavailable)?;
///         Ok(Some(SessionRecord {
///             subject: UserId::new(subject),
///             device: None,
///             scopes: Vec::new(),
///             not_after,
///         }))
///     }
/// }
///
/// /// The session store's failure, logged with its whole chain where `AuthError` flattens it.
/// fn store_unavailable(source: sqlx::Error) -> AuthError {
///     error!(error = &source as &dyn std::error::Error, "the session table could not be read");
///     AuthError::SessionStoreUnavailable(source.to_string())
/// }
///
/// /// Ready while the mail relay accepts a connection.
/// struct MailRelay {
///     address: String,
/// }
///
/// impl ReadinessProbe for MailRelay {
///     fn name(&self) -> &'static str {
///         "mail-relay"
///     }
///
///     fn check(&self) -> ProbeFuture<'_> {
///         let span = debug_span!("mail_relay.check", address = %self.address);
///         Box::pin(
///             async move {
///                 TcpStream::connect(&self.address).await.map_err(SiteError::MailRelayDown)?;
///                 Ok(())
///             }
///             .instrument(span),
///         )
///     }
/// }
///
/// /// Ready while the session table can be read.
/// struct SessionTable(SqlPool);
///
/// impl ReadinessProbe for SessionTable {
///     fn name(&self) -> &'static str {
///         "session-table"
///     }
///
///     fn check(&self) -> ProbeFuture<'_> {
///         let span = debug_span!("session_table.check", table = "sessions");
///         Box::pin(
///             async move {
///                 self.0.fetch_optional("SELECT 1 FROM sessions LIMIT 1").await?;
///                 Ok(())
///             }
///             .instrument(span),
///         )
///     }
/// }
///
/// /// Reads the session from its cookie, verifies it, keeps the session table ready and swept.
/// #[derive(Default)]
/// struct Accounts {
///     swept: Arc<AtomicU64>,
/// }
///
/// impl AppPart<Site> for Accounts {
///     fn install(
///         &self,
///         _served: &Served,
///         router: Router<Site>,
///         server: ServerConfig,
///     ) -> Result<(Router<Site>, ServerConfig), AnyError> {
///         // A cookie session needs the verifier this part attaches below.
///         let cookie = CredentialSource::cookie("__Host-session");
///         Ok((router, server.with_credential_source(cookie)))
///     }
///
///     fn verifier(
///         &self,
///         _served: &Served,
///         site: &Site,
///     ) -> Result<Option<SharedVerifier>, AnyError> {
///         let sessions = Sessions(site.pool.clone());
///         let keys = Arc::clone(&site.session_keys);
///         Ok(Some(SharedVerifier::new(StoredSessionVerifier::new(sessions, keys))))
///     }
///
///     fn probes(&self, served: &Served) -> Result<Vec<Box<dyn ReadinessProbe>>, AnyError> {
///         Ok(vec![Box::new(SessionTable(served.pool("default")?))])
///     }
///
///     fn prepare<'a>(
///         &'a self,
///         served: &'a Served,
///         _router: Option<&'a Router<Site>>,
///     ) -> PrepareFuture<'a> {
///         let span = debug_span!("accounts.prepare", pool = "default", table = "sessions");
///         Box::pin(
///             async move {
///                 // The first sign-in must not be the one that finds the table missing.
///                 served.pool("default")?.fetch_optional("SELECT 1 FROM sessions LIMIT 1").await?;
///                 Ok(())
///             }
///             .instrument(span),
///         )
///     }
///
///     fn background(
///         &self,
///         _served: &Served,
///         site: &Site,
///     ) -> Result<Vec<Box<dyn Surface>>, AnyError> {
///         let pool = site.pool.clone();
///         let swept = Arc::clone(&self.swept);
///         let sweeper = SpawnedSurface::new("session-sweeper", async move {
///             let mut ticker = interval(Duration::from_secs(60));
///             loop {
///                 ticker.tick().await;
///                 let span = debug_span!("sessions.sweep", table = "sessions");
///                 let sweep = "DELETE FROM sessions WHERE not_after < extract(epoch FROM now())";
///                 match pool.execute(sweep).instrument(span.clone()).await {
///                     Ok(0) => span.in_scope(|| debug!("no expired sessions to sweep")),
///                     Ok(count) => {
///                         swept.fetch_add(count, Ordering::Relaxed);
///                         span.in_scope(|| info!(count, "expired sessions swept"));
///                     }
///                     Err(error) => span.in_scope(|| {
///                         let error = &error as &dyn std::error::Error;
///                         warn!(error, "expired sessions not swept; the next tick retries");
///                     }),
///                 }
///             }
///         });
///         Ok(vec![Box::new(sweeper)])
///     }
///
///     fn metrics(&self, _served: &Served) -> Result<Vec<MetricsRenderer>, AnyError> {
///         let swept = Arc::clone(&self.swept);
///         let rendered: MetricsRenderer = Arc::new(move || {
///             let count = swept.load(Ordering::Relaxed);
///             Ok(format!("# TYPE sessions_swept_total counter\nsessions_swept_total {count}\n"))
///         });
///         Ok(vec![rendered])
///     }
/// }
///
/// fn register_pages(router: Router<Site>) -> Result<Router<Site>, ServerError> {
///     router.route(Route::html("/", |_: HttpContext<Site>| async {
///         Ok("<h1>Welcome</h1>".to_owned())
///     }))
/// }
///
/// /// The app, as `main.rs` runs it and the tests answer it.
/// pub fn app() -> App<Site> {
///     // A real crate starts from `fundamental_app::app!()`, which names the app after it.
///     App::new("www")
///         .pages(register_pages)
///         .async_state(build_site)
///         .probe(|_: &Served| {
///             Ok::<_, AnyError>(MailRelay { address: "mail.internal:25".to_owned() })
///         })
///         .part(Accounts::default())
///         .thread_stack_size(8 * 1024 * 1024)
///         .log_directives(["sqlx=warn", "hyper=warn"])
/// }
///
/// assert_eq!(app().router()?.page_paths(), ["/"]);
/// // main.rs: fn main() -> std::process::ExitCode { www::app().run() }
/// # Ok::<(), AnyError>(())
/// ```
#[must_use]
pub struct App<S> {
    name: &'static str,
    version: &'static str,
    built: &'static str,
    catalog: Option<Build<Catalog>>,
    languages: Option<LocalePolicy>,
    appearance: Option<PreferencePolicy>,
    addresses: Option<Build<AddressSpace>>,
    pages: Option<Routes<S>>,
    api: Option<Routes<S>>,
    look: Option<Build<()>>,
    icons: &'static [SiteIcon],
    document: Document,
    font_sources: Vec<CspSource>,
    image_sources: Vec<CspSource>,
    indexing: Indexing,
    unlisted: Vec<&'static str>,
    state: Option<StateSource<S>>,
    admin: Option<Admin>,
    probes: Vec<Probe>,
    verifier: Option<Verify<S>>,
    parts: Vec<AddedPart<S>>,
    actions: Option<fn() -> Vec<ActionDescriptor>>,
    thread_stack_size: Option<usize>,
    log_directives: Vec<String>,
    #[cfg(feature = "socket")]
    socket: crate::socket::Socket,
    #[cfg(feature = "worker")]
    workers: crate::worker::Workers,
    #[cfg(feature = "sync")]
    sync: crate::sync::LiveSync,
}

impl<S> App<S>
where
    S: Clone + Send + Sync + 'static,
{
    /// The app `name`, as `[apps.<name>]` configures it, serving nothing yet.
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            version: "0.0.0",
            built: "dist",
            catalog: None,
            languages: None,
            appearance: None,
            addresses: None,
            pages: None,
            api: None,
            look: None,
            icons: &[],
            document: Document::new(),
            font_sources: Vec::new(),
            image_sources: Vec::new(),
            indexing: Indexing::Public,
            unlisted: Vec::new(),
            state: None,
            admin: None,
            probes: Vec::new(),
            verifier: None,
            parts: Vec::new(),
            actions: None,
            thread_stack_size: None,
            log_directives: Vec::new(),
            #[cfg(feature = "socket")]
            socket: crate::socket::Socket::default(),
            #[cfg(feature = "worker")]
            workers: crate::worker::Workers::default(),
            #[cfg(feature = "sync")]
            sync: crate::sync::LiveSync::default(),
        }
    }

    /// The app's version, as the dev tools name it.
    pub fn version(mut self, version: &'static str) -> Self {
        self.version = version;
        self
    }

    /// Where the build writes the bundle on a developer's machine.
    pub fn built(mut self, dir: &'static str) -> Self {
        self.built = dir;
        self
    }

    /// Every word the app shows, in every language, installed once when the app is served.
    pub fn catalog<E>(mut self, catalog: fn() -> Result<Catalog, E>) -> Self
    where
        E: Into<AnyError> + 'static,
    {
        self.catalog = Some(Box::new(move || catalog().map_err(Into::into)));
        self
    }

    /// The languages the app answers in and how a reader's is chosen.
    pub fn languages(mut self, policy: LocalePolicy) -> Self {
        self.languages = Some(policy);
        self
    }

    /// The reader's theme, written as `<html data-theme>` before the first paint.
    pub fn appearance(mut self, policy: PreferencePolicy) -> Self {
        self.appearance = Some(policy);
        self
    }

    /// Where each page lives in each language: the generated `address_space`.
    pub fn addresses<E>(mut self, addresses: fn() -> Result<AddressSpace, E>) -> Self
    where
        E: Into<AnyError> + 'static,
    {
        self.addresses = Some(Box::new(move || addresses().map_err(Into::into)));
        self
    }

    /// Adds the app's pages and actions.
    pub fn pages<F, E>(mut self, pages: F) -> Self
    where
        F: Fn(Router<S>) -> Result<Router<S>, E> + Send + Sync + 'static,
        E: Into<AnyError> + 'static,
    {
        self.pages = Some(Box::new(move |router| pages(router).map_err(Into::into)));
        self
    }

    /// Adds the app's HTTP API, served by its own listener at `[apps.<name>.api]`.
    pub fn api<F, E>(mut self, register: F) -> Self
    where
        F: Fn(Router<S>) -> Result<Router<S>, E> + Send + Sync + 'static,
        E: Into<AnyError> + 'static,
    {
        self.api = Some(Box::new(move |router| register(router).map_err(Into::into)));
        self
    }

    /// Adds the app's WebSocket server, served at `[apps.<name>.socket]`.
    #[cfg(feature = "socket")]
    pub fn socket<F>(mut self, register: F) -> Self
    where
        F: Fn(fundamental_ws::WsRouter) -> fundamental_ws::WsRouter + Send + Sync + 'static,
    {
        self.socket.routes(Box::new(register));
        self
    }

    /// Tunes the WebSocket server's settings beyond the address the manifest gives.
    #[cfg(feature = "socket")]
    pub fn socket_config<F>(mut self, tune: F) -> Self
    where
        F: Fn(fundamental_ws::WsConfig) -> fundamental_ws::WsConfig + Send + Sync + 'static,
    {
        self.socket.tune(Box::new(tune));
        self
    }

    /// Adds the app's worker; it connects to NATS when it starts, never when built or checked.
    #[cfg(feature = "worker")]
    pub fn worker<F>(mut self, register: F) -> Self
    where
        F: for<'a> Fn(&'a fundamental_nats::WorkerContext) -> fundamental_nats::WorkersFuture<'a>
            + Send
            + Sync
            + 'static,
    {
        self.workers.register(std::sync::Arc::new(register));
        self
    }

    /// Gives every one of the worker's handlers the value `provide` builds when the worker starts.
    #[cfg(feature = "worker")]
    pub fn provide_to_workers<T, F, Fut, E>(mut self, provide: F) -> Self
    where
        T: Send + Sync + 'static,
        F: Fn(&Served) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<T, E>> + Send + 'static,
        E: Into<AnyError> + 'static,
    {
        self.workers.provide(provide);
        self
    }

    /// The messages the app's worker handles, as the dev tools describe them.
    #[cfg(feature = "worker")]
    pub fn messages(mut self, describe: fn() -> Vec<fundamental_nats::MessageDescriptor>) -> Self {
        self.workers.messages(describe);
        self
    }

    /// Adds the app's live slice-sync server at `[apps.<name>.sync]`.
    #[cfg(feature = "sync")]
    pub fn sync(
        mut self,
        register: fn(
            fundamental_sync_server::SliceRegistry,
        ) -> fundamental_sync_server::SliceRegistry,
    ) -> Self {
        self.sync.slices(register);
        self
    }

    /// The store the sync server reads and writes its slices in, when the app declares more than one.
    #[cfg(feature = "sync")]
    pub fn sync_store(mut self, store: crate::SyncStore) -> Self {
        self.sync.store(store);
        self
    }

    /// The projections the sync server keeps fresh.
    #[cfg(feature = "sync")]
    pub fn projections(
        mut self,
        register: fn(
            fundamental_sync_server::ProjectionRegistry,
        ) -> fundamental_sync_server::ProjectionRegistry,
    ) -> Self {
        self.sync.projections(register);
        self
    }

    /// Installs the app's look, run each time the router is built, before any page is registered.
    pub fn look<E>(mut self, look: fn() -> Result<(), E>) -> Self
    where
        E: Into<AnyError> + 'static,
    {
        self.look = Some(Box::new(move || look().map_err(Into::into)));
        self
    }

    /// The app's icons, each served at its path and linked from every page's head.
    pub fn icons(mut self, icons: &'static [SiteIcon]) -> Self {
        self.icons = icons;
        self
    }

    /// The shell every page wears: its style links and its share card.
    pub fn document(mut self, document: Document) -> Self {
        self.document = document;
        self
    }

    /// Lets every page load fonts from `source` as well as from the app itself.
    pub fn font_source(mut self, source: CspSource) -> Self {
        self.font_sources.push(source);
        self
    }

    /// Lets every page load images from `source` as well as from the app itself.
    pub fn image_source(mut self, source: CspSource) -> Self {
        self.image_sources.push(source);
        self
    }

    /// Whether a search engine may index the app at all.
    pub fn indexing(mut self, indexing: Indexing) -> Self {
        self.indexing = indexing;
        self
    }

    /// Keeps the pages at and below `prefix` out of search, answered with `X-Robots-Tag: noindex`.
    pub fn unlisted(mut self, prefix: &'static str) -> Self {
        self.unlisted.push(prefix);
        self
    }

    /// The state every page is served over, built from what the app is [served with](Served).
    ///
    /// It is built in the same place in the start as an [`async_state`](Self::async_state):
    /// once the app's pages are registered, and before the router the web listener serves is
    /// built, the admin surface is declared and any listener opens. It replaces an
    /// [`async_state`](Self::async_state) given before it. A [`check`](Self::check) builds it
    /// too.
    pub fn state<F>(mut self, state: F) -> Self
    where
        F: Fn(&Served) -> Result<S, AnyError> + Send + Sync + 'static,
    {
        self.state = Some(StateSource::Ready(Box::new(state)));
        self
    }

    /// The state every page is served over, awaited from what the app is [served with](Served).
    ///
    /// It runs once per serve, after the telemetry, the catalog, the SQL connections and the
    /// registration of the app's pages (which [`Served`] lists), and before the router the web
    /// listener serves is built from those pages (the shell, the address registry, the language
    /// and unlisted middleware, the bundle, the dev tools and each part's
    /// [`install`](crate::AppPart::install)), before the admin surface is declared and before
    /// any listener opens, so it may await a vault, a database or a message bus. A failure
    /// stops the start with [`AppError::StateFailed`], its cause kept, and the app's
    /// `the app's state is built` event says how long a success took.
    ///
    /// A [`check`](Self::check) never runs it, since it does I/O: it still builds every router
    /// and listener setting the app would serve with, and leaves only the listeners serving
    /// over the state out. It replaces a [`state`](Self::state) given before it.
    ///
    /// ```
    /// # extern crate fundamental_app;
    /// # extern crate fundamental_server;
    /// use fundamental_app::{App, Served};
    /// use fundamental_core::AnyError;
    /// use fundamental_server::{HttpContext, Route, Router, ServerError};
    ///
    /// #[derive(Clone)]
    /// struct Site {
    ///     name: String,
    /// }
    ///
    /// async fn build_state(served: Served) -> Result<Site, AnyError> {
    ///     // Await what the pages need here: a vault, a database, a message bus.
    ///     Ok(Site { name: served.settings().name().to_owned() })
    /// }
    ///
    /// fn register_pages(router: Router<Site>) -> Result<Router<Site>, ServerError> {
    ///     router.route(Route::html("/", |ctx: HttpContext<Site>| async move {
    ///         Ok(format!("<h1>{}</h1>", ctx.state().name))
    ///     }))
    /// }
    ///
    /// let app = App::new("www").pages(register_pages).async_state(build_state);
    /// assert_eq!(app.router()?.page_paths(), ["/"]);
    /// # Ok::<(), AnyError>(())
    /// ```
    pub fn async_state<F, Fut, E>(mut self, state: F) -> Self
    where
        F: Fn(Served) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<S, E>> + Send + 'static,
        E: Into<AnyError> + 'static,
    {
        self.state = Some(StateSource::Awaited(Box::new(move |served| {
            let built = state(served);
            Box::pin(async move { built.await.map_err(Into::into) })
        })));
        self
    }

    /// What the admin listener publishes about the process, built from the app's configuration.
    pub fn admin<F, D, E>(mut self, declaration: F) -> Self
    where
        F: Fn(&AppSettings) -> Result<D, E> + Send + Sync + 'static,
        D: ServiceDeclaration,
        E: Into<AnyError> + 'static,
    {
        self.admin = Some(Box::new(move |settings| {
            declaration(settings)
                .map(|declared| Declared::new(Box::new(declared)))
                .map_err(Into::into)
        }));
        self
    }

    /// Adds a readiness probe to the admin port, built from what the app is [served with](Served).
    ///
    /// The probe is built once per serve or check, only when the app runs its admin listener,
    /// beside the default pool's `sql` probe and every probe a part adds. `/ready` checks each
    /// one and answers not-ready while any fails, naming every failing probe in its answer and
    /// in a `readiness probe failed` warning. Two probes may not share a name: the start is
    /// refused with [`AdminError::ProbeNamedTwice`](fundamental_runtime::AdminError::ProbeNamedTwice)
    /// (`ADMIN_004`).
    ///
    /// ```
    /// # extern crate fundamental_app;
    /// use fundamental_app::{App, Served};
    /// use fundamental_core::{AnyError, ProbeFuture, ReadinessProbe};
    ///
    /// /// Ready once the parcel carrier answers.
    /// struct Carrier;
    ///
    /// impl ReadinessProbe for Carrier {
    ///     fn name(&self) -> &'static str {
    ///         "carrier"
    ///     }
    ///
    ///     fn check(&self) -> ProbeFuture<'_> {
    ///         Box::pin(async { Ok(()) })
    ///     }
    /// }
    ///
    /// let app: App<()> = App::new("www").probe(|_: &Served| Ok::<_, AnyError>(Carrier));
    /// # let _ = app;
    /// ```
    pub fn probe<F, P, E>(mut self, probe: F) -> Self
    where
        F: Fn(&Served) -> Result<P, E> + Send + Sync + 'static,
        P: ReadinessProbe,
        E: Into<AnyError> + 'static,
    {
        self.probes.push(Box::new(move |served| {
            probe(served)
                .map(|probe| Box::new(probe) as Box<dyn ReadinessProbe>)
                .map_err(Into::into)
        }));
        self
    }

    /// Attaches the session verifier the web listener verifies a reader's session with.
    ///
    /// The verifier is built once per serve, from what the app is [served with](Served) and
    /// its state, once the state is built and before any listener opens; a
    /// [`check`](Self::check) builds it only when it builds the state, which it never does for
    /// an [`async_state`](Self::async_state). A verifier that cannot be built refuses the start
    /// with [`AppError::VerifierUnbuilt`], its cause kept. A web listener that reads its session from a cookie (a cookie
    /// [`CredentialSource`](fundamental_server::CredentialSource) a part sets) needs one: with
    /// none, the start is refused with [`AppError::SessionUnverified`]. One verifier at most
    /// may be attached across this and every part's [`AppPart::verifier`]; more is refused with
    /// [`AppError::VerifierGivenTwice`], naming who attached each, since which one verifies a
    /// session would otherwise depend on the order the parts were added in. Like every other
    /// builder step, calling this twice keeps the second: the app still attaches one.
    ///
    /// ```
    /// # extern crate fundamental_app;
    /// # extern crate fundamental_auth;
    /// use fundamental_app::{App, Served};
    /// use fundamental_auth::{AuthError, AuthenticatedPrincipal, InvalidToken, PrincipalVerifier};
    /// use fundamental_core::AnyError;
    /// use fundamental_core::secrets::SecretString;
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
    /// let app: App<()> = App::new("www")
    ///     .state(|_| Ok(()))
    ///     .verifier(|_: &Served, _: &()| Ok::<_, AnyError>(Nobody));
    /// # let _ = app;
    /// ```
    pub fn verifier<F, V, E>(mut self, verifier: F) -> Self
    where
        F: Fn(&Served, &S) -> Result<V, E> + Send + Sync + 'static,
        V: PrincipalVerifier + Send + Sync + 'static,
        E: Into<AnyError> + 'static,
    {
        self.verifier = Some(Box::new(move |served, state| {
            verifier(served, state)
                .map(SharedVerifier::new)
                .map_err(Into::into)
        }));
        self
    }

    /// Adds `part`, installed after the app's own pages in the order parts are added.
    pub fn part<P: AppPart<S>>(mut self, part: P) -> Self {
        self.parts
            .push(AddedPart::new(type_name::<P>(), Box::new(part)));
        self
    }

    /// The app's actions, as the dev tools describe them: the generated `describe_actions`.
    pub fn actions(mut self, actions: fn() -> Vec<ActionDescriptor>) -> Self {
        self.actions = Some(actions);
        self
    }

    /// The stack, in bytes, each worker thread of the runtime [`run`](Self::run) builds gets.
    ///
    /// Without it the worker threads get the async runtime's default stack (2 MiB), as before.
    /// A larger one keeps a deep render tree from overflowing a worker. The setting reaches
    /// only the runtime [`run`](Self::run) builds: a caller that runs [`serve`](Self::serve)
    /// or [`serve_until`](Self::serve_until) on its own runtime sets the stack on that runtime.
    /// Once the telemetry is installed, the `the app's runtime settings` event logs the size
    /// and, as `thread_stack_applied`, whether it reached the runtime the app is served on.
    /// Like every other builder step, calling this twice keeps the second.
    ///
    /// ```
    /// # extern crate fundamental_app;
    /// use fundamental_app::App;
    ///
    /// let app: App<()> = App::new("www").thread_stack_size(8 * 1024 * 1024);
    /// # let _ = app;
    /// ```
    pub fn thread_stack_size(mut self, bytes: usize) -> Self {
        self.thread_stack_size = Some(bytes);
        self
    }

    /// Adds log filter directives the telemetry [`serve`](Self::serve) boots with.
    ///
    /// Each is a [`tracing` filter directive](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html#directives),
    /// such as `sqlx=warn`. They apply after the settings' `[observability] log_level` and
    /// after `RUST_LOG`, so production logs at the level the app chose whatever the
    /// environment says; the framework's lifecycle events still log at `info`. Each call adds
    /// to the directives given before it, and a later directive for the same target wins.
    /// Without any, the telemetry boots as before. A directive that does not parse refuses
    /// the start with the telemetry's `OBS_001`, naming it.
    ///
    /// [`serve_until`](Self::serve_until) serves under telemetry the caller installed, so the
    /// directives do not reach it; a [`check`](Self::check) keeps the release check's own
    /// logging.
    ///
    /// ```
    /// # extern crate fundamental_app;
    /// use fundamental_app::App;
    ///
    /// let app: App<()> = App::new("www").log_directives(["sqlx=warn", "hyper=warn"]);
    /// # let _ = app;
    /// ```
    pub fn log_directives<I, D>(mut self, directives: I) -> Self
    where
        I: IntoIterator<Item = D>,
        D: AsRef<str>,
    {
        self.log_directives.extend(
            directives
                .into_iter()
                .map(|directive| directive.as_ref().to_owned()),
        );
        self
    }

    /// The app's name: its key in `[apps.<name>]`.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// The router the app serves, short of what its parts add.
    ///
    /// # Errors
    /// The look, the address space or a page refused, an icon's path already served, or a
    /// language policy that reads no cookie ([`AppError::ChoiceUnremembered`]).
    pub fn router(&self) -> Result<Router<S>, AnyError> {
        self.build_router(false)
    }

    /// The router the API listener serves; empty when the app declares no [`api`](Self::api).
    ///
    /// # Errors
    /// A route the API's registration refused.
    pub fn api_router(&self) -> Result<Router<S>, AnyError> {
        match &self.api {
            Some(api) => api(Router::new()),
            None => Ok(Router::new()),
        }
    }

    /// The app's own pages a search engine may list, at their canonical paths.
    ///
    /// # Errors
    /// As [`router`](Self::router).
    pub fn listed_pages(&self) -> Result<Vec<String>, AnyError> {
        Ok(self.listed(&self.router()?))
    }

    /// The web listener's settings, listening at `listen`.
    ///
    /// # Errors
    /// The hydration script's recorded hash is malformed.
    pub fn server_config(&self, listen: Listen) -> Result<ServerConfig, AnyError> {
        let headers = self.font_sources.iter().cloned().fold(
            SecurityHeaders::web()
                .with_script_hash(hydration_script_csp_hash()?)
                .with_indexing(self.indexing),
            SecurityHeaders::with_font_source,
        );
        let headers = self
            .image_sources
            .iter()
            .cloned()
            .fold(headers, SecurityHeaders::with_image_source);
        let mut config = ServerConfig::listening(listen)
            .with_allow_dev_tools_cors(cfg!(feature = "introspect"))
            .with_security_headers(headers);
        if let Some(policy) = &self.languages {
            config = config.with_locale_policy(policy.clone());
        }
        if let Some(policy) = &self.appearance {
            config = config.with_preference_policy(policy.clone());
        }
        Ok(config)
    }

    /// Whether the app starts as `settings` configure it, short of listening; starts nothing.
    ///
    /// The session verifiers are built over the state, so a check makes sure of them only when
    /// it builds the state. For an [`async_state`](Self::async_state), which a check never
    /// builds, a web listener that reads its session from a cookie with no verifier attached
    /// is not refused here: a part's [`AppPart::verifier`] can only say whether it attaches
    /// one once it has the state. [`serve`](Self::serve) refuses it with
    /// [`AppError::SessionUnverified`], once the state is built and before any listener opens.
    ///
    /// # Errors
    /// Whatever the app would refuse at start-up.
    #[instrument(skip_all, fields(app = self.name, environment = %settings.environment()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's own expansion; the body is six steps"
    )]
    pub fn check(&self, settings: &AppSettings) -> Result<(), AnyError> {
        declared(settings)?;
        self.runs_every_named(settings)?;
        self.build_catalog()?;
        let registered = self.register(
            settings,
            Pools::unconnected(settings)?,
            CredentialSource::new(&settings.config().secrets),
        )?;
        let state = match self.state_source_for(settings)? {
            Some(source) => source.checked(&registered.served)?,
            None => None,
        };
        let routed = self.routed(settings, registered, None, true)?;
        drop(self.assemble(settings, routed, state)?);
        self.parts
            .iter()
            .try_for_each(|added| added.check(settings))?;
        info!(surfaces = ?self.surfaces(settings), "the app starts as configured");
        Ok(())
    }

    /// The app's catalog, built; `None` when it declares none.
    fn build_catalog(&self) -> Result<Option<Catalog>, AnyError> {
        self.catalog.as_ref().map(|catalog| catalog()).transpose()
    }

    /// Serves the app until the process is told to stop.
    ///
    /// It boots the telemetry the app's settings configure, with the app's
    /// [`log_directives`](Self::log_directives); to serve under telemetry the caller installed,
    /// use [`serve_until`](Self::serve_until). It runs on whichever runtime awaits it:
    /// [`run`](Self::run) builds one, and a host that owns its runtime may await it there.
    ///
    /// Each SQL pool the settings declare opens through the credential source it names: a pool
    /// whose `[database.sql.credentials]` names `vault_dynamic` connects on a credential leased
    /// from the `[vault]` the settings configure, renewed and rotated while the app serves; the
    /// vault is logged in to only when a pool leases from it. Every pool's metrics are
    /// registered in the process's metrics registry, so the admin port's `/metrics` shows
    /// `fundamental_sql_pool_connections`, `fundamental_sql_pool_connections_max` and
    /// `fundamental_sql_pool_waiters` by `instance`, and the `fundamental_sql_*` counters and
    /// histograms the pools' queries, transactions and acquires record.
    ///
    /// With the `typeql` feature the TypeDB pools open the same way, after the SQL ones:
    /// `[database.typeql]` and each `[database.typeql.<domain>]` is connected and its database
    /// asked for before the state is built, a pool whose `credentials` name `vault_dynamic`
    /// runs on a credential leased from the same vault session and is moved onto each new one
    /// while the app serves, `/metrics` shows the `fundamental_typeql_*` counters and
    /// histograms, and the default pool is the readiness probe `typeql`.
    /// `Served::typeql_connections` hands the pools to the state. An app that declares no
    /// `[database.typeql]` opens none. Whether or not it opens one, the serve first makes
    /// aws-lc-rs the TLS provider of the process, unless the process has one: TypeDB's driver
    /// compiles a second provider into rustls, which then picks neither for a library that
    /// names none.
    ///
    /// Once the state is built and the web listener's router with every part's
    /// [`install`](AppPart::install), each part's [`prepare`](AppPart::prepare) is awaited in
    /// the order the parts were added, and only then are the listeners opened. Each part's
    /// [`background`](AppPart::background) surfaces are built over the state then, and start
    /// and stop with the app's other surfaces.
    ///
    /// # Errors
    /// The configuration, the telemetry, the catalog, a database or anything
    /// [`check`](Self::check) refuses; a credential source the pools lease from that cannot be
    /// reached or refuses the app ([`AppError::CredentialSourceUnreachable`]); a state that
    /// cannot be built ([`AppError::StateFailed`]); a session verifier that cannot be built
    /// ([`AppError::VerifierUnbuilt`]), given twice ([`AppError::VerifierGivenTwice`]) or missing for a web listener that reads
    /// its session from a cookie ([`AppError::SessionUnverified`]); a part that cannot be
    /// prepared ([`AppError::PreparationFailed`]); a part's background surfaces that cannot be
    /// built ([`AppError::BackgroundUnbuilt`]); a surface that fails to start or fails while
    /// running.
    pub async fn serve(self) -> Result<(), AnyError> {
        self.boot_and_serve(ServedOn::CallersRuntime).await
    }

    /// [`serve`](Self::serve) on the runtime `served_on` names.
    async fn boot_and_serve(self, served_on: ServedOn) -> Result<(), AnyError> {
        let (settings, booted) = ObservabilityBuilder::boot(self.name)?;
        let (telemetry, drain) = self.telemetry(booted);
        let _telemetry = telemetry.init()?;
        self.log_runtime_settings(served_on);
        // Served while the telemetry a failure reaches the collector through is still installed.
        self.serve_logged(&settings, drain, None).await
    }

    /// The telemetry [`serve`](Self::serve) installs: `booted` from the app's settings, with
    /// the app's log directives and, when the app serves them, the dev tools' drain.
    fn telemetry(&self, booted: ObservabilityBuilder) -> (ObservabilityBuilder, Drain) {
        let telemetry = booted.with_directives(&self.log_directives);
        #[cfg(feature = "introspect")]
        {
            let drain = fundamental_introspect::Drain::new();
            (telemetry.with_layer(drain.clone()), Some(drain))
        }
        #[cfg(not(feature = "introspect"))]
        (telemetry, None)
    }

    /// Logs the runtime settings the app was given, once its telemetry is installed, and
    /// whether the thread stack size reached the runtime it is served on; nothing when it was
    /// given neither.
    fn log_runtime_settings(&self, served_on: ServedOn) {
        if self.thread_stack_size.is_none() && self.log_directives.is_empty() {
            return;
        }
        info!(
            app = self.name,
            thread_stack_size = self.thread_stack_size,
            thread_stack_applied = served_on.applies(self.thread_stack_size),
            runtime = %served_on,
            log_directives = ?self.log_directives,
            "the app's runtime settings"
        );
    }

    /// Serves the app as `settings` configure it until `shutdown` completes, under the
    /// telemetry the caller installed.
    ///
    /// It is [`serve`](Self::serve) for a host that owns its runtime and its telemetry: an
    /// unusual host, or a test driving the app from outside on loopback. Since the caller owns
    /// the telemetry, the dev tools' drain of the app's logs and traces is never mounted under
    /// it.
    ///
    /// # Errors
    /// As [`serve`](Self::serve), short of booting the telemetry.
    pub async fn serve_until<F>(self, settings: &AppSettings, shutdown: F) -> Result<(), AnyError>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let shutdown: Shutdown = Box::pin(async move {
            shutdown.await;
            Ok(())
        });
        self.serve_logged(settings, None, Some(shutdown)).await
    }

    /// Serves the app, logging once why it stopped when it fails.
    ///
    /// The one span every serve runs in, so the state build, the SQL connections and the
    /// runtime's events nest under it.
    #[instrument(
        name = "serve",
        skip_all,
        fields(app = self.name, environment = %settings.environment())
    )]
    async fn serve_logged(
        &self,
        settings: &AppSettings,
        drain: Drain,
        shutdown: Option<Shutdown>,
    ) -> Result<(), AnyError> {
        let outcome = self.serve_with(settings, drain, shutdown).await;
        if let Err(failure) = &outcome {
            stopped(self.name, failure);
        }
        outcome
    }

    /// Serves the app as `settings` configure it, its telemetry installed, until `shutdown`
    /// completes or, when `None`, the process is told to stop.
    async fn serve_with(
        &self,
        settings: &AppSettings,
        drain: Drain,
        shutdown: Option<Shutdown>,
    ) -> Result<(), AnyError> {
        // The pools' leases are held until the serve ends.
        let (routed, state, _leases) = self.start(settings, drain, true).await?;
        let mut runtime = self.assemble(settings, routed, state)?;
        if let Some(shutdown) = shutdown {
            runtime = runtime.with_shutdown_signal(shutdown);
        }
        info!(
            app = settings.name(),
            environment = %settings.environment(),
            surfaces = ?self.surfaces(settings),
            "serving the app"
        );
        runtime.run().await.map_err(refused_login)?;
        Ok(())
    }

    /// Starts the app as `settings` configure it, short of opening a listener: its catalog
    /// installed, its pools open, its state built, the web listener's router built with every
    /// part's install and every part prepared.
    ///
    /// The pools come back beside what the app is routed with and its state: a pool's lease is
    /// renewed and rotated only while a handle on its registry lives, and a state may keep no
    /// more than one pool out of it. `live` is whether the router is built to be served: one
    /// built for a static export reads its bundle into memory and reloads nothing, whatever
    /// the environment.
    async fn start(
        &self,
        settings: &AppSettings,
        drain: Drain,
        live: bool,
    ) -> Result<(Routed<S>, Option<S>, Pools), AnyError> {
        // Before anything speaks TLS: with TypeDB linked rustls has two providers compiled in,
        // and picks neither for a library that names none.
        #[cfg(feature = "typeql")]
        fundamental_typeql::install_tls_provider();
        declared(settings)?;
        self.runs_every_named(settings)?;
        if let Some(catalog) = self.build_catalog()? {
            fundamental_i18n::install_catalog(catalog);
        }
        // The one vault session of this serve: logged in to by the first surface that needs it.
        let vault = CredentialSource::new(&settings.config().secrets);
        let pools = Pools::open(settings, &vault).await?;
        let leases = pools.clone();
        let registered = self.register(settings, pools, vault)?;
        // Built before the web router is built from the registered pages and the runtime
        // assembled, so no listener opens until the state exists.
        let state = match self.state_source_for(settings)? {
            Some(source) => Some(source.build(&registered.served).await?),
            None => None,
        };
        let routed = self.routed(settings, registered, drain, live)?;
        // Every part is prepared over the built router before the runtime is assembled, so no
        // listener opens until each is.
        self.prepare_parts(&routed).await?;
        Ok((routed, state, leases))
    }

    /// Writes the app as a static site: every page it serves as `<address>/index.html` in
    /// `export`'s folder, at its address in every language the app's
    /// [`addresses`](Self::addresses) serve, with its not-found page as `404.html` and its
    /// bundle, stylesheets, assets and documents beside them, for any static host to serve.
    ///
    /// The app starts as it does to [`serve`](Self::serve), under the telemetry its settings
    /// configure, short of opening a listener: its pools are opened, its state is built and
    /// every part is prepared, and each page is then rendered through the router the web
    /// listener would serve. `fun export` runs it through the app's binary
    /// ([`run`](Self::run) with `export [folder]`).
    ///
    /// # Errors
    /// As [`serve`](Self::serve) up to the listeners; [`AppError::NothingToExport`] when the
    /// app runs no web surface; and whatever [`StaticExport::write`] refuses.
    pub async fn export(self, export: &StaticExport) -> Result<StaticExportReport, AnyError> {
        let (settings, booted) = ObservabilityBuilder::boot(self.name)?;
        let (telemetry, _drain) = self.telemetry(booted);
        let _telemetry = telemetry.init()?;
        self.export_as(&settings, export).await
    }

    /// [`export`](Self::export) as `settings` configure the app, under the telemetry the
    /// caller installed.
    ///
    /// # Errors
    /// As [`export`](Self::export), short of booting the telemetry.
    #[instrument(
        name = "export",
        skip_all,
        fields(app = self.name, environment = %settings.environment(), out = %export.out_dir().display())
    )]
    pub async fn export_as(
        &self,
        settings: &AppSettings,
        export: &StaticExport,
    ) -> Result<StaticExportReport, AnyError> {
        let outcome = self.export_with(settings, export).await;
        if let Err(failure) = &outcome {
            error!(
                app = self.name,
                error_code = failure.get().error_code(),
                error = ?failure,
                "the app was not exported"
            );
        }
        outcome
    }

    async fn export_with(
        &self,
        settings: &AppSettings,
        export: &StaticExport,
    ) -> Result<StaticExportReport, AnyError> {
        // The pools' leases are held until every page is rendered.
        let (routed, state, _leases) = self.start(settings, None, false).await?;
        let (Some(web), Some(state)) = (routed.web, state) else {
            return Err(AppError::NothingToExport.into());
        };
        Ok(export.write(&web.router, &state).await?)
    }

    /// Runs the binary: `check-config [manifest]` checks a release,
    /// `export [folder] [--base <path>]` writes the app as a static site
    /// ([`export`](Self::export)) into `folder`, or `out`, to be served under `path`, and
    /// anything else serves the app.
    ///
    /// It builds the async runtime the app runs on, its worker threads given the
    /// [`thread_stack_size`](Self::thread_stack_size) when one is set, and serves the app on it
    /// with [`serve`](Self::serve).
    pub fn run(self) -> ExitCode {
        let launch = Launch::from_args(std::env::args_os().skip(1));
        let name = self.name;
        let mut builder = Builder::new_multi_thread();
        builder.enable_all();
        if let Some(bytes) = self.thread_stack_size {
            builder.thread_stack_size(bytes);
        }
        let outcome = match builder.build() {
            Ok(runtime) => runtime.block_on(self.launch(launch)),
            Err(problem) => {
                eprintln!("{name}: the async runtime could not start: {problem}");
                return ExitCode::FAILURE;
            }
        };
        match outcome {
            Ok(()) => ExitCode::SUCCESS,
            Err(failure) => {
                let code = failure.get().error_code();
                // Also where no subscriber could be installed: a configuration that did not load.
                eprintln!("{name}: {code}: {failure}");
                ExitCode::from(failure_status(failure.get().exit_code()))
            }
        }
    }

    async fn launch(self, launch: Launch) -> Result<(), AnyError> {
        match launch {
            Launch::Serve => self.boot_and_serve(ServedOn::RunsOwnRuntime).await,
            Launch::Export { out, base } => {
                let export =
                    StaticExport::to(out).base_path(base.as_deref().unwrap_or_default())?;
                self.export(&export).await.map(drop)
            }
            Launch::CheckConfig(manifest) => {
                // The release check keeps its bootstrap subscriber for the whole process.
                let outcome = check_release(self.name, manifest)
                    .map_err(AnyError::from)
                    .and_then(|settings| self.check(&settings));
                if let Err(failure) = &outcome {
                    stopped(self.name, failure);
                }
                outcome
            }
        }
    }

    /// The router, the language cookie sent over plain `http` when `development`.
    fn build_router(&self, development: bool) -> Result<Router<S>, AnyError> {
        self.router_over(self.registered_pages()?, development)
    }

    /// The app's pages registered on an empty router, its look installed before them.
    ///
    /// Only what the app's [`pages`](Self::pages) registration adds: the router is built over
    /// them in [`router_over`](Self::router_over).
    #[instrument(skip_all, fields(app = self.name))]
    fn registered_pages(&self) -> Result<Router<S>, AnyError> {
        if let Some(look) = &self.look {
            look()?;
        }
        let router = Router::<S>::new();
        match &self.pages {
            Some(pages) => pages(router),
            None => Ok(router),
        }
    }

    /// The router built over the app's registered `pages`: its shell, its address registry and
    /// its language and unlisted middleware, the language cookie sent over plain `http` when
    /// `development`.
    #[instrument(skip_all, fields(app = self.name, development = development))]
    fn router_over(&self, pages: Router<S>, development: bool) -> Result<Router<S>, AnyError> {
        let mut router = self.shell().install(pages)?;
        if let Some(addresses) = &self.addresses {
            router = router.with_addresses(Arc::new(addresses()?));
        }
        if let Some(policy) = &self.languages {
            let choice = LocaleChoice::of(policy, development)
                .ok_or(AppError::ChoiceUnremembered)?
                .with_arrivals();
            router = router.middleware(choice);
        }
        if !self.unlisted.is_empty() {
            router = router.middleware(Unlisted::new(self.unlisted.clone()));
        }
        Ok(router)
    }

    fn shell(&self) -> Document {
        let mut shell = self.document.clone().icons(self.icons);
        if let Some(policy) = &self.appearance {
            shell = shell.theme(policy.name());
        }
        if let Some(policy) = &self.languages {
            shell = shell.locales(
                policy
                    .supported()
                    .iter()
                    .map(|locale| policy.regional(locale))
                    .collect(),
            );
        }
        if !shell.has_bundle() {
            shell = shell.bundle(format!("/_fundamental/{}.js", self.name.replace('-', "_")));
        }
        shell
    }

    /// The pages `router` serves that a search engine may list.
    fn listed(&self, router: &Router<S>) -> Vec<String> {
        if self.indexing == Indexing::Private {
            return Vec::new();
        }
        let unlisted = Unlisted::new(self.unlisted.clone());
        router
            .page_paths()
            .into_iter()
            .filter(|path| !unlisted.covers(path))
            .map(str::to_owned)
            .collect()
    }

    /// The surfaces this process runs as `settings` configure it, by name.
    #[must_use]
    pub fn surfaces(&self, settings: &AppSettings) -> Vec<&'static str> {
        SURFACES
            .into_iter()
            .filter(|surface| self.runs(settings, surface))
            .collect()
    }

    /// Refuses a surface this process was told to run that the app does not run.
    fn runs_every_named(&self, settings: &AppSettings) -> Result<(), AppError> {
        let named = settings.named_surfaces().unwrap_or_default();
        match named.iter().find(|surface| !self.runs(settings, surface)) {
            Some(surface) => Err(AppError::SurfaceNotRun {
                app: settings.name().to_owned(),
                surface: surface.clone(),
            }),
            None => Ok(()),
        }
    }

    fn runs(&self, settings: &AppSettings, surface: &str) -> bool {
        let declared = match surface {
            ADMIN => settings.declares_surface(ADMIN),
            WEB => self.pages.is_some(),
            API => self.api.is_some(),
            #[cfg(feature = "socket")]
            crate::socket::SOCKET => self.socket.declared(),
            #[cfg(feature = "worker")]
            crate::worker::WORKER => self.workers.declared(),
            #[cfg(feature = "sync")]
            crate::sync::SYNC => self.sync.declared(),
            _ => false,
        };
        declared && settings.surface_enabled(surface)
    }

    /// The app's pages registered, when it runs a web listener, and what it is served with over
    /// `pools`, its listed pages read from those pages, and every pool's metrics and the
    /// app's own registered in the process's metrics registry.
    ///
    /// No router is built here: the router the web listener serves is built over these pages
    /// in [`routed`](Self::routed), after the state is built.
    fn register(
        &self,
        settings: &AppSettings,
        pools: Pools,
        vault: CredentialSource,
    ) -> Result<Registered<S>, AnyError> {
        let pages = if self.runs(settings, WEB) {
            Some(self.registered_pages()?)
        } else {
            None
        };
        let listed = pages
            .as_ref()
            .map(|pages| self.listed(pages))
            .unwrap_or_default();
        let metrics = Registry::new();
        let pools = pools.observed(&metrics)?;
        let served = Served::with_metrics(settings.clone(), pools, listed, metrics, vault);
        register_app_info(served.metrics(), self.name, self.version)?;
        Ok(Registered { pages, served })
    }

    /// How the app builds its state, when a surface it runs as `settings` configure it serves
    /// over that state; `None` when none does.
    ///
    /// When the app declares a state and has parts but runs neither the web nor the API
    /// listener, the state is not built, so no part's
    /// [`background`](AppPart::background) surfaces run; that is warned of, naming the parts.
    ///
    /// # Errors
    /// [`AppError::Stateless`] when a surface serves over a state the app declares none of.
    fn state_source_for(
        &self,
        settings: &AppSettings,
    ) -> Result<Option<&StateSource<S>>, AppError> {
        if self.runs(settings, WEB) || self.runs(settings, API) {
            return self.state.as_ref().map(Some).ok_or(AppError::Stateless);
        }
        if self.state.is_some() && !self.parts.is_empty() {
            let parts: Vec<&'static str> = self.parts.iter().map(|added| added.name).collect();
            warn!(
                ?parts,
                "no web or API listener runs, so the state is not built and no part's background surfaces run"
            );
        }
        Ok(None)
    }

    /// What the app `registered`, its pages built into the router the web listener serves,
    /// when it runs one: with the bundle, the dev tools over `drain` and every part's
    /// [`install`](AppPart::install), beside the listener's settings. The dev tools ride the
    /// web listener when there is one; otherwise `drain` is kept for the API listener.
    ///
    /// # Errors
    /// A router or listener setting that cannot be built, or whatever a part's install refuses.
    fn routed(
        &self,
        settings: &AppSettings,
        registered: Registered<S>,
        drain: Drain,
        live: bool,
    ) -> Result<Routed<S>, AnyError> {
        let Registered { pages, served } = registered;
        let Some(pages) = pages else {
            return Ok(Routed {
                web: None,
                served,
                drain,
            });
        };
        let development = live && settings.environment().is_development();
        let router = self.bundled(settings, pages, development)?;
        #[cfg(feature = "introspect")]
        let router = self.introspection(drain).mount(router)?;
        let (mut router, mut server) = (router, self.server_config(settings.web_listen()?)?);
        for added in &self.parts {
            (router, server) = added.install(&served, router, server)?;
        }
        Ok(Routed {
            web: Some(WebListener { router, server }),
            served,
            drain: None,
        })
    }

    /// Prepares every part over what the app is `routed` with, one after another in the order
    /// they were added.
    ///
    /// # Errors
    /// [`AppError::PreparationFailed`], naming the first part that could not be prepared.
    #[instrument(
        skip_all,
        fields(app = self.name, parts = self.parts.len(), web = routed.web.is_some())
    )]
    async fn prepare_parts(&self, routed: &Routed<S>) -> Result<(), AppError> {
        let router = routed.web.as_ref().map(|web| &web.router);
        for added in &self.parts {
            added.prepare(&routed.served, router).await?;
        }
        Ok(())
    }

    /// Every surface the app runs as `settings` configure it, over what it is `routed` with.
    ///
    /// Every router and listener setting is built whether or not `state` is given; only a
    /// listener serving over the state is left out when it is `None`, as in a check of an app
    /// whose state is awaited.
    fn assemble(
        &self,
        settings: &AppSettings,
        routed: Routed<S>,
        state: Option<S>,
    ) -> Result<Runtime, AnyError> {
        let Routed { web, served, drain } = routed;
        let served = &served;
        let mut runtime = Runtime::new();
        if self.runs(settings, ADMIN) {
            runtime = runtime.with_admin(self.admin_surface(settings, served)?)?;
        }
        if let Some(WebListener { router, server }) = web {
            let verifier = session_verifier(
                self.verifier.as_ref(),
                &self.parts,
                served,
                state.as_ref(),
                &server,
            )?;
            if let Some(state) = state.clone() {
                let web = WebServer::new(server, state, router);
                runtime = runtime.with(match verifier {
                    Some(verifier) => web.with_verifier(verifier),
                    None => web,
                });
            }
        }
        if self.runs(settings, API) {
            // The dev tools ride the web listener when there is one, which took the drain; else
            // this one.
            let router = self.dev_tools_left_over(self.api_router()?, drain)?;
            let config = ServerConfig::listening(settings.surface_listen(API)?)
                .with_allow_dev_tools_cors(cfg!(feature = "introspect"));
            if let Some(state) = state.clone() {
                runtime = runtime.with(ApiServer::new(config, state, router));
            }
        }
        runtime = self.with_background(runtime, settings, served)?;
        Ok(part_surfaces(&self.parts, served, state.as_ref())?
            .into_iter()
            .fold(runtime, Runtime::with))
    }

    /// `runtime` with the socket, the worker and the sync server, each that `settings` enable.
    #[cfg_attr(
        not(any(feature = "socket", feature = "worker", feature = "sync")),
        expect(
            clippy::unused_self,
            clippy::unnecessary_wraps,
            reason = "each surface's feature adds its own step"
        )
    )]
    fn with_background(
        &self,
        runtime: Runtime,
        settings: &AppSettings,
        served: &Served,
    ) -> Result<Runtime, AnyError> {
        let _ = (settings, served);
        #[cfg(any(feature = "socket", feature = "worker", feature = "sync"))]
        let mut runtime = runtime;
        #[cfg(feature = "socket")]
        if self.runs(settings, crate::socket::SOCKET) {
            runtime = runtime.with(self.socket.server(settings)?);
        }
        #[cfg(feature = "worker")]
        if self.runs(settings, crate::worker::WORKER)
            && let Some(worker) = self.workers.surface(settings, served)?
        {
            runtime = runtime.with(worker);
        }
        #[cfg(feature = "sync")]
        if self.runs(settings, crate::sync::SYNC)
            && let Some(sync) = self.sync.surface(settings, served)?
        {
            runtime = runtime.with(sync);
        }
        Ok(runtime)
    }

    /// The router built over the app's registered `pages`, with the bundle beside it: read
    /// from disk and reloaded live when `development`.
    fn bundled(
        &self,
        settings: &AppSettings,
        pages: Router<S>,
        development: bool,
    ) -> Result<Router<S>, AnyError> {
        Ok(self
            .router_over(pages, development)?
            .static_dir_from(
                "/_fundamental",
                settings.web_bundle_dir(self.built)?,
                StaticSource::for_development(development),
            )?
            .live_reload_when(development)?)
    }

    /// The admin listener: health; readiness over the default pool's `sql` probe and the
    /// default TypeDB pool's `typeql` probe, when there is one, and every probe the app and
    /// its parts add; and `/metrics`, rendering the
    /// process's metrics registry and then every renderer the parts add.
    ///
    /// # Errors
    /// The declaration or a probe or renderer that cannot be built, or two probes sharing a
    /// name ([`AdminError::ProbeNamedTwice`](fundamental_runtime::AdminError::ProbeNamedTwice)).
    #[instrument(skip_all, fields(app = self.name))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's and the event's own expansion; the body is four steps"
    )]
    fn admin_surface(
        &self,
        settings: &AppSettings,
        served: &Served,
    ) -> Result<AdminSurface, AnyError> {
        let declared = match &self.admin {
            Some(admin) => admin(settings)?,
            None => Declared::named(settings.name()),
        };
        let probes = self.admin_probes(served)?;
        let renderers = self
            .parts
            .iter()
            .map(|added| added.metrics(served).map_err(AnyError::from))
            .collect::<Result<Vec<_>, _>>()?
            .concat();
        let names: Vec<&'static str> = probes.iter().map(|probe| probe.name()).collect();
        info!(
            probes = ?names,
            renderers = renderers.len(),
            "the admin port's readiness probes and metrics"
        );
        let scrape = Scrape::new(served.metrics().clone(), renderers);
        Ok(probes.into_iter().fold(
            AdminSurface::from_settings(settings, ServiceState::new(), declared)?
                .metrics(move || scrape.render()),
            |surface, probe| surface.probe(probe),
        ))
    }

    /// The admin port's readiness probes: the default pool's `sql`, when there is one, with the
    /// `typeql` feature the default TypeDB pool's `typeql`, when there is one, then the app's
    /// own, then each part's, in the order they were added.
    ///
    /// # Errors
    /// A probe that cannot be built from `served`.
    #[instrument(skip_all, fields(app = self.name, probes = self.probes.len(), parts = self.parts.len()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's and the event's own expansion; the body is one loop per source"
    )]
    fn admin_probes(&self, served: &Served) -> Result<Vec<Box<dyn ReadinessProbe>>, AnyError> {
        let mut probes: Vec<Box<dyn ReadinessProbe>> = Vec::new();
        probes.extend(default_pool_probe(served));
        #[cfg(feature = "typeql")]
        probes.extend(default_typeql_probe(served));
        for build in &self.probes {
            let started = Instant::now();
            let probe = build(served)?;
            debug!(
                probe = probe.name(),
                elapsed = ?started.elapsed(),
                "the app's readiness probe is built"
            );
            probes.push(probe);
        }
        for added in &self.parts {
            probes.extend(added.probes(served)?);
        }
        Ok(probes)
    }

    /// `router`, with the dev tools mounted over `drain` when the web listener left it.
    ///
    /// # Errors
    /// A dev tools route `router` already serves.
    #[cfg(feature = "introspect")]
    fn dev_tools_left_over(&self, router: Router<S>, drain: Drain) -> Result<Router<S>, AnyError> {
        Ok(match drain {
            Some(drain) => self.introspection(Some(drain)).mount(router)?,
            None => router,
        })
    }

    /// `router` unchanged, since the dev tools are not built without the `introspect` feature.
    ///
    /// # Errors
    /// Never.
    #[cfg(not(feature = "introspect"))]
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the same signature as the introspect build's, which mounts and can fail"
    )]
    fn dev_tools_left_over(&self, router: Router<S>, _drain: Drain) -> Result<Router<S>, AnyError> {
        Ok(router)
    }

    /// The dev tools' view of the app: its actions and the drain of its logs and traces.
    #[cfg(feature = "introspect")]
    fn introspection(
        &self,
        drain: Option<fundamental_introspect::Drain>,
    ) -> fundamental_introspect::Introspection {
        let introspection = fundamental_introspect::Introspection::new(self.name, self.version)
            .actions(self.actions.map(|actions| actions()).unwrap_or_default());
        #[cfg(feature = "worker")]
        let introspection = introspection.messages(self.workers.described());
        match drain {
            Some(drain) => introspection.drain(drain),
            None => introspection,
        }
    }
}

/// What an app has registered before its state is built: its pages, when it runs a web
/// listener, and what it is served with.
struct Registered<S> {
    pages: Option<Router<S>>,
    served: Served,
}

/// What an app has registered, its pages built into the router the web listener serves and
/// that listener's settings, when it runs one.
struct Routed<S> {
    web: Option<WebListener<S>>,
    served: Served,
    /// The dev tools' drain the web listener did not take: `None` once it has, or when the
    /// dev tools are not built.
    drain: Drain,
}

/// The router the web listener serves, built with every part's install, and its settings.
struct WebListener<S> {
    router: Router<S>,
    server: ServerConfig,
}

/// Refuses `settings` when their manifest declares no section for the app they were loaded for.
fn declared(settings: &AppSettings) -> Result<(), AppError> {
    if settings.config().apps.apps.contains_key(settings.name()) {
        Ok(())
    } else {
        Err(AppError::Undeclared {
            app: settings.name().to_owned(),
        })
    }
}

/// The `sql` probe over the default pool `served` holds; none, logged with why, when it holds
/// none.
fn default_pool_probe(served: &Served) -> Option<Box<dyn ReadinessProbe>> {
    served
        .pool("default")
        .inspect_err(|error| {
            debug!(
                error = ?error,
                "the app has no default pool, so readiness has no sql probe"
            );
        })
        .ok()
        .map(|pool| {
            debug!("the default pool is probed as sql");
            Box::new(PoolProbe::new("sql", pool)) as Box<dyn ReadinessProbe>
        })
}

/// The `typeql` probe over the default TypeDB pool `served` holds; none, logged with why, when
/// it holds none.
#[cfg(feature = "typeql")]
fn default_typeql_probe(served: &Served) -> Option<Box<dyn ReadinessProbe>> {
    served
        .typeql_pool("default")
        .inspect_err(|error| {
            debug!(
                error = ?error,
                "the app has no default TypeDB pool, so readiness has no typeql probe"
            );
        })
        .ok()
        .map(|pool| {
            debug!("the default TypeDB pool is probed as typeql");
            Box::new(PoolProbe::new("typeql", pool)) as Box<dyn ReadinessProbe>
        })
}

/// The exit status for exit code `code`, never `0` for a failure.
fn failure_status(code: i32) -> u8 {
    u8::try_from(code)
        .ok()
        .filter(|code| *code != 0)
        .unwrap_or(1)
}

/// Logs that the app `name` stopped on `failure`, with its code and whole chain.
/// The error a runtime failure ends the start with: the vault's refusal when that is why a
/// surface failed to start, so every surface ends it as `SERVE_011`; any other failure unchanged.
fn refused_login(failure: RuntimeError) -> AnyError {
    match failure {
        RuntimeError::Start { surface, source }
            if matches!(
                source.downcast_ref::<AppError>(),
                Some(AppError::CredentialSourceUnreachable { .. })
            ) =>
        {
            warn!(
                surface,
                "a surface could not start: the vault refused its login"
            );
            source
        }
        other => other.into(),
    }
}

fn stopped(name: &str, failure: &AnyError) {
    error!(
        app = name,
        error_code = failure.get().error_code(),
        error = ?failure,
        "the app stopped"
    );
}

#[cfg(test)]
mod tests {
    use std::fs::write;
    use std::future::ready;

    use fundamental_config::settings::ObservabilitySettings;
    use fundamental_core::{Environment, ProbeFuture};
    use fundamental_observability::ObservabilityGuard;
    use fundamental_observability::testing::CapturedLogs;
    use tempfile::tempdir;
    use tracing_test::traced_test;

    use super::*;

    /// The app `www`, its `[apps.www]` section holding `surfaces`.
    fn settings(surfaces: &str) -> AppSettings {
        let dir = tempdir().expect("a directory");
        let manifest = dir.path().join(AppSettings::MANIFEST);
        write(
            &manifest,
            format!("[server]\ntls = \"terminated_upstream\"\n[apps.www]\n{surfaces}"),
        )
        .expect("written");
        AppSettings::load_in("www", &manifest, Environment::Development)
            .expect("the manifest loads")
    }

    /// A dev tools' drain, as a serve under its own telemetry hands one.
    fn drain() -> Drain {
        #[cfg(feature = "introspect")]
        return Some(fundamental_introspect::Drain::new());
        #[cfg(not(feature = "introspect"))]
        Some(())
    }

    /// What `app` is routed with as `settings` configure it, over a drain.
    fn routed(app: &App<()>, settings: &AppSettings) -> Routed<()> {
        let registered = app
            .register(
                settings,
                Pools::unconnected(settings).expect("no pool is declared"),
                CredentialSource::new(&settings.config().secrets),
            )
            .expect("registered");
        app.routed(settings, registered, drain(), true)
            .expect("routed")
    }

    #[test]
    fn the_web_listener_takes_the_dev_tools_drain() {
        let app = App::new("www")
            .pages(Ok::<_, AnyError>)
            .api(Ok::<_, AnyError>)
            .state(|_| Ok(()));
        let routed = routed(
            &app,
            &settings("web = { port = 18080 }\napi = { port = 18082 }\n"),
        );

        assert!(routed.web.is_some());
        assert!(routed.drain.is_none(), "the web router took the drain");
    }

    #[test]
    fn the_drain_is_left_for_the_api_listener_without_a_web_listener() {
        let app = App::new("www").api(Ok::<_, AnyError>).state(|_| Ok(()));
        let routed = routed(&app, &settings("api = { port = 18082 }\n"));

        assert!(routed.web.is_none());
        assert!(
            routed.drain.is_some(),
            "the drain is kept for the API router"
        );
    }

    /// Ready always; named `carrier`.
    struct Carrier;

    impl ReadinessProbe for Carrier {
        fn name(&self) -> &'static str {
            "carrier"
        }

        fn check(&self) -> ProbeFuture<'_> {
            Box::pin(ready(Ok(())))
        }
    }

    #[test]
    #[traced_test]
    fn the_apps_probe_is_logged_with_its_name_and_how_long_building_it_took() {
        let settings = settings("web = { port = 18080 }\n");
        let connections = fundamental_sql::SqlConnections::unconnected(
            &settings.config().database,
            settings.environment(),
        )
        .expect("no pool is declared");
        let served = Served::new(settings, connections, Vec::new());
        let app: App<()> = App::new("www").probe(|_: &Served| Ok::<_, AnyError>(Carrier));

        app.admin_probes(&served).expect("built");

        logs_assert(|lines: &[&str]| {
            match lines
                .iter()
                .filter(|line| line.contains("the app's readiness probe is built"))
                .collect::<Vec<_>>()
                .as_slice()
            {
                [line]
                    if line.contains("elapsed=")
                        && line.contains("probe=\"carrier\"")
                        && line.contains("admin_probes{app=\"www\"") =>
                {
                    Ok(())
                }
                other => Err(format!(
                    "one event with `elapsed` and the probe in `admin_probes`, got {other:?}"
                )),
            }
        });
    }

    /// The target the telemetry tests log on.
    const TARGET: &str = "runtime_settings_test";

    /// Installs the telemetry `serve` boots for `app` from settings logging at `info`, with a
    /// capture of what it lets through as the test subscriber.
    fn served_telemetry(app: &App<()>) -> (CapturedLogs, ObservabilityGuard) {
        let mut settings = ObservabilitySettings::for_environment(Environment::Development);
        settings.log_level = "info".to_owned();
        let captured = CapturedLogs::default();
        let (telemetry, _) = app.telemetry(ObservabilityBuilder::from_settings(&settings, "www"));
        let guard = telemetry
            .with_layer(captured.layer())
            .init()
            .expect("the telemetry installs");
        (captured, guard)
    }

    /// One event at `info` and one at `warn` on [`TARGET`], for the directives to filter.
    fn log_at_two_levels() {
        info!(target: TARGET, "an info event");
        warn!(target: TARGET, "a warn event");
    }

    #[test]
    fn the_log_directives_filter_events_as_given() {
        let app = App::new("www").log_directives([format!("{TARGET}=warn")]);
        let (captured, _guard) = served_telemetry(&app);

        log_at_two_levels();

        let text = captured.text();
        assert!(text.contains("a warn event"), "{text}");
        assert!(!text.contains("an info event"), "{text}");
    }

    #[test]
    fn without_directives_the_configured_level_lets_every_event_through() {
        let (captured, _guard) = served_telemetry(&App::new("www"));

        log_at_two_levels();

        let text = captured.text();
        assert!(text.contains("an info event"), "{text}");
        assert!(text.contains("a warn event"), "{text}");
    }

    #[test]
    fn the_runtime_settings_say_the_stack_reached_the_runtime_run_built() {
        let app = App::new("www").thread_stack_size(8 * 1024 * 1024);
        let (captured, _guard) = served_telemetry(&app);

        app.log_runtime_settings(ServedOn::RunsOwnRuntime);

        let text = captured.text();
        assert!(text.contains("the app's runtime settings"), "{text}");
        assert!(text.contains("thread_stack_size=8388608"), "{text}");
        assert!(text.contains("thread_stack_applied=true"), "{text}");
    }

    #[test]
    fn the_runtime_settings_say_the_stack_was_left_to_the_callers_runtime() {
        let app = App::new("www").thread_stack_size(8 * 1024 * 1024);
        let (captured, _guard) = served_telemetry(&app);

        app.log_runtime_settings(ServedOn::CallersRuntime);

        let text = captured.text();
        assert!(text.contains("thread_stack_applied=false"), "{text}");
        assert!(text.contains("runtime=the caller's runtime"), "{text}");
    }

    #[test]
    fn without_runtime_settings_nothing_new_is_logged() {
        let app = App::new("www");
        let (captured, _guard) = served_telemetry(&app);

        app.log_runtime_settings(ServedOn::RunsOwnRuntime);

        let text = captured.text();
        assert!(!text.contains("the app's runtime settings"), "{text}");
    }

    #[test]
    fn a_failure_never_exits_as_a_success() {
        assert_eq!(failure_status(78), 78);
        assert_eq!(failure_status(0), 1);
        assert_eq!(failure_status(256), 1);
        assert_eq!(failure_status(-1), 1);
    }
}
