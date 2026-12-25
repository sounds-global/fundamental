//! [`UnconnectedBackend`]: the [`Backend`] of a pool made to check a configuration.

use async_trait::async_trait;

use crate::{
    Backend, BackendTransaction, BeginOptions, TransactionKind, TypeqlError, TypeqlResult,
};

/// A database that was never connected to: every transaction and every question is refused.
///
/// What [`TypeqlConnections::unconnected`](crate::TypeqlConnections::unconnected) builds its
/// pools over, so a configuration check hands out the pools a start would, and nothing a check
/// builds from them reaches a server.
#[derive(Debug)]
pub(crate) struct UnconnectedBackend {
    database: String,
}

impl UnconnectedBackend {
    /// The backend standing for `database`.
    pub(crate) fn new(database: &str) -> Self {
        Self {
            database: database.to_owned(),
        }
    }

    fn refusal(&self) -> TypeqlError {
        TypeqlError::Connection {
            detail: format!(
                "the pool of `{}` was made to check a configuration and connects to nothing",
                self.database
            ),
        }
    }
}

#[async_trait]
impl Backend for UnconnectedBackend {
    async fn begin(
        &self,
        _kind: TransactionKind,
        _options: &BeginOptions,
    ) -> TypeqlResult<Box<dyn BackendTransaction>> {
        Err(self.refusal())
    }

    async fn ping(&self) -> TypeqlResult<()> {
        Err(self.refusal())
    }

    async fn schema(&self) -> TypeqlResult<String> {
        Err(self.refusal())
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;

    use super::*;

    #[tokio::test]
    async fn every_question_is_refused_as_a_connection_that_is_not_there() {
        let backend = UnconnectedBackend::new("library");

        let begun = backend
            .begin(TransactionKind::Read, &BeginOptions::default())
            .await
            .err()
            .expect("no transaction");
        let pinged = backend.ping().await.expect_err("no answer");
        let schema = backend.schema().await.expect_err("no schema");

        for refused in [begun, pinged, schema] {
            assert_eq!(refused.error_code(), "TYPEQL_008", "{refused:?}");
            assert!(format!("{refused:?}").contains("library"), "{refused:?}");
        }
    }
}
