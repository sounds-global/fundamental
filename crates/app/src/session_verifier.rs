use std::fmt::{self, Debug, Formatter};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fundamental_auth::{AuthError, AuthenticatedPrincipal, PrincipalVerifier};
use fundamental_core::secrets::SecretString;

/// A session verifier for an app's web listener, whatever [`PrincipalVerifier`] it wraps.
///
/// An [`AppPart`](crate::AppPart) returns one from
/// [`verifier`](crate::AppPart::verifier); the builder's [`App::verifier`](crate::App::verifier)
/// takes the verifier itself. Cloning it shares the one verifier it wraps.
///
/// ```
/// # extern crate fundamental_app;
/// # extern crate fundamental_auth;
/// use fundamental_app::SessionVerifier;
/// use fundamental_auth::{AuthError, AuthenticatedPrincipal, InvalidToken, PrincipalVerifier};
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
/// let verifier = SessionVerifier::new(Nobody);
/// # let _ = verifier;
/// ```
#[derive(Clone)]
pub struct SessionVerifier(Arc<dyn ErasedVerifier>);

impl SessionVerifier {
    /// A session verifier that verifies with `verifier`.
    #[must_use]
    pub fn new<V>(verifier: V) -> Self
    where
        V: PrincipalVerifier + Send + Sync + 'static,
    {
        Self(Arc::new(verifier))
    }
}

impl Debug for SessionVerifier {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionVerifier").finish_non_exhaustive()
    }
}

impl PrincipalVerifier for SessionVerifier {
    // An `async fn`, since the boxed future borrows `self` and `token` for one lifetime, which
    // the trait's future, generic over both, cannot name when returned as it is.
    async fn verify(&self, token: &SecretString) -> Result<AuthenticatedPrincipal, AuthError> {
        self.0.verify_boxed(token).await
    }
}

type VerifyFuture<'a> =
    Pin<Box<dyn Future<Output = Result<AuthenticatedPrincipal, AuthError>> + Send + 'a>>;

/// A [`PrincipalVerifier`] whose `verify` returns a boxed future, so it can be a trait object.
trait ErasedVerifier: Send + Sync + 'static {
    fn verify_boxed<'a>(&'a self, token: &'a SecretString) -> VerifyFuture<'a>;
}

impl<V> ErasedVerifier for V
where
    V: PrincipalVerifier + Send + Sync + 'static,
{
    fn verify_boxed<'a>(&'a self, token: &'a SecretString) -> VerifyFuture<'a> {
        Box::pin(PrincipalVerifier::verify(self, token))
    }
}

#[cfg(test)]
mod tests {
    use fundamental_auth::{InvalidToken, UserId};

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
        let verifier = SessionVerifier::new(OneSession);
        let principal = verifier
            .verify(&SecretString::new("good".to_owned()))
            .await
            .expect("a known session");
        assert_eq!(principal.user_id, UserId::new("reader-1"));
    }

    #[tokio::test]
    async fn it_refuses_what_the_verifier_it_wraps_refuses() {
        let verifier = SessionVerifier::new(OneSession);
        let refused = verifier
            .verify(&SecretString::new("forged".to_owned()))
            .await;
        assert!(
            matches!(refused, Err(AuthError::Invalid(InvalidToken::Unrecognised))),
            "{refused:?}"
        );
    }
}
