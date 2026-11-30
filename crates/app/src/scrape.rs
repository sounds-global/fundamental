//! [`Scrape`]: what the admin port's `/metrics` renders.

use fundamental_core::AnyError;
use fundamental_runtime::MetricsRenderer;
use prometheus::{Encoder, Registry, TextEncoder};
use tracing::{error, instrument};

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
    /// [`AppError::MetricsUnrendered`] when the registry cannot be encoded,
    /// [`AppError::MetricsNotText`] when it encodes as bytes that are not UTF-8, or the error of
    /// the first renderer that fails.
    #[instrument(level = "debug", skip_all, fields(renderers = self.renderers.len()))]
    pub(crate) fn render(&self) -> Result<String, AnyError> {
        self.rendered().inspect_err(logged)
    }

    fn rendered(&self) -> Result<String, AnyError> {
        let mut encoded = Vec::new();
        TextEncoder::new()
            .encode(&self.registry.gather(), &mut encoded)
            .map_err(|source| AppError::MetricsUnrendered { source })?;
        let mut text =
            String::from_utf8(encoded).map_err(|source| AppError::MetricsNotText { source })?;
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

/// Logs `failure`, the scrape's, once with its whole chain.
fn logged(failure: &AnyError) {
    error!(
        error_code = failure.get().error_code(),
        error = ?failure,
        "the metrics scrape failed"
    );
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
}
