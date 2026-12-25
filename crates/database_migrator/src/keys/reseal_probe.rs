//! [`ResealProbe`]: how `migrate_main!` registers a listed model for `stale` and `reseal`
//! whatever traits it has.

use std::marker::PhantomData;

/// A model `M` listed for the engine `D`, to be registered with a
/// [`ResealModels`](super::ResealModels).
///
/// `migrate_main!` asks of a listed model only its table schema, and a reseal needs its
/// repository, which a model declared without its row conversions does not have. The macro
/// cannot ask which a type is, so it calls `(&ResealProbe::<D, M>::new()).register(..)` with
/// both [`ResealThroughRepository`](super::ResealThroughRepository) and
/// [`ResealUnreadable`](super::ResealUnreadable) in scope: method lookup takes the first where
/// `M` has a repository, and the second, one reference deeper, where it has not.
#[doc(hidden)]
pub struct ResealProbe<D, M>(PhantomData<fn() -> (D, M)>);

impl<D, M> ResealProbe<D, M> {
    /// The probe for `M` on `D`.
    #[must_use]
    pub const fn new() -> Self {
        Self(PhantomData)
    }
}

impl<D, M> Default for ResealProbe<D, M> {
    fn default() -> Self {
        Self::new()
    }
}
