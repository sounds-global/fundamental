//! [`StagedDomains`]: what a command's domains lack, staged before anything is written.

use std::path::PathBuf;

use tracing::{debug, instrument};

use crate::CliError;
use crate::helpers::{DomainCrate, DomainProvision, WorkerSample};
use crate::ui::Ui;

/// The provisions a command staged for its domains, in the order chosen, with the worker's
/// sample message to write once they are applied, when the command adds a worker.
///
/// Built from the provisions alone, or by [`WorkerSample::stage`], which decides whether a
/// domain receives the sample; [`Self::apply`] keeps the order: provisions first, then the sample.
#[derive(Debug)]
pub(crate) struct StagedDomains {
    provisions: Vec<DomainProvision>,
    sample: Option<SampleWrite>,
}

/// The worker's sample message, to write into `domain`, a crate of the workspace at `root`.
#[derive(Debug)]
struct SampleWrite {
    root: PathBuf,
    domain: DomainCrate,
}

impl StagedDomains {
    /// `provisions`, then the worker's sample written into `domain` under `root`.
    pub(crate) fn sampled(
        provisions: Vec<DomainProvision>,
        root: PathBuf,
        domain: DomainCrate,
    ) -> Self {
        Self {
            provisions,
            sample: Some(SampleWrite { root, domain }),
        }
    }

    /// The provisions, in the order they are applied.
    #[cfg(test)]
    pub(crate) fn provisions(&self) -> &[DomainProvision] {
        &self.provisions
    }

    /// The domain the worker's sample message is written into, when there is one.
    pub(crate) fn sampled_domain(&self) -> Option<&DomainCrate> {
        self.sample.as_ref().map(|sample| &sample.domain)
    }

    /// Applies each provision in order, reporting it on `ui`, then writes the worker's sample
    /// message, whose `events` module the provisions have added; whether there was one is logged.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when a file cannot be read or written, which the provision or the
    /// sample write that failed logs.
    #[instrument(
        skip_all,
        fields(provisions = self.provisions.len(), sample = ?self.sampled_domain().map(DomainCrate::package))
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `tracing` span and event expand past the threshold whatever the body holds"
    )]
    pub(crate) fn apply(&self, ui: &Ui) -> Result<(), CliError> {
        for provision in &self.provisions {
            provision.apply(ui)?;
        }
        match &self.sample {
            Some(sample) => WorkerSample::write_into(&sample.root, &sample.domain, ui),
            None => {
                debug!("no worker's sample message to write");
                Ok(())
            }
        }
    }
}

impl From<Vec<DomainProvision>> for StagedDomains {
    fn from(provisions: Vec<DomainProvision>) -> Self {
        Self {
            provisions,
            sample: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::{DomainCargoFeature, ShopProject};

    #[test]
    fn provisions_alone_write_no_sample() {
        let shop = ShopProject::new();
        let domains = shop.project().app_domains("www");
        let provisions = domains
            .provision(shop.project().root(), &[DomainCargoFeature::Events])
            .expect("planned");
        let staged = StagedDomains::from(provisions);
        staged.apply(&Ui::new(true)).expect("applied");
        assert!(shop.read("domain/shop/Cargo.toml").contains("events"));
        assert!(!shop.path("domain/shop/src/events/hello.rs").exists());
    }
}
