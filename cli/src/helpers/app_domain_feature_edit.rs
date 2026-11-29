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
            Ok(Self::plan_in(app, path, &text, web, domain, feature))
        })
        .collect()
    }

    /// What the manifest `text` of the app `app`, at `path`, lacks to ask `domain` for
    /// `feature`: in the `ssr` feature when `web`, on its dependency line otherwise.
    ///
    /// For a command that edits the same manifest more than once before writing it, each edit
    /// planned on the text the one before it [`staged`](Self::staged).
    #[expect(
        clippy::too_many_arguments,
        reason = "the same inputs `plan` reads per app, handed over by a caller that already read them"
    )]
    pub(crate) fn plan_in(
        app: &str,
        path: PathBuf,
        text: &str,
        web: bool,
        domain: &DomainCrate,
        feature: DomainCargoFeature,
    ) -> Self {
        let outcome = ask_domain_feature(text, domain.dependency_key(), web, feature);
        debug!(
            app,
            web,
            package = domain.package(),
            feature = feature.name(),
            ?outcome,
            "asked the app's domain dependency for the feature"
        );
        Self {
            app: app.to_owned(),
            path,
            feature,
            outcome,
        }
    }

    /// The manifest's text once it asks for the feature: `None` when it is left as it is.
    pub(crate) fn staged(&self) -> Option<&str> {
        match &self.outcome {
            DomainFeature::Added(manifest) => Some(manifest),
            DomainFeature::AlreadyAsked
            | DomainFeature::NotNeeded
            | DomainFeature::NoListToEdit => None,
        }
    }

    /// Writes the app's manifest when it now asks for the feature, then [reports](Self::report)
    /// the outcome.
    ///
    /// # Errors
    /// [`CliError::Io`] when the manifest cannot be written.
    #[instrument(skip_all, fields(app = %self.app, package = domain.package()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn apply(&self, domain: &DomainCrate, ui: &Ui) -> CliResult<()> {
        if let Some(manifest) = self.staged() {
            write_file(&self.path, manifest)?;
        }
        self.report(domain, ui);
        Ok(())
    }

    /// Reports the outcome, once the manifest is written by [`Self::apply`] or by the command
    /// that staged it: a manifest that now asks for the feature is reported; one with no list
    /// to ask it in is left with a warning and the feature to enable by hand.
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn report(&self, domain: &DomainCrate, ui: &Ui) {
        let app = &self.app;
        let feature = format!("{}/{}", domain.dependency_key(), self.feature.name());
        match &self.outcome {
            DomainFeature::Added(_) => {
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

    const TWO_DOMAINS: &str = "[dependencies]\ndomain_shop = { workspace = true, features = [\"server\"] }\ndomain_billing = { workspace = true, features = [\"server\"] }\n";

    #[test]
    fn an_edit_planned_on_the_text_another_staged_keeps_both() {
        let shop = ShopProject::new();
        let path = shop.path("apps/www/Cargo.toml");
        let first = AppDomainFeatureEdit::plan_in(
            "www",
            path.clone(),
            TWO_DOMAINS,
            false,
            &domain_shop(),
            DomainCargoFeature::Authz,
        );
        let staged = first.staged().expect("the first edit asks for the feature");
        let second = AppDomainFeatureEdit::plan_in(
            "www",
            path,
            staged,
            false,
            &DomainCrate::scaffolded_as("billing"),
            DomainCargoFeature::Authz,
        );
        let both = second
            .staged()
            .expect("the second edit asks for the feature");
        assert!(
            both.contains("domain_shop = { workspace = true, features = [\"authz\", \"server\"] }")
                && both.contains(
                    "domain_billing = { workspace = true, features = [\"authz\", \"server\"] }"
                ),
            "{both}"
        );
    }

    #[test]
    fn a_manifest_that_already_asks_stages_nothing() {
        let shop = ShopProject::new();
        let edit = edit_of(&shop, DomainFeature::AlreadyAsked);
        assert_eq!(edit.staged(), None);
    }

    #[test]
    fn reporting_writes_nothing_and_logs_the_ask() {
        let shop = ShopProject::new();
        let before = shop.read("apps/www/Cargo.toml");
        let edit = edit_of(&shop, DomainFeature::Added("edited\n".to_owned()));
        let ((), logs) = logged(|| edit.report(&domain_shop(), &Ui::new(true)));
        assert_eq!(shop.read("apps/www/Cargo.toml"), before);
        assert!(
            logs.contains("the app now asks the domain for the feature")
                && logs.contains("feature=\"domain_shop/events\""),
            "{logs}"
        );
    }
}
