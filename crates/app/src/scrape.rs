//! [`Scrape`]: what the admin port's `/metrics` renders.

use fundamental_core::AnyError;
use fundamental_runtime::MetricsRenderer;
use prometheus::{Encoder, IntGaugeVec, Opts, Registry, TextEncoder};
use tracing::error;

use crate::AppError;

/// The process's metrics registry and every renderer the app's parts registered, rendered as
/// one Prometheus text exposition.
pub(crate) struct Scrape {
    registry: Registry,
    renderers: Vec<MetricsRenderer>,
}

impl Scrape {
    /// The scrape of `registry` followed by each of `renderers`, in order.
    pub(crate) fn new(registry: Registry, renderers: Vec<MetricsRenderer>) -> Self {
        Self {
            registry,
            renderers,
        }
    }

    /// The registry's metrics, then each renderer's, as one exposition.
    ///
    /// A failure is logged here with its whole chain, since the admin listener only answers it.
    ///
    /// # Errors
    /// [`AppError::MetricsUnrendered`] when the registry cannot be encoded, or the error of the
    /// first renderer that fails.
    pub(crate) fn render(&self) -> Result<String, AnyError> {
        let outcome = self.rendered();
        if let Err(failure) = &outcome {
            error!(
                error_code = failure.get().error_code(),
                error = ?failure,
                "the metrics scrape failed"
            );
        }
        outcome
    }

    fn rendered(&self) -> Result<String, AnyError> {
        let mut encoded = Vec::new();
        TextEncoder::new()
            .encode(&self.registry.gather(), &mut encoded)
            .map_err(|source| AppError::MetricsUnrendered { source })?;
        let mut text =
            String::from_utf8(encoded).map_err(|source| AppError::MetricsUnrendered {
                source: prometheus::Error::Msg(source.to_string()),
            })?;
        for render in &self.renderers {
            let rendered = render()?;
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&rendered);
        }
        Ok(text)
    }
}

/// Registers the framework's `fundamental_app_info{app, version} 1` in `registry`.
///
/// # Errors
/// [`AppError::MetricsRefused`] when the registry refuses it, as it does a second time.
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
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_renderer_with_no_trailing_newline_is_kept_apart_from_the_next() {
        let first: MetricsRenderer = Arc::new(|| Ok("a_total 1".to_owned()));
        let second: MetricsRenderer = Arc::new(|| Ok("b_total 2\n".to_owned()));
        let text = Scrape::new(Registry::new(), vec![first, second])
            .render()
            .expect("both render");
        assert_eq!(text, "a_total 1\nb_total 2\n");
    }

    #[test]
    fn the_app_info_is_registered_once_per_registry() {
        let registry = Registry::new();
        register_app_info(&registry, "www", "1.0.0").expect("the first time");
        let again = register_app_info(&registry, "www", "1.0.0").expect_err("a second time");
        assert!(matches!(again, AppError::MetricsRefused { .. }));
    }
}
