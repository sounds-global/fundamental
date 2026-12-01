//! [`BoxedProbe`]: a probe the app or a part built, handed to the admin surface.

use fundamental_core::{ProbeFuture, ReadinessProbe};

/// A boxed [`ReadinessProbe`], checked and named as the probe it holds.
pub(crate) struct BoxedProbe(pub(crate) Box<dyn ReadinessProbe>);

impl ReadinessProbe for BoxedProbe {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn check(&self) -> ProbeFuture<'_> {
        self.0.check()
    }
}
