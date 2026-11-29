//! [`ScaffoldedContents`]: what the domain `fun new` writes from memory holds, and its files.

use std::borrow::Cow;

#[cfg(doc)]
use crate::commands::scaffold::ProjectPlan;
use crate::helpers::{DomainContent, DomainModule, WorkerSample};

/// What the domain `fun new` and `fun add domain` write from memory is set up for, each once, in
/// module order, with whether its `events` module holds the worker's sample message.
///
/// Made by [`WorkerSample::scaffold`], the one call that decides both, so the contents the plan's
/// review lists and the files the generator writes later cannot disagree: [`Self::as_slice`]
/// serves the review and the manifest, [`Self::module_files`] the file write. The default holds
/// nothing and no sample, as a [`ProjectPlan`] starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ScaffoldedContents {
    contents: Vec<DomainContent>,
    sampled: bool,
}

impl ScaffoldedContents {
    /// `contents`, already in module order and each once, with the sample in `events` when
    /// `sampled`: what [`WorkerSample::scaffold`] decided.
    pub(super) const fn new(contents: Vec<DomainContent>, sampled: bool) -> Self {
        Self { contents, sampled }
    }

    /// What the domain is set up for, each once, in module order.
    pub(crate) fn as_slice(&self) -> &[DomainContent] {
        &self.contents
    }

    /// The files `module` of the domain starts with, each a file name in the module's directory
    /// with its source: the worker's sample, declared in `mod.rs`, for the `events` module of a
    /// domain that holds it; the module's stub otherwise, as [`WorkerSample`] gives them.
    pub(crate) fn module_files(
        &self,
        module: DomainModule,
    ) -> Vec<(&'static str, Cow<'static, str>)> {
        WorkerSample::scaffolded_files(module, self.sampled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_holds_nothing_and_writes_the_events_stub() {
        let contents = ScaffoldedContents::default();
        assert!(contents.as_slice().is_empty());
        assert_eq!(
            contents.module_files(DomainModule::Events),
            [("mod.rs", Cow::Borrowed(DomainModule::Events.stub()))]
        );
    }

    #[test]
    fn a_sampled_domain_writes_the_sample_into_events() {
        let contents = ScaffoldedContents::new(vec![DomainContent::Events], true);
        let names: Vec<_> = contents
            .module_files(DomainModule::Events)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["mod.rs", "hello.rs"]);
    }
}
