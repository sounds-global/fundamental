use super::MutationFunction;
use leptos::prelude::*;

/// Creates a Leptos Action for a Fundamental action with thread-safe input and output.
///
/// The building block behind a generated mutation hook. A page gives a mounted action's generated
/// `actions::use_<name>()` hook to [`Mutation`](crate::Mutation) instead, which also makes the
/// page's queries read again after the write. See [Page data](crate#page-data).
#[doc(hidden)]
#[cfg(not(target_arch = "wasm32"))]
pub fn use_mutation<F, Args>(action_fn: F) -> Action<F::Input, F::Output>
where
    F: MutationFunction<Args> + Send + Sync + 'static,
    F::Input: Clone + Send + Sync + 'static,
    F::Output: Send + Sync + 'static,
    F::Fut: Send,
{
    Action::new(move |input: &F::Input| action_fn.invoke(input.clone()))
}

/// Creates a Leptos Action on the local executor: browser transport futures are not `Send`.
///
/// The building block behind a generated mutation hook. A page gives a mounted action's generated
/// `actions::use_<name>()` hook to [`Mutation`](crate::Mutation) instead, which also makes the
/// page's queries read again after the write. See [Page data](crate#page-data).
#[doc(hidden)]
#[cfg(target_arch = "wasm32")]
pub fn use_mutation<F, Args>(action_fn: F) -> Action<F::Input, F::Output>
where
    F: MutationFunction<Args> + Send + Sync + 'static,
    F::Input: Clone + Send + Sync + 'static,
    F::Output: Send + Sync + 'static,
{
    Action::new_local(move |input: &F::Input| action_fn.invoke(input.clone()))
}
