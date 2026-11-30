//! [`AppError`] — what an app refuses at start-up.

use fundamental_core::AnyError;
use fundamental_macros::Error;

/// What an [`App`](crate::App) refuses to build or serve.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum AppError {
    /// The app's language policy reads no cookie, so a reader's choice of language is forgotten.
    #[error(
        code = "SERVE_001",
        message = "the language policy reads no cookie, so a reader's choice would not be remembered"
    )]
    ChoiceUnremembered,

    /// The app declares no state for its pages to be served over (`App::state` or `App::async_state`).
    #[error(
        code = "SERVE_002",
        message = "the app declares no state to serve its pages over"
    )]
    Stateless,

    /// The manifest declares no `[apps.<app>]` for the app.
    #[error(
        code = "SERVE_003",
        message = "the manifest declares no [apps.{app}] for this app; name the section after its crate, or run it as an instance with FUNDAMENTAL_INSTANCE"
    )]
    Undeclared {
        /// The app's key, as its crate names it.
        app: String,
    },

    /// The process was told to run a surface (`FUNDAMENTAL_SURFACES`) the app does not run.
    #[error(
        code = "SERVE_004",
        message = "the process was told to run the {surface} surface, which the app {app} does not run; declare it in app() and in [apps.{app}.{surface}], or leave it out of FUNDAMENTAL_SURFACES"
    )]
    SurfaceNotRun {
        /// The app's key.
        app: String,
        /// The surface named.
        surface: String,
    },

    /// The app syncs over a store (`App::sync_store`) its manifest declares no database for.
    #[error(
        code = "SERVE_005",
        message = "the app {app} syncs over {store}, but its manifest declares no [apps.{app}.database.{store}]"
    )]
    SyncStoreUndeclared {
        /// The app's key.
        app: String,
        /// The store named, as the manifest spells it.
        store: &'static str,
    },

    /// The app's async state (`App::async_state`) could not be built, so the app does not serve.
    ///
    /// It is not retryable and answers 500 whatever its cause: a build that cannot reach a vault
    /// fails the same way as one handed a bad setting, and only the cause knows which it was.
    /// The cause keeps its own code and `retryable` flag in the chain, where a supervisor
    /// deciding whether a restart may help reads them; this variant's code stays `SERVE_006`
    /// for every cause, so a failed start is always found by it.
    #[error(
        code = "SERVE_006",
        message = "the app's state could not be built",
        status = 500,
        retryable = false
    )]
    StateFailed {
        /// Why the state could not be built.
        #[source]
        source: AnyError,
    },

    /// Two readiness probes on the admin port (`App::probe`, `AppPart::probes` or the default
    /// pool's `sql`) share a name, so readiness could not say which one failed.
    #[error(
        code = "SERVE_007",
        message = "two readiness probes are named {probe}; give each probe on the admin port its own name",
        status = 500
    )]
    ProbeNamedTwice {
        /// The name both probes give.
        probe: &'static str,
    },

    /// The process's metrics registry refused a metric at start-up, most often one registered
    /// twice.
    #[error(
        code = "SERVE_008",
        message = "the metrics registry refused a metric",
        status = 500
    )]
    MetricsRefused {
        /// Why the registry refused it.
        #[source]
        source: prometheus::Error,
    },

    /// The admin port's `/metrics` could not encode the process's metrics registry.
    #[error(
        code = "SERVE_009",
        message = "the metrics could not be rendered",
        status = 500
    )]
    MetricsUnrendered {
        /// Why the registry could not be encoded.
        #[source]
        source: prometheus::Error,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use fundamental_core::Error as _;

    #[test]
    fn each_refusal_has_its_own_code() {
        assert_eq!(AppError::ChoiceUnremembered.error_code(), "SERVE_001");
        assert_eq!(AppError::Stateless.error_code(), "SERVE_002");
        assert_eq!(AppError::Stateless.http_status_code(), 500);
        let undeclared = AppError::Undeclared {
            app: "www".to_owned(),
        };
        assert_eq!(undeclared.error_code(), "SERVE_003");
        let not_run = AppError::SurfaceNotRun {
            app: "www".to_owned(),
            surface: "worker".to_owned(),
        };
        assert_eq!(not_run.error_code(), "SERVE_004");
        let store = AppError::SyncStoreUndeclared {
            app: "www".to_owned(),
            store: "cql",
        };
        assert_eq!(store.error_code(), "SERVE_005");
        let failed = AppError::StateFailed {
            source: AnyError::new(AppError::Stateless),
        };
        assert_eq!(failed.error_code(), "SERVE_006");
        assert_eq!(failed.http_status_code(), 500);
        assert!(!failed.is_retryable());
        let twice = AppError::ProbeNamedTwice { probe: "nats" };
        assert_eq!(twice.error_code(), "SERVE_007");
        assert_eq!(twice.http_status_code(), 500);
        let refused = AppError::MetricsRefused {
            source: prometheus::Error::AlreadyReg,
        };
        assert_eq!(refused.error_code(), "SERVE_008");
        let unrendered = AppError::MetricsUnrendered {
            source: prometheus::Error::Msg("broken".to_owned()),
        };
        assert_eq!(unrendered.error_code(), "SERVE_009");
        assert_eq!(unrendered.http_status_code(), 500);
    }
}
