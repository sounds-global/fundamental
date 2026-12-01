//! [`AppError`] — what an app refuses at start-up.

use std::string::FromUtf8Error;

use fundamental_core::AnyError;
use fundamental_macros::Error;

/// What an [`App`](crate::App) refuses to build or serve.
///
/// A failure of a part's hook always comes back as a variant naming the part, with the part's
/// own error as its source: [`PartFailed`](Self::PartFailed) for `install`, `surfaces`,
/// `probes`, `metrics` and `check`, and the variants of `prepare`, `background` and `verifier`.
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
    /// for every cause but a refusal of the app's vault, which stays
    /// [`AppError::CredentialSourceUnreachable`] (`SERVE_011`) as it is for every surface.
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

    /// The admin port's `/metrics` encoded the process's metrics registry as bytes that are not
    /// UTF-8 text.
    #[error(
        code = "SERVE_010",
        message = "the metrics were not rendered as UTF-8 text",
        status = 500
    )]
    MetricsNotText {
        /// Where the encoded bytes stop being UTF-8.
        #[source]
        source: FromUtf8Error,
    },

    /// The vault the app shares between its surfaces (an SQL pool's Vault dynamic credentials,
    /// the worker's NATS credential, the sync server's CQL store, the app's state) could not be
    /// reached, refused the app's login or refused to lease a credential, so the surface that
    /// asked did not start and the app does not serve.
    ///
    /// It answers 503 and is not retryable whatever its cause; the cause keeps its own code
    /// (`SECRETS_…` for the login, `SQL_020` for the lease) and `retryable` flag in the chain.
    #[error(
        code = "SERVE_011",
        message = "the vault the app takes its credentials from could not be used",
        status = 503
    )]
    CredentialSourceUnreachable {
        /// Why no credential came from the source.
        #[source]
        source: AnyError,
    },

    /// The web listener reads its session from a cookie (a cookie `CredentialSource`), but no
    /// session verifier is attached (`App::verifier` or `AppPart::verifier`). The start is
    /// refused before any listener opens, rather than when the web listener is bound.
    #[error(
        code = "SERVE_012",
        message = "the web listener reads its session from the {cookie} cookie, but no session verifier is attached; attach one with App::verifier or a part's AppPart::verifier",
        status = 500
    )]
    SessionUnverified {
        /// The cookie the web listener reads its session from. Never a value.
        cookie: String,
    },

    /// More than one session verifier is attached to the web listener (`App::verifier` and
    /// each part's `AppPart::verifier`), so which one verifies a session would depend on the
    /// order the parts were added in.
    #[error(
        code = "SERVE_013",
        message = "session verifiers are attached to the web listener by {given_by}; attach one, with App::verifier or a single part's AppPart::verifier",
        status = 500
    )]
    VerifierGivenTwice {
        /// Who attached each verifier, in the order they are built: `the app`, or `the part`
        /// and the part's type.
        given_by: String,
    },

    /// A session verifier could not be built (`App::verifier` or `AppPart::verifier`), so the
    /// app does not serve.
    ///
    /// The cause keeps its own code and `retryable` flag in the chain.
    #[error(
        code = "SERVE_014",
        message = "the session verifier {given_by} attaches could not be built",
        status = 500
    )]
    VerifierUnbuilt {
        /// Who attaches the verifier: `the app`, or `the part` and the part's type.
        given_by: String,
        /// Why the verifier could not be built.
        #[source]
        source: AnyError,
    },

    /// A part's preparation (`AppPart::prepare`) failed, so the app does not serve and no
    /// listener opens.
    ///
    /// It answers 500 and is not retryable whatever its cause; the cause keeps its own code
    /// and `retryable` flag in the chain.
    #[error(
        code = "SERVE_015",
        message = "the part {part} could not be prepared, so the app does not serve",
        status = 500,
        retryable = false
    )]
    PreparationFailed {
        /// The part's type, as `std::any::type_name` gives it.
        part: &'static str,
        /// Why the part could not be prepared.
        #[source]
        source: AnyError,
    },

    /// A part's background surfaces (`AppPart::background`) could not be built from the
    /// app's state, so the app does not serve and no listener opens.
    ///
    /// It answers 500 and is not retryable whatever its cause; the cause keeps its own code
    /// and `retryable` flag in the chain.
    #[error(
        code = "SERVE_016",
        message = "the background surfaces of the part {part} could not be built, so the app does not serve",
        status = 500,
        retryable = false
    )]
    BackgroundUnbuilt {
        /// The part's type, as `std::any::type_name` gives it.
        part: &'static str,
        /// Why the part's background surfaces could not be built.
        #[source]
        source: AnyError,
    },

    /// A hook of a part (`install`, `surfaces`, `probes`, `metrics` or `check`) failed, so the
    /// app does not serve, or its check fails.
    ///
    /// Every hook fails the same way for the caller, so one variant with the `hook` it names
    /// covers them all. It answers 500 and is not retryable whatever its cause; the part's own
    /// error keeps its own code and `retryable` flag in the chain. A failure of `prepare`,
    /// `background` or `verifier` comes back as [`PreparationFailed`](Self::PreparationFailed),
    /// [`BackgroundUnbuilt`](Self::BackgroundUnbuilt) or
    /// [`VerifierUnbuilt`](Self::VerifierUnbuilt) instead.
    #[error(
        code = "SERVE_017",
        message = "the part {part} failed in its {hook} hook",
        status = 500,
        retryable = false
    )]
    PartFailed {
        /// The part's type, as `std::any::type_name` gives it.
        part: &'static str,
        /// The hook that failed: `install`, `surfaces`, `probes`, `metrics` or `check`.
        hook: &'static str,
        /// Why the hook failed.
        #[source]
        source: AnyError,
    },
}

#[cfg(test)]
mod tests {
    use std::error::Error as StdError;

    use super::*;
    use fundamental_core::Error as _;

    /// The code, HTTP status and retryable flag `error` carries.
    fn metadata(error: &AppError) -> (&'static str, u16, bool) {
        (
            error.error_code(),
            error.http_status_code(),
            error.is_retryable(),
        )
    }

    #[test]
    fn a_policy_reading_no_cookie_is_serve_001() {
        assert_eq!(
            metadata(&AppError::ChoiceUnremembered),
            ("SERVE_001", 500, false)
        );
    }

    #[test]
    fn an_app_with_no_state_is_serve_002() {
        assert_eq!(metadata(&AppError::Stateless), ("SERVE_002", 500, false));
    }

    #[test]
    fn an_undeclared_app_is_serve_003() {
        let undeclared = AppError::Undeclared {
            app: "www".to_owned(),
        };
        assert_eq!(metadata(&undeclared), ("SERVE_003", 500, false));
    }

    #[test]
    fn a_surface_the_app_does_not_run_is_serve_004() {
        let not_run = AppError::SurfaceNotRun {
            app: "www".to_owned(),
            surface: "worker".to_owned(),
        };
        assert_eq!(metadata(&not_run), ("SERVE_004", 500, false));
    }

    #[test]
    fn a_sync_store_with_no_database_is_serve_005() {
        let store = AppError::SyncStoreUndeclared {
            app: "www".to_owned(),
            store: "cql",
        };
        assert_eq!(metadata(&store), ("SERVE_005", 500, false));
    }

    #[test]
    fn a_state_that_could_not_be_built_is_serve_006() {
        let failed = AppError::StateFailed {
            source: AnyError::new(AppError::Stateless),
        };
        assert_eq!(metadata(&failed), ("SERVE_006", 500, false));
    }

    #[test]
    fn two_probes_sharing_a_name_are_serve_007() {
        let twice = AppError::ProbeNamedTwice { probe: "nats" };
        assert_eq!(metadata(&twice), ("SERVE_007", 500, false));
    }

    #[test]
    fn a_metric_the_registry_refuses_is_serve_008() {
        let refused = AppError::MetricsRefused {
            source: prometheus::Error::AlreadyReg,
        };
        assert_eq!(metadata(&refused), ("SERVE_008", 500, false));
    }

    #[test]
    fn a_registry_that_cannot_be_encoded_is_serve_009() {
        let unrendered = AppError::MetricsUnrendered {
            source: prometheus::Error::Msg("broken".to_owned()),
        };
        assert_eq!(metadata(&unrendered), ("SERVE_009", 500, false));
    }

    #[test]
    fn a_credential_source_that_could_not_be_used_is_serve_011_and_keeps_its_cause() {
        let unreachable = AppError::CredentialSourceUnreachable {
            source: AnyError::new(AppError::Stateless),
        };
        assert_eq!(metadata(&unreachable), ("SERVE_011", 503, false));
        assert!(
            StdError::source(&unreachable).is_some(),
            "the cause stays in the chain"
        );
    }

    #[test]
    fn a_cookie_session_with_no_verifier_is_serve_012_and_names_the_cookie() {
        let unverified = AppError::SessionUnverified {
            cookie: "__Host-session".to_owned(),
        };
        assert_eq!(metadata(&unverified), ("SERVE_012", 500, false));
        assert!(unverified.to_string().contains("__Host-session"));
    }

    #[test]
    fn two_session_verifiers_are_serve_013() {
        let twice = AppError::VerifierGivenTwice {
            given_by: "the app, the part www::Sessions".to_owned(),
        };
        assert_eq!(metadata(&twice), ("SERVE_013", 500, false));
        assert!(
            twice
                .to_string()
                .contains("the app, the part www::Sessions")
        );
    }

    #[test]
    fn a_verifier_that_cannot_be_built_is_serve_014_and_keeps_its_cause() {
        let unbuilt = AppError::VerifierUnbuilt {
            given_by: "the part www::Sessions".to_owned(),
            source: AnyError::new(AppError::Stateless),
        };
        assert_eq!(metadata(&unbuilt), ("SERVE_014", 500, false));
        assert!(unbuilt.to_string().contains("the part www::Sessions"));
        assert!(StdError::source(&unbuilt).is_some(), "the cause is kept");
    }

    #[test]
    fn a_part_that_could_not_be_prepared_is_serve_015_and_keeps_its_cause() {
        let failed = AppError::PreparationFailed {
            part: "www::Addresses",
            source: AnyError::new(AppError::Stateless),
        };
        assert_eq!(metadata(&failed), ("SERVE_015", 500, false));
        assert!(failed.to_string().contains("www::Addresses"));
        assert!(StdError::source(&failed).is_some(), "the cause is kept");
    }

    #[test]
    fn background_surfaces_that_cannot_be_built_are_serve_016_and_keep_their_cause() {
        let unbuilt = AppError::BackgroundUnbuilt {
            part: "www::Sweeper",
            source: AnyError::new(AppError::Stateless),
        };
        assert_eq!(metadata(&unbuilt), ("SERVE_016", 500, false));
        assert!(unbuilt.to_string().contains("www::Sweeper"));
        assert!(StdError::source(&unbuilt).is_some(), "the cause is kept");
    }

    #[test]
    fn a_hook_that_failed_is_serve_017_naming_the_part_and_the_hook() {
        let failed = AppError::PartFailed {
            part: "www::Mail",
            hook: "install",
            source: AnyError::new(AppError::Stateless),
        };
        assert_eq!(metadata(&failed), ("SERVE_017", 500, false));
        assert!(failed.to_string().contains("www::Mail"));
        assert!(failed.to_string().contains("install"));
        assert!(StdError::source(&failed).is_some(), "the cause is kept");
    }

    #[test]
    fn metrics_that_are_not_utf8_are_serve_010_and_keep_their_cause() {
        let source = String::from_utf8(vec![0xff]).expect_err("0xff is never UTF-8");
        let not_text = AppError::MetricsNotText { source };
        assert_eq!(metadata(&not_text), ("SERVE_010", 500, false));
        assert!(
            StdError::source(&not_text)
                .is_some_and(|cause| cause.downcast_ref::<FromUtf8Error>().is_some()),
            "the UTF-8 error stays in the chain"
        );
    }
}
