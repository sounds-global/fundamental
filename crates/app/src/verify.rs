//! [`Verify`]: how the app builds its own session verifier.

use fundamental_auth::SharedVerifier;
use fundamental_core::AnyError;

use crate::Served;

/// Builds a session verifier over the app's `served` context and its state.
pub(crate) type Verify<S> =
    Box<dyn Fn(&Served, &S) -> Result<SharedVerifier, AnyError> + Send + Sync>;
