//! [`AppDomainFeatureEdit`]: an app manifest's staged edit asking its domain for a feature.

use tracing::{debug, info, instrument, warn};

use crate::helpers::{
    CrateManifest, DomainCargoFeature, DomainCrate, FeatureListEdit, FeatureListGrowth, Manifest,
    Project, ask_app_feature,
};
use crate::ui::Ui;
use crate::{CliResult, Surface};

/// One app manifest's staged edit asking its dependency on a domain for a feature, for an app a
/// generated item is wired into, decided before anything is written.
///
/// The edit is staged on a loaded [`CrateManifest`], which the command saves once, with every
/// other edit it stages on the same manifest.
#[derive(Debug)]
pub(crate) struct AppDomainFeatureEdit {
    app: String,
    feature: DomainCargoFeature,
    outcome: FeatureListEdit,
}

impl AppDomainFeatureEdit {
    /// What each of `apps` lacks to ask `domain` for `feature`: in the `ssr` feature of a web
    /// app, in its dependency's `features` otherwise. Each app's manifest is loaded and the edit
    /// staged on it, which is handed back beside the edit, unwritten.
    ///
    /// # Errors
    /// [`CliError::Manifest`](crate::CliError::Manifest) when `fun.toml` cannot be read or is
    /// refused, [`CliError::FileIo`](crate::CliError::FileIo) when an app's `Cargo.toml` cannot
    /// be read, or [`CliError::TomlSyntax`](crate::CliError::TomlSyntax) when it is not valid TOML.
    #[instrument(
        skip_all,
        fields(package = domain.package(), feature = feature.name())
    )]
    pub(crate) fn plan<'a>(
        project: &Project,
        domain: &DomainCrate,
        apps: impl Iterator<Item = &'a str>,
        feature: DomainCargoFeature,
    ) -> CliResult<Vec<(CrateManifest, Self)>> {
        let manifest = Manifest::load(&project.manifest_path())?;
        apps.map(|app| {
            let web = manifest.has_surface(app, Surface::Web);
            let mut cargo = CrateManifest::load(&project.app_dir(app).join("Cargo.toml"))?;
            let edit = Self::plan_in(app, &mut cargo, web, domain, feature)?;
            Ok((cargo, edit))
        })
        .collect()
    }

    /// Stages on `manifest`, the app `app`'s, what it lacks to ask `domain` for `feature`: in the
    /// `ssr` feature when `web`, in its dependency's `features` otherwise. The feature is
    /// inserted first in that list; a manifest with no such list is left as it is.
    ///
    /// A command that edits the same manifest more than once stages each edit on it in turn and
    /// saves it once.
    ///
    /// # Errors
    /// The [`CliError`](crate::CliError) of [`ask_app_feature()`], passed on; asking a list the
    /// manifest already writes ([`FeatureListGrowth::FirstInExisting`]) raises none.
    #[instrument(
        level = "debug",
        skip(manifest, domain, feature),
        fields(package = domain.package(), feature = feature.name())
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    pub(crate) fn plan_in(
        app: &str,
        manifest: &mut CrateManifest,
        web: bool,
        domain: &DomainCrate,
        feature: DomainCargoFeature,
    ) -> CliResult<Self> {
        let outcome = ask_app_feature(
            manifest,
            domain.dependency_key(),
            feature.name(),
            web,
            FeatureListGrowth::FirstInExisting,
        )?;
        debug!(
            app,
            web,
            package = domain.package(),
            feature = feature.name(),
            ?outcome,
            "asked the app's domain dependency for the feature"
        );
        Ok(Self {
            app: app.to_owned(),
            feature,
            outcome,
        })
    }

    /// Whether the edit changed the manifest it was staged on, which is then to be saved.
    pub(crate) fn edited(&self) -> bool {
        self.outcome == FeatureListEdit::Added
    }

    /// Saves `manifest`, the one the edit was staged on, when the edit changed it, then
    /// [reports](Self::report) the outcome.
    ///
    /// # Errors
    /// [`CliError::FileIo`](crate::CliError::FileIo) when the manifest cannot be written.
    #[instrument(skip_all, fields(app = %self.app, package = domain.package()))]
    pub(crate) fn apply(
        &self,
        manifest: &CrateManifest,
        domain: &DomainCrate,
        ui: &Ui,
    ) -> CliResult<()> {
        if self.edited() {
            manifest.save()?;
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
        match self.outcome {
            FeatureListEdit::Added => {
                info!(app, feature, "the app now asks the domain for the feature");
                ui.status(format!("asked for `{feature}` in apps/{app}/Cargo.toml"));
            }
            FeatureListEdit::AlreadyListed => {
                debug!(
                    app,
                    feature, "the app already asks the domain for the feature"
                );
            }
            FeatureListEdit::NoList => {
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
    use crate::helpers::{ShopProject, assert_span, logged};

    /// The staged edit of `www`'s manifest asking for `events`, with `outcome`.
    fn edit_of(outcome: FeatureListEdit) -> AppDomainFeatureEdit {
        AppDomainFeatureEdit {
            app: "www".to_owned(),
            feature: DomainCargoFeature::Events,
            outcome,
        }
    }

    fn domain_shop() -> DomainCrate {
        DomainCrate::scaffolded_as("shop")
    }

    /// `www`'s manifest in `shop`, loaded.
    fn www_manifest(shop: &ShopProject) -> CrateManifest {
        CrateManifest::load(&shop.path("apps/www/Cargo.toml")).expect("www's manifest")
    }

    #[test]
    fn a_manifest_with_no_list_to_ask_in_is_left_as_it_was() {
        let shop = ShopProject::new();
        let before = "[dependencies]\ndomain_shop = { workspace = true }\n";
        shop.put("apps/www/Cargo.toml", before);
        let mut manifest = www_manifest(&shop);
        let edit = AppDomainFeatureEdit::plan_in(
            "www",
            &mut manifest,
            false,
            &domain_shop(),
            DomainCargoFeature::Events,
        )
        .expect("planned");
        assert_eq!(edit.outcome, FeatureListEdit::NoList);
        edit.apply(&manifest, &domain_shop(), &Ui::new(true))
            .expect("nothing to write");
        assert_eq!(shop.read("apps/www/Cargo.toml"), before);
    }

    #[test]
    fn staging_the_ask_is_a_span_naming_the_app_the_domain_and_the_feature() {
        let shop = ShopProject::new();
        shop.put(
            "apps/www/Cargo.toml",
            "[dependencies]\ndomain_shop = { workspace = true }\n",
        );
        let mut manifest = www_manifest(&shop);
        let (edit, logs) = logged(|| {
            AppDomainFeatureEdit::plan_in(
                "www",
                &mut manifest,
                false,
                &domain_shop(),
                DomainCargoFeature::Events,
            )
        });
        assert_eq!(edit.expect("planned").outcome, FeatureListEdit::NoList);
        assert_span(
            &logs,
            "plan_in",
            &[
                ("app", "\"www\""),
                ("web", "false"),
                ("package", "\"domain_shop\""),
                ("feature", "\"events\""),
            ],
        );
    }

    #[test]
    fn a_manifest_with_no_list_to_ask_in_is_a_warning_naming_the_app_and_the_feature() {
        let shop = ShopProject::new();
        let edit = edit_of(FeatureListEdit::NoList);
        let manifest = www_manifest(&shop);
        let (applied, logs) = logged(|| edit.apply(&manifest, &domain_shop(), &Ui::new(true)));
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
        let mut manifest = www_manifest(&shop);
        let edit = AppDomainFeatureEdit::plan_in(
            "www",
            &mut manifest,
            false,
            &domain_shop(),
            DomainCargoFeature::Events,
        )
        .expect("planned");
        edit.apply(&manifest, &domain_shop(), &Ui::new(true))
            .expect("written");
        assert!(
            shop.read("apps/www/Cargo.toml").contains(
                "domain_shop = { workspace = true, features = [\"events\", \"server\"] }"
            ),
            "{}",
            shop.read("apps/www/Cargo.toml")
        );
    }

    #[test]
    fn planning_reads_each_app_named_and_stages_the_feature_named_unwritten() {
        let shop = ShopProject::new();
        let before = shop.read("apps/www/Cargo.toml");
        let edits = AppDomainFeatureEdit::plan(
            shop.project(),
            &domain_shop(),
            ["www"].into_iter(),
            DomainCargoFeature::Authz,
        )
        .expect("planned");
        assert_eq!(edits.len(), 1);
        let (manifest, edit) = &edits[0];
        assert_eq!(edit.feature, DomainCargoFeature::Authz);
        assert!(
            manifest
                .text()
                .contains("domain_shop = { workspace = true, features = [\"authz\", \"server\"] }"),
            "{}",
            manifest.text()
        );
        assert_eq!(shop.read("apps/www/Cargo.toml"), before);
    }

    const TWO_DOMAINS: &str = "[dependencies]\ndomain_shop = { workspace = true, features = [\"server\"] }\ndomain_billing = { workspace = true, features = [\"server\"] }\n";

    #[test]
    fn edits_staged_on_one_manifest_keep_both() {
        let shop = ShopProject::new();
        shop.put("apps/www/Cargo.toml", TWO_DOMAINS);
        let mut manifest = www_manifest(&shop);
        for domain in [domain_shop(), DomainCrate::scaffolded_as("billing")] {
            let edit = AppDomainFeatureEdit::plan_in(
                "www",
                &mut manifest,
                false,
                &domain,
                DomainCargoFeature::Authz,
            )
            .expect("planned");
            assert!(edit.edited());
        }
        let both = manifest.text();
        assert!(
            both.contains("domain_shop = { workspace = true, features = [\"authz\", \"server\"] }")
                && both.contains(
                    "domain_billing = { workspace = true, features = [\"authz\", \"server\"] }"
                ),
            "{both}"
        );
    }

    #[test]
    fn a_manifest_that_already_asks_is_not_edited() {
        let edit = edit_of(FeatureListEdit::AlreadyListed);
        assert!(!edit.edited());
    }

    #[test]
    fn reporting_writes_nothing_and_logs_the_ask() {
        let shop = ShopProject::new();
        let before = shop.read("apps/www/Cargo.toml");
        let edit = edit_of(FeatureListEdit::Added);
        let ((), logs) = logged(|| edit.report(&domain_shop(), &Ui::new(true)));
        assert_eq!(shop.read("apps/www/Cargo.toml"), before);
        assert!(
            logs.contains("the app now asks the domain for the feature")
                && logs.contains("feature=\"domain_shop/events\""),
            "{logs}"
        );
    }
}
