use fundamental_config::AppSettings;
use fundamental_core::{AnyError, ReadinessProbe};
use fundamental_runtime::{MetricsRenderer, Surface};
use fundamental_server::{Router, ServerConfig};

use crate::Served;

/// What a library adds to an [`App`](crate::App) beside its pages, added with [`App::part`](crate::App::part).
pub trait AppPart<S>: Send + Sync + 'static {
    /// Adds this part's routes and settings to `router` and `server`, once per serve or check.
    ///
    /// # Errors
    /// Whatever this part refuses: its settings, a path another route already serves.
    fn install(
        &self,
        served: &Served,
        router: Router<S>,
        server: ServerConfig,
    ) -> Result<(Router<S>, ServerConfig), AnyError>;

    /// The surfaces this part runs beside the web listener; none by default.
    ///
    /// # Errors
    /// A surface this part cannot build from `served`.
    fn surfaces(&self, served: &Served) -> Result<Vec<Box<dyn Surface>>, AnyError> {
        let _ = served;
        Ok(Vec::new())
    }

    /// The readiness probes this part adds to the admin port; none by default.
    ///
    /// Each is checked on every `/ready`, and readiness answers not-ready, naming it, while it
    /// fails. Built once per serve or check, only when the app runs its admin listener; a
    /// probe's name must differ from every other probe's.
    ///
    /// # Errors
    /// A probe this part cannot build from `served`.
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
    /// A renderer this part cannot build from `served`.
    fn metrics(&self, served: &Served) -> Result<Vec<MetricsRenderer>, AnyError> {
        let _ = served;
        Ok(Vec::new())
    }

    /// What a release check asks of this part beyond building it; nothing by default.
    ///
    /// # Errors
    /// What this part would refuse at start-up.
    fn check(&self, settings: &AppSettings) -> Result<(), AnyError> {
        let _ = settings;
        Ok(())
    }
}
