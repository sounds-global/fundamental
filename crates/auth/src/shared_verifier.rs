//! [`SharedVerifier`] — any [`PrincipalVerifier`], its type erased, shared by every clone.

use std::any::{Any, type_name};
use std::fmt::{self, Debug, Formatter};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fundamental_core::secrets::SecretString;
use tracing::instrument;

use crate::{AuthError, AuthenticatedPrincipal, PrincipalVerifier};

/// Any [`PrincipalVerifier`], its type erased, so one field or one return type holds whichever
/// verifier an app is given.
///
/// [`PrincipalVerifier::verify`] returns `impl Future`, so the trait cannot be a trait object;
/// this is the one object-safe view of it, its future boxed. Cloning it shares the one verifier
/// it wraps, and wrapping a `SharedVerifier` again returns it as it is rather than erasing it
/// twice.
///
/// ```
/// # extern crate fundamental_auth;
/// use fundamental_auth::{
///     AuthError, AuthenticatedPrincipal, InvalidToken, PrincipalVerifier, SharedVerifier,
/// };
/// use fundamental_core::secrets::SecretString;
///
/// /// Knows no session.
/// struct Nobody;
///
/// impl PrincipalVerifier for Nobody {
///     async fn verify(&self, _: &SecretString) -> Result<AuthenticatedPrincipal, AuthError> {
///         Err(AuthError::Invalid(InvalidToken::Unrecognised))
///     }
/// }
///
/// let verifier = SharedVerifier::new(Nobody);
/// # let _ = verifier;
/// ```
#[derive(Clone)]
pub struct SharedVerifier(Arc<dyn ErasedVerifier>);

impl SharedVerifier {
    /// A shared verifier that verifies with `verifier`; `verifier` itself when it already is one.
    #[must_use]
    pub fn new<V>(verifier: V) -> Self
    where
        V: PrincipalVerifier + Send + Sync + 'static,
    {
        match (&verifier as &dyn Any).downcast_ref::<Self>() {
            Some(shared) => shared.clone(),
            None => Self(Arc::new(verifier)),
        }
    }
}

impl Debug for SharedVerifier {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedVerifier").finish_non_exhaustive()
    }
}

impl PrincipalVerifier for SharedVerifier {
    // An `async fn`, since the boxed future borrows `self` and `token` for one lifetime, which
    // the trait's future, generic over both, cannot name when returned as it is.
    #[instrument(skip_all, fields(verifier = self.0.kind()))]
    async fn verify(&self, token: &SecretString) -> Result<AuthenticatedPrincipal, AuthError> {
        self.0.verify_boxed(token).await
    }
}

type VerifyFuture<'a> =
    Pin<Box<dyn Future<Output = Result<AuthenticatedPrincipal, AuthError>> + Send + 'a>>;

/// A [`PrincipalVerifier`] whose `verify` returns a boxed future, so it can be a trait object.
trait ErasedVerifier: Send + Sync + 'static {
    fn verify_boxed<'a>(&'a self, token: &'a SecretString) -> VerifyFuture<'a>;

    /// The wrapped verifier's type name, which tells one verifier from another in a span.
    fn kind(&self) -> &'static str;
}

impl<V> ErasedVerifier for V
where
    V: PrincipalVerifier + Send + Sync + 'static,
{
    fn verify_boxed<'a>(&'a self, token: &'a SecretString) -> VerifyFuture<'a> {
        Box::pin(PrincipalVerifier::verify(self, token))
    }

    fn kind(&self) -> &'static str {
        type_name::<V>()
    }
}

#[cfg(test)]
mod tests {
    use fundamental_observability::testing::CapturedLogs;
    use tokio::runtime::Builder;
    use tracing::subscriber::with_default;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::registry;

    use crate::{InvalidToken, UserId};

    use super::*;

    /// Knows one session, `good`, as `reader-1`.
    struct OneSession;

    impl PrincipalVerifier for OneSession {
        async fn verify(&self, token: &SecretString) -> Result<AuthenticatedPrincipal, AuthError> {
            if token.expose() == "good" {
                Ok(AuthenticatedPrincipal {
                    user_id: UserId::new("reader-1"),
                    device_id: None,
                    scopes: Vec::new(),
                    expires_at: 0,
                })
            } else {
                Err(AuthError::Invalid(InvalidToken::Unrecognised))
            }
        }
    }

    #[tokio::test]
    async fn it_verifies_with_the_verifier_it_wraps() {
        let verifier = SharedVerifier::new(OneSession);
        let principal = verifier
            .verify(&SecretString::new("good".to_owned()))
            .await
            .expect("a known session");
        assert_eq!(principal.user_id, UserId::new("reader-1"));
    }

    #[tokio::test]
    async fn it_refuses_what_the_verifier_it_wraps_refuses() {
        let verifier = SharedVerifier::new(OneSession);
        let refused = verifier
            .verify(&SecretString::new("forged".to_owned()))
            .await;
        assert!(
            matches!(refused, Err(AuthError::Invalid(InvalidToken::Unrecognised))),
            "{refused:?}"
        );
    }

    #[test]
    fn wrapping_a_shared_verifier_again_shares_the_same_verifier() {
        let shared = SharedVerifier::new(OneSession);
        let again = SharedVerifier::new(shared.clone());
        assert!(Arc::ptr_eq(&shared.0, &again.0));
    }

    #[test]
    fn verifying_runs_in_a_span_naming_the_verifier_and_never_the_token() {
        let captured = CapturedLogs::default();
        let subscriber = registry().with(captured.layer());
        let verifier = SharedVerifier::new(OneSession);
        let token = SecretString::new("good".to_owned());

        let verified = with_default(subscriber, || {
            Builder::new_current_thread()
                .build()
                .expect("a runtime")
                .block_on(verifier.verify(&token))
        });

        verified.expect("a known session");
        let text = captured.text();
        assert!(text.contains("verify{verifier="), "{text}");
        assert!(text.contains("OneSession"), "{text}");
        assert!(!text.contains("good"), "the token is in the log: {text}");
    }
}
