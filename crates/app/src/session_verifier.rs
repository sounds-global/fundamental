//! [`session_verifier`]: the session verifier the web listener verifies sessions with.

use std::time::Instant;

use fundamental_auth::SharedVerifier;
use fundamental_core::AnyError;
use fundamental_server::ServerConfig;
use tracing::{debug, info, instrument, trace};

use crate::added_part::AddedPart;
use crate::given_by::GivenBy;
use crate::verify::Verify;
use crate::{AppError, Served};

/// The session verifier the web listener `server` configures verifies with, built over `state`:
/// the app's own (`own`) or a part's; `None` when neither attaches one, or when no state is
/// built (a check of an app whose state is awaited), since a verifier is built over it.
///
/// # Errors
/// A verifier that cannot be built ([`AppError::VerifierUnbuilt`]), more than one attached
/// ([`AppError::VerifierGivenTwice`]), or none for a listener that reads its session from a
/// cookie ([`AppError::SessionUnverified`]).
#[instrument(
    skip_all,
    fields(app = served.settings().base_name(), cookie = server.credential_source().cookie_name())
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's and the events' own expansion; the body is three steps"
)]
pub(crate) fn session_verifier<S: 'static>(
    own: Option<&Verify<S>>,
    parts: &[AddedPart<S>],
    served: &Served,
    state: Option<&S>,
    server: &ServerConfig,
) -> Result<Option<SharedVerifier>, AnyError> {
    let Some(state) = state else {
        debug!("no state is built, so no session verifier is built over it");
        return Ok(None);
    };
    let mut given = attached_verifiers(own, parts, served, state)?;
    if given.len() > 1 {
        let given_by = given
            .iter()
            .map(|(given_by, _)| given_by.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(AppError::VerifierGivenTwice { given_by }.into());
    }
    match (given.pop(), server.credential_source().cookie_name()) {
        (Some((given_by, verifier)), _) => {
            info!(%given_by, "the web listener verifies sessions");
            Ok(Some(verifier))
        }
        (None, Some(cookie)) => Err(AppError::SessionUnverified {
            cookie: cookie.to_owned(),
        }
        .into()),
        (None, None) => {
            debug!("the web listener reads no session cookie and no verifier is attached");
            Ok(None)
        }
    }
}

/// Every session verifier attached, built over `state`, each with who gave it: the app's own
/// first, then each part's, in the order they were added.
///
/// # Errors
/// A verifier that cannot be built from `served` and `state` ([`AppError::VerifierUnbuilt`]),
/// naming who attaches it.
#[instrument(skip_all, fields(app = served.settings().base_name(), parts = parts.len()))]
fn attached_verifiers<S: 'static>(
    own: Option<&Verify<S>>,
    parts: &[AddedPart<S>],
    served: &Served,
    state: &S,
) -> Result<Vec<(GivenBy, SharedVerifier)>, AnyError> {
    let own = own
        .map(|verifier| {
            let started = Instant::now();
            let built =
                verifier(served, state).map_err(|source| GivenBy::App.verifier_unbuilt(source))?;
            debug!(elapsed = ?started.elapsed(), "the app's session verifier is built");
            Ok(built)
        })
        .transpose();
    let mut given = Vec::new();
    given.extend(built(GivenBy::App, own)?);
    for added in parts {
        given.extend(built(
            GivenBy::Part(added.name),
            added.verifier(served, state),
        )?);
    }
    Ok(given)
}

/// `verifier` as one given by `given_by`, logged.
///
/// # Errors
/// The [`AppError::VerifierUnbuilt`] `verifier` is, naming who attached it.
#[expect(
    clippy::cognitive_complexity,
    reason = "the events' own expansion; the body is one match of three arms"
)]
fn built(
    given_by: GivenBy,
    verifier: Result<Option<SharedVerifier>, AppError>,
) -> Result<Option<(GivenBy, SharedVerifier)>, AppError> {
    let verifier = verifier?;
    if verifier.is_some() {
        debug!(%given_by, "a session verifier is built");
    } else {
        trace!(%given_by, "no session verifier is attached");
    }
    Ok(verifier.map(|verifier| (given_by, verifier)))
}

#[cfg(test)]
mod tests {
    use std::error::Error as StdError;
    use std::fs::write;

    use fundamental_auth::{AuthError, AuthenticatedPrincipal, InvalidToken, PrincipalVerifier};
    use fundamental_config::AppSettings;
    use fundamental_core::Environment;
    use fundamental_core::listen::Listen;
    use fundamental_core::secrets::SecretString;
    use fundamental_macros::Error;
    use fundamental_server::{CredentialSource, Router};
    use fundamental_sql::SqlConnections;
    use tempfile::tempdir;
    use tracing_test::traced_test;

    use super::*;
    use crate::AppPart;

    /// Why a test verifier could not be built.
    #[derive(Debug, Error)]
    enum Refusal {
        #[error(code = "TEST_001", message = "the verifier could not be built")]
        Refused,
    }

    /// A verifier that knows no session.
    struct Nobody;

    impl PrincipalVerifier for Nobody {
        async fn verify(&self, _token: &SecretString) -> Result<AuthenticatedPrincipal, AuthError> {
            Err(AuthError::Invalid(InvalidToken::Unrecognised))
        }
    }

    /// A part that attaches whatever it is built with.
    struct Attaches(fn() -> Result<Option<SharedVerifier>, AnyError>);

    impl AppPart<()> for Attaches {
        fn install(
            &self,
            _served: &Served,
            router: Router<()>,
            server: ServerConfig,
        ) -> Result<(Router<()>, ServerConfig), AnyError> {
            Ok((router, server))
        }

        fn verifier(
            &self,
            _served: &Served,
            _state: &(),
        ) -> Result<Option<SharedVerifier>, AnyError> {
            (self.0)()
        }
    }

    fn nobody() -> Result<Option<SharedVerifier>, AnyError> {
        Ok(Some(SharedVerifier::new(Nobody)))
    }

    fn none() -> Result<Option<SharedVerifier>, AnyError> {
        Ok(None)
    }

    fn refused() -> Result<Option<SharedVerifier>, AnyError> {
        Err(Refusal::Refused.into())
    }

    fn part(
        name: &'static str,
        build: fn() -> Result<Option<SharedVerifier>, AnyError>,
    ) -> AddedPart<()> {
        AddedPart::new(name, Box::new(Attaches(build)))
    }

    fn app_verifier() -> Verify<()> {
        Box::new(|_, _| Ok(SharedVerifier::new(Nobody)))
    }

    fn failing_app_verifier() -> Verify<()> {
        Box::new(|_, _| Err(Refusal::Refused.into()))
    }

    /// A listener config that reads no cookie, bound to nothing; no listener is started.
    fn server() -> ServerConfig {
        ServerConfig::listening(Listen::Address("127.0.0.1:0".parse().expect("an address")))
    }

    fn cookie_server() -> ServerConfig {
        server().with_credential_source(CredentialSource::cookie("__Host-session"))
    }

    /// What the app `www` is served with, from a manifest declaring no pool.
    fn served() -> Served {
        let dir = tempdir().expect("a directory");
        let manifest = dir.path().join(AppSettings::MANIFEST);
        write(
            &manifest,
            "[server]\ntls = \"terminated_upstream\"\n[apps.www]\nweb = { port = 18080 }\n",
        )
        .expect("written");
        let settings = AppSettings::load_in("www", &manifest, Environment::Development)
            .expect("the manifest loads");
        let connections =
            SqlConnections::unconnected(&settings.config().database, settings.environment())
                .expect("no pool is declared");
        Served::new(settings, connections, Vec::new())
    }

    /// What the instance `www_days` of the app `www` is served with.
    fn served_as_instance() -> Served {
        let dir = tempdir().expect("a directory");
        let manifest = dir.path().join(AppSettings::MANIFEST);
        write(
            &manifest,
            "[server]\ntls = \"terminated_upstream\"\n[apps.www]\nweb = { port = 18080 }\n[apps.www_days]\ninstance_of = \"www\"\nweb = { port = 18081 }\n",
        )
        .expect("written");
        let settings = AppSettings::load_instance_from("www", "www_days", &manifest)
            .expect("the manifest loads");
        let connections =
            SqlConnections::unconnected(&settings.config().database, settings.environment())
                .expect("no pool is declared");
        Served::new(settings, connections, Vec::new())
    }

    fn resolve(
        own: Option<&Verify<()>>,
        parts: &[AddedPart<()>],
        state: Option<&()>,
        server: &ServerConfig,
    ) -> Result<Option<SharedVerifier>, AnyError> {
        session_verifier(own, parts, &served(), state, server)
    }

    #[test]
    #[traced_test]
    fn with_no_state_no_verifier_is_built_even_for_a_cookie() {
        let own = app_verifier();

        let verifier = resolve(Some(&own), &[], None, &cookie_server()).expect("resolved");

        assert!(verifier.is_none());
        assert!(logs_contain(
            "no state is built, so no session verifier is built over it"
        ));
    }

    #[test]
    #[traced_test]
    fn with_no_verifier_and_no_cookie_there_is_none() {
        let verifier =
            resolve(None, &[part("www::Plain", none)], Some(&()), &server()).expect("resolved");

        assert!(verifier.is_none());
        assert!(logs_contain(
            "the web listener reads no session cookie and no verifier is attached"
        ));
    }

    #[test]
    #[traced_test]
    fn the_apps_verifier_verifies_sessions_and_the_span_and_event_say_so() {
        let own = app_verifier();

        let verifier = resolve(Some(&own), &[], Some(&()), &cookie_server()).expect("resolved");

        assert!(verifier.is_some());
        logs_assert(|lines: &[&str]| {
            let events: Vec<_> = lines
                .iter()
                .filter(|line| line.contains("the web listener verifies sessions"))
                .collect();
            match events.as_slice() {
                [line]
                    if line.contains("session_verifier{app=\"www\"")
                        && line.contains("__Host-session")
                        && line.contains("given_by=the app") =>
                {
                    Ok(())
                }
                _ => Err(format!(
                    "one event in the session_verifier span, got {events:?}"
                )),
            }
        });
    }

    #[test]
    #[traced_test]
    fn the_apps_verifier_is_logged_with_how_long_building_it_took() {
        let own = app_verifier();

        resolve(Some(&own), &[], Some(&()), &cookie_server()).expect("resolved");

        logs_assert(|lines: &[&str]| {
            match lines
                .iter()
                .filter(|line| line.contains("the app's session verifier is built"))
                .collect::<Vec<_>>()
                .as_slice()
            {
                [line]
                    if line.contains("elapsed=")
                        && line.contains("attached_verifiers{app=\"www\"") =>
                {
                    Ok(())
                }
                other => Err(format!(
                    "one event with `elapsed` in `attached_verifiers`, got {other:?}"
                )),
            }
        });
    }

    #[test]
    #[traced_test]
    fn an_instance_is_logged_under_the_app_the_code_named() {
        let own = app_verifier();

        session_verifier(
            Some(&own),
            &[],
            &served_as_instance(),
            Some(&()),
            &cookie_server(),
        )
        .expect("resolved");

        assert!(logs_contain("session_verifier{app=\"www\""));
    }

    #[test]
    fn a_parts_verifier_verifies_sessions() {
        let verifier = resolve(
            None,
            &[part("www::Plain", none), part("www::Sessions", nobody)],
            Some(&()),
            &cookie_server(),
        )
        .expect("resolved");

        assert!(verifier.is_some());
    }

    #[test]
    fn two_verifiers_are_refused_naming_both() {
        let own = app_verifier();

        let error = resolve(
            Some(&own),
            &[part("www::Sessions", nobody)],
            Some(&()),
            &cookie_server(),
        )
        .expect_err("two verifiers are refused");

        let Some(AppError::VerifierGivenTwice { given_by }) = error.downcast_ref::<AppError>()
        else {
            panic!("expected VerifierGivenTwice, got {error:?}");
        };
        assert_eq!(given_by, "the app, the part www::Sessions");
        assert_eq!(error.get().error_code(), "SERVE_013");
        assert_eq!(error.get().http_status_code(), 500);
    }

    #[test]
    fn a_cookie_with_no_verifier_is_unverified() {
        let error = resolve(
            None,
            &[part("www::Plain", none)],
            Some(&()),
            &cookie_server(),
        )
        .expect_err("a cookie needs a verifier");

        let Some(AppError::SessionUnverified { cookie }) = error.downcast_ref::<AppError>() else {
            panic!("expected SessionUnverified, got {error:?}");
        };
        assert_eq!(cookie, "__Host-session");
        assert_eq!(error.get().error_code(), "SERVE_012");
        assert_eq!(error.get().http_status_code(), 500);
    }

    #[test]
    fn an_app_verifier_that_fails_is_unbuilt_naming_the_app() {
        let own = failing_app_verifier();

        let error = resolve(Some(&own), &[], Some(&()), &cookie_server())
            .expect_err("the verifier cannot be built");

        let Some(AppError::VerifierUnbuilt { given_by, .. }) = error.downcast_ref::<AppError>()
        else {
            panic!("expected VerifierUnbuilt, got {error:?}");
        };
        assert_eq!(given_by, "the app");
        assert_eq!(error.get().error_code(), "SERVE_014");
        let cause = StdError::source(error.get()).expect("the cause is kept");
        assert!(cause.to_string().contains("could not be built"), "{cause}");
    }

    #[test]
    fn a_part_verifier_that_fails_is_unbuilt_naming_the_part() {
        let error = resolve(
            None,
            &[part("www::Sessions", refused)],
            Some(&()),
            &cookie_server(),
        )
        .expect_err("the verifier cannot be built");

        let Some(AppError::VerifierUnbuilt { given_by, .. }) = error.downcast_ref::<AppError>()
        else {
            panic!("expected VerifierUnbuilt, got {error:?}");
        };
        assert_eq!(given_by, "the part www::Sessions");
        assert_eq!(error.get().error_code(), "SERVE_014");
    }
}
