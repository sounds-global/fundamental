use std::future::Future;
use std::pin::Pin;
use std::time::Instant;

use fundamental_core::AnyError;
use tracing::{info, instrument};

use crate::{AppError, Served};

/// The future an app's async state build returns, its error erased.
pub(crate) type StateFuture<S> = Pin<Box<dyn Future<Output = Result<S, AnyError>> + Send>>;
/// An app's state, built at once from what it is served with.
type ReadyState<S> = Box<dyn Fn(&Served) -> Result<S, AnyError> + Send + Sync>;
/// An app's state, awaited from what it is served with.
type AwaitedState<S> = Box<dyn Fn(Served) -> StateFuture<S> + Send + Sync>;

/// How an app builds the state its pages are served over.
pub(crate) enum StateSource<S> {
    /// Built at once from what the app is served with (`App::state`).
    Ready(ReadyState<S>),
    /// Awaited from what the app is served with (`App::async_state`); it may do I/O.
    Awaited(AwaitedState<S>),
}

impl<S> StateSource<S> {
    /// The state as a check builds it: a ready state is built, an awaited one never is.
    ///
    /// An awaited state does I/O (a vault, a database), which a release check must not.
    pub(crate) fn checked(&self, served: &Served) -> Result<Option<S>, AnyError> {
        match self {
            Self::Ready(build) => build(served).map(Some),
            Self::Awaited(_) => {
                info!(
                    source = "awaited",
                    "the check leaves the app's state unbuilt, as building it does I/O"
                );
                Ok(None)
            }
        }
    }

    /// The state, built for serving from what the app is `served` with.
    ///
    /// # Errors
    /// A ready state's own error, unchanged; an awaited state's wrapped in
    /// [`AppError::StateFailed`], except a refusal of the app's vault
    /// ([`AppError::CredentialSourceUnreachable`], `SERVE_011`), which stays the start's error
    /// as it is for every other surface.
    #[instrument(skip_all, fields(source = self.kind()))]
    pub(crate) async fn build(&self, served: &Served) -> Result<S, AnyError> {
        let started = Instant::now();
        let state = match self {
            Self::Ready(build) => build(served)?,
            Self::Awaited(build) => build(served.clone()).await.map_err(refused_or_failed)?,
        };
        info!(
            elapsed = ?started.elapsed(),
            "the app's state is built"
        );
        Ok(state)
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Ready(_) => "ready",
            Self::Awaited(_) => "awaited",
        }
    }
}

/// An awaited state's `source` as the start's error: a refusal of the app's vault as it is,
/// anything else wrapped in [`AppError::StateFailed`].
fn refused_or_failed(source: AnyError) -> AnyError {
    match source.downcast_ref::<AppError>() {
        Some(AppError::CredentialSourceUnreachable { .. }) => source,
        _ => AppError::StateFailed { source }.into(),
    }
}
