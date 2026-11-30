//! [`register_app_info`]: the framework's own metric, naming the app a process serves.

use prometheus::{IntGaugeVec, Opts, Registry};
use tracing::instrument;

use crate::AppError;

/// Registers the framework's `fundamental_app_info{app, version} 1` in `registry`.
///
/// # Errors
/// [`AppError::MetricsRefused`] when the registry refuses it, as it does a second time.
#[instrument(skip(registry))]
pub(crate) fn register_app_info(
    registry: &Registry,
    app: &str,
    version: &str,
) -> Result<(), AppError> {
    let refused = |source| AppError::MetricsRefused { source };
    let info = IntGaugeVec::new(
        Opts::new(
            "fundamental_app_info",
            "The app this process serves and its version; always 1.",
        ),
        &["app", "version"],
    )
    .map_err(refused)?;
    info.with_label_values(&[app, version]).set(1);
    registry.register(Box::new(info)).map_err(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_info_is_registered_once_per_registry() {
        let registry = Registry::new();
        register_app_info(&registry, "www", "1.0.0").expect("the first time");
        let again = register_app_info(&registry, "www", "1.0.0").expect_err("a second time");
        assert!(matches!(again, AppError::MetricsRefused { .. }));
    }
}
