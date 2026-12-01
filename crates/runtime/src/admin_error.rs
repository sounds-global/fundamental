//! The admin surface's typed failures ([`AdminError`]).

use fundamental_macros::Error;

/// What the admin surface answers when a probe endpoint must say no; `503` so a balancer retries elsewhere.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum AdminError {
    /// One or more readiness probes could not reach their dependency.
    #[error(
        code = "ADMIN_001",
        message = "not ready: {failed}",
        status = 503,
        retryable
    )]
    NotReady {
        /// The comma-separated names of the probes that failed.
        failed: String,
    },

    /// The process is shutting down and must not be sent new work.
    #[error(
        code = "ADMIN_002",
        message = "draining: this instance is shutting down",
        status = 503,
        retryable
    )]
    Draining,

    /// A metrics scrape arrived but no renderer was registered.
    #[error(
        code = "ADMIN_003",
        message = "metrics are not configured on this surface",
        status = 404
    )]
    MetricsUnavailable,

    /// Two readiness probes share a name, so `/ready` could not say which one failed.
    #[error(
        code = "ADMIN_004",
        message = "two readiness probes are named {probe}; give each probe its own name",
        status = 500
    )]
    ProbeNamedTwice {
        /// The name both probes give.
        probe: &'static str,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use fundamental_core::Error as _;

    #[test]
    fn a_probe_named_twice_is_admin_004() {
        let error = AdminError::ProbeNamedTwice { probe: "sql" };
        assert_eq!(error.error_code(), "ADMIN_004");
        assert_eq!(error.http_status_code(), 500);
        assert!(!error.is_retryable());
    }

    #[test]
    fn a_probe_named_twice_names_the_probe_in_its_message() {
        let error = AdminError::ProbeNamedTwice { probe: "sql" };
        assert!(error.to_string().contains("sql"));
    }
}
