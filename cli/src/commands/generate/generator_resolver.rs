//! [`generator_resolver`]: the one place a `fun generate` run decides whether it may ask.

use console::user_attended;

use crate::commands::scaffold::{PlanResolver, ScaffoldPrompts};

/// The resolver a generator run resolves its domain, engine and serving apps through, asking with
/// `prompts`: it may ask when a person attends the run.
///
/// Every generator builds its resolver here, once, so whether a run may ask is decided in one
/// place. The spans of [`PlanResolver::domain_crate`], [`PlanResolver::slice_engine`] and
/// [`PlanResolver::serving_apps`] carry that decision as `interactive`.
pub(super) fn generator_resolver(prompts: &ScaffoldPrompts) -> PlanResolver<'_> {
    PlanResolver::new(prompts, user_attended())
}
