//! Who is signed in to the fixture app: a reader whose session cookie names a known reader.

use fundamental::auth::{
    AuthError, AuthenticatedPrincipal, InvalidToken, PrincipalVerifier, UserId,
};
use fundamental::core::secrets::SecretString;

/// The cookie a reader's session travels in. A test starts a session by setting it to
/// [`READER`] and ends it by removing it.
///
/// It carries no `__Host-` prefix: the fixture is served over plain `http`, where a browser keeps
/// no such cookie.
pub const SESSION_COOKIE: &str = "session";

/// The one reader the fixture knows: a session cookie with this value is signed in.
pub const READER: &str = "ada";

/// Signs in a request whose session cookie holds [`READER`]; any other value is no session.
pub(crate) struct Sessions;

impl PrincipalVerifier for Sessions {
    async fn verify(&self, token: &SecretString) -> Result<AuthenticatedPrincipal, AuthError> {
        if token.expose().as_str() == READER {
            Ok(AuthenticatedPrincipal {
                user_id: UserId::new(READER),
                device_id: None,
                scopes: Vec::new(),
                expires_at: 0,
            })
        } else {
            Err(AuthError::Invalid(InvalidToken::Unrecognised))
        }
    }
}
