//! [`service_error`]: a service's reply error as the CLI's own error.

use fundamental::authz::service::RpcError;

use crate::CliError;

/// Keeps the service's own stable code: a backend failure is surfaced, never a silent deny.
pub(crate) fn service_error(error: RpcError) -> CliError {
    CliError::AuthzServiceError {
        code: error.code,
        message: error.message,
    }
}
