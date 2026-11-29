//! [`AppDomainFeatureEdit`]: an app manifest's staged edit asking its domain for a feature.

use std::fs;
use std::path::PathBuf;

use tracing::{debug, info, instrument, warn};

use crate::helpers::{
    DomainCargoFeature, DomainCrate, DomainFeature, Manifest, Project, ask_domain_feature,
    write_file,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, Surface};

/// One app manifest's staged edit asking its dependency on a domain for a feature, for an app a
/// generated item is wired into, decided before anything is written.
#[derive(Debug)]
pub(crate) struct AppDomainFeatureEdit {
    app: String,
    path: PathBuf,
    feature: DomainCargoFeature,
    outcome: DomainFeature,
}

impl AppDomainFeatureEdit {
    /// What each of `apps` lacks to ask `domain` for `feature`: in the `ssr` feature of a web
    /// app, on its dependency line otherwise.
    ///
    /// # Errors
    /// [`CliError::Io`] when `fun.toml` or an app's `Cargo.toml` cannot be read.
    #[instrument(
        skip_all,
        fields(package = domain.package(), feature = feature.name()),
        err(Debug)
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn plan<'a>(
        project: &Project,
        domain: &DomainCrate,
        apps: impl Iterator<Item = &'a str>,
        feature: DomainCargoFeature,
    ) -> CliResult<Vec<Self>> {
        let manifest = Manifest::load(&project.manifest_path())?;
        apps.map(|app| {
            let web = manifest.has_surface(app, Surface::Web);
            let path = project.app_dir(app).join("Cargo.toml");
            let text = fs::read_to_string(&path).map_err(|e| CliError::Io {
                path: path.display().to_string(),
                reason: e.to_string(),
            })?;
            let outcome = ask_domain_feature(&text, domain.dependency_key(), web, feature);
            debug!(
                app,
                web,
                ?outcome,
                "asked the app's domain dependency for the feature"
            );
            Ok(Self {
                app: app.to_owned(),
                path,
                feature,
                outcome,
            })
        })
        .collect()
    }

    /// Writes the app's manifest when it now asks for the feature, reporting it; one with no
    /// list to ask it in is left with a warning and the feature to enable by hand.
    ///
    /// # Errors
    /// [`CliError::Io`] when the manifest cannot be written.
    #[instrument(skip_all, fields(app = %self.app, package = domain.package()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn apply(&self, domain: &DomainCrate, ui: &Ui) -> CliResult<()> {
        let app = &self.app;
        let feature = format!("{}/{}", domain.dependency_key(), self.feature.name());
        match &self.outcome {
            DomainFeature::Added(manifest) => {
                write_file(&self.path, manifest)?;
                info!(app, feature, "the app now asks the domain for the feature");
                ui.status(format!("asked for `{feature}` in apps/{app}/Cargo.toml"));
            }
            DomainFeature::AlreadyAsked => {
                debug!(
                    app,
                    feature, "the app already asks the domain for the feature"
                );
            }
            DomainFeature::NotNeeded => {
                // `ask_domain_feature` is always asked for a feature, so it never answers this;
                // logged as what it would mean rather than as an edit already made.
                debug!(
                    app,
                    feature, "the app's dependency on the domain needs no feature; left as it is"
                );
            }
            DomainFeature::NoListToEdit => {
                warn!(
                    app,
                    feature,
                    "the app manifest has no feature list to ask the domain for the feature in; left to enable by hand"
                );
                ui.status(format!(
                    "{} apps/{app}/Cargo.toml was not edited: it has no feature list for the domain. Enable `{feature}` there by hand",
                    ui.warn("warning:"),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::{ShopProject, logged};

    /// The staged edit of `www`'s manifest in `shop` asking for `events`, with `outcome`.
    fn edit_of(shop: &ShopProject, outcome: DomainFeature) -> AppDomainFeatureEdit {
        AppDomainFeatureEdit {
            app: "www".to_owned(),
            path: shop.path("apps/www/Cargo.toml"),
            feature: DomainCargoFeature::Events,
            outcome,
        }
    }

    fn domain_shop() -> DomainCrate {
        DomainCrate::scaffolded_as("shop")
    }

    #[test]
    fn a_manifest_with_no_list_to_ask_in_is_left_as_it_was() {
        let shop = ShopProject::new();
        let before = shop.read("apps/www/Cargo.toml");
        edit_of(&shop, DomainFeature::NoListToEdit)
            .apply(&domain_shop(), &Ui::new(true))
            .expect("nothing to write");
        assert_eq!(shop.read("apps/www/Cargo.toml"), before);
    }

    #[test]
    fn a_manifest_with_no_list_to_ask_in_is_a_warning_naming_the_app_and_the_feature() {
        let shop = ShopProject::new();
        let edit = edit_of(&shop, DomainFeature::NoListToEdit);
        let (applied, logs) = logged(|| edit.apply(&domain_shop(), &Ui::new(true)));
        applied.expect("nothing to write");
        assert!(
            logs.contains("WARN")
                && logs.contains("no feature list to ask the domain for the feature in")
                && logs.contains("app=\"www\"")
                && logs.contains("feature=\"domain_shop/events\""),
            "{logs}"
        );
    }

    #[test]
    fn a_manifest_that_now_asks_for_the_feature_is_written() {
        let shop = ShopProject::new();
        let asked = "domain_shop = { workspace = true, features = [\"events\"] }\n".to_owned();
        edit_of(&shop, DomainFeature::Added(asked.clone()))
            .apply(&domain_shop(), &Ui::new(true))
            .expect("written");
        assert_eq!(shop.read("apps/www/Cargo.toml"), asked);
    }

    #[test]
    fn planning_reads_each_app_named_and_asks_for_the_feature_named() {
        let shop = ShopProject::new();
        let edits = AppDomainFeatureEdit::plan(
            shop.project(),
            &domain_shop(),
            ["www"].into_iter(),
            DomainCargoFeature::Authz,
        )
        .expect("planned");
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].feature, DomainCargoFeature::Authz);
    }
}
