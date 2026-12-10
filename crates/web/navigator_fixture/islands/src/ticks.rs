//! [`Ticks`], a count the whole page shares, which an island's effect can read.

use fundamental::web::prelude::*;

/// A count the whole page shares, provided by the bundle's hydration set-up beneath the root
/// owner, so it lives outside every island: one island ticks it, another's effect reads it.
#[derive(Clone, Copy)]
pub struct Ticks(RwSignal<u32>);

impl Ticks {
    /// Provides a count from zero in the current owner.
    pub fn provide() {
        provide_context(Self(RwSignal::new(0)));
    }

    /// The count in context; none on the server, where no hydration set-up runs.
    #[must_use]
    pub fn current() -> Option<Self> {
        use_context()
    }

    /// The count, tracked.
    #[must_use]
    pub fn get(self) -> u32 {
        self.0.get()
    }

    /// Counts one more.
    pub fn tick(self) {
        self.0.update(|count| *count += 1);
    }
}
