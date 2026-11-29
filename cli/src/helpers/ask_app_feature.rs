//! [`ask_app_feature`]: an app's manifest asking one of its dependencies for a feature.

use tracing::{debug, instrument};

use crate::CliError;
use crate::helpers::{CrateManifest, FeatureListEdit, FeatureListGrowth};

/// `manifest`, an app's, asking its dependency `key` for `feature`: in the server build of a web
/// app, as the entry `<key>/<feature>` of its `ssr` crate feature, and in the `features` of the
/// dependency otherwise. The dependency is `fundamental` or one of the app's domains; `growth`
/// says where the feature goes and what becomes of a list that is not there.
///
/// # Errors
/// With [`FeatureListGrowth::Appended`] only, [`CliError::TomlParse`] as
/// [`CrateManifest::ensure_crate_feature`] and [`CrateManifest::ensure_dependency_feature`]
/// refuse a manifest: a `features` or `dependencies` entry that is not a table, or no `key`
/// dependency to ask.
#[instrument(skip(manifest), err(Debug))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span and each tracing event's expansion are counted"
)]
pub(crate) fn ask_app_feature(
    manifest: &mut CrateManifest,
    key: &str,
    feature: &str,
    web: bool,
    growth: FeatureListGrowth,
) -> Result<FeatureListEdit, CliError> {
    if web {
        let entry = format!("{key}/{feature}");
        debug!(
            web,
            entry = entry.as_str(),
            "a web app: asking in its server build, the `ssr` crate feature"
        );
        manifest.ensure_crate_feature("ssr", &entry, growth)
    } else {
        debug!(web, key, "asking in the dependency's own `features`");
        manifest.ensure_dependency_feature(key, feature, growth)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::helpers::logged;

    const APP: &str = "[dependencies]\n\
        fundamental = { workspace = true, features = [\"app\"] }\n\
        domain_shop = { workspace = true, features = [\"server\"] }\n";

    /// `text` asking `key` for `feature` first in an existing list, with the manifest it then
    /// holds.
    fn asked(text: &str, key: &str, feature: &str, web: bool) -> (FeatureListEdit, String) {
        let mut manifest =
            CrateManifest::parse(Path::new("apps/main/Cargo.toml"), text).expect("valid TOML");
        let outcome = ask_app_feature(
            &mut manifest,
            key,
            feature,
            web,
            FeatureListGrowth::FirstInExisting,
        )
        .expect("asking an existing list never fails");
        (outcome, manifest.text())
    }

    #[test]
    fn the_dependency_line_is_asked_for_the_feature() {
        assert_eq!(
            asked(APP, "domain_shop", "events", false),
            (
                FeatureListEdit::Added,
                "[dependencies]\n\
                 fundamental = { workspace = true, features = [\"app\"] }\n\
                 domain_shop = { workspace = true, features = [\"events\", \"server\"] }\n"
                    .to_owned()
            )
        );
    }

    #[test]
    fn fundamental_is_asked_on_its_own_dependency_line() {
        assert_eq!(
            asked(APP, "fundamental", "ws", false),
            (
                FeatureListEdit::Added,
                "[dependencies]\n\
                 fundamental = { workspace = true, features = [\"ws\", \"app\"] }\n\
                 domain_shop = { workspace = true, features = [\"server\"] }\n"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_web_app_is_asked_for_the_feature_in_its_server_build() {
        let web = "[features]\nssr = [\"fundamental/web\"]\n";
        assert_eq!(
            asked(web, "domain_shop", "events", true),
            (
                FeatureListEdit::Added,
                "[features]\nssr = [\"domain_shop/events\", \"fundamental/web\"]\n".to_owned()
            )
        );
    }

    #[test]
    fn a_web_app_s_server_build_is_found_below_the_rest_of_its_manifest() {
        let web = "[package]\nname = \"www\"\n\n[features]\ndefault = [\"ssr\"]\n\
                   ssr = [\"fundamental/web\"]\nhydrate = []\n";
        assert_eq!(
            asked(web, "domain_shop", "authz", true),
            (
                FeatureListEdit::Added,
                "[package]\nname = \"www\"\n\n[features]\ndefault = [\"ssr\"]\n\
                 ssr = [\"domain_shop/authz\", \"fundamental/web\"]\nhydrate = []\n"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_feature_already_asked_for_is_left_as_it_is() {
        assert_eq!(
            asked(APP, "domain_shop", "server", false),
            (FeatureListEdit::AlreadyListed, APP.to_owned())
        );
    }

    #[test]
    fn a_manifest_that_does_not_name_the_dependency_has_no_list() {
        assert_eq!(
            asked(APP, "domain_billing", "events", false),
            (FeatureListEdit::NoList, APP.to_owned())
        );
    }

    #[test]
    fn a_dependency_line_without_features_has_no_list() {
        let app = "[dependencies]\ndomain_shop = { workspace = true }\n";
        assert_eq!(
            asked(app, "domain_shop", "events", false),
            (FeatureListEdit::NoList, app.to_owned())
        );
    }

    #[test]
    fn a_web_app_with_no_server_build_has_no_list() {
        let web = "[features]\nhydrate = []\n";
        assert_eq!(
            asked(web, "domain_shop", "events", true),
            (FeatureListEdit::NoList, web.to_owned())
        );
    }

    #[test]
    fn a_web_ask_logs_its_inputs_and_the_server_build_it_goes_through() {
        let web = "[features]\nssr = [\"fundamental/web\"]\n";
        let (_asked, logs) = logged(|| asked(web, "domain_shop", "events", true));
        assert!(
            logs.contains("ask_app_feature")
                && logs.contains("key=\"domain_shop\"")
                && logs.contains("feature=\"events\"")
                && logs.contains("web=true")
                && logs.contains("growth=FirstInExisting")
                && logs.contains("server build"),
            "{logs}"
        );
    }

    #[test]
    fn an_ask_of_a_non_web_app_logs_that_it_goes_through_the_dependency_line() {
        let (_asked, logs) = logged(|| asked(APP, "domain_shop", "events", false));
        assert!(
            logs.contains("web=false") && logs.contains("dependency's own `features`"),
            "{logs}"
        );
    }

    #[test]
    fn an_appended_ask_goes_last_and_writes_a_missing_server_build() {
        let mut manifest = CrateManifest::parse(
            Path::new("apps/www/Cargo.toml"),
            "[features]\nhydrate = []\n",
        )
        .expect("valid TOML");
        let outcome = ask_app_feature(
            &mut manifest,
            "fundamental",
            "authz",
            true,
            FeatureListGrowth::Appended,
        )
        .expect("appended");
        assert_eq!(outcome, FeatureListEdit::Added);
        assert!(
            manifest.text().contains("ssr = [\"fundamental/authz\"]"),
            "{}",
            manifest.text()
        );
    }

    #[test]
    fn an_appended_ask_of_a_dependency_the_app_does_not_take_is_refused() {
        use fundamental::core::Error as _;

        let mut manifest =
            CrateManifest::parse(Path::new("apps/main/Cargo.toml"), "[dependencies]\n")
                .expect("valid TOML");
        let error = ask_app_feature(
            &mut manifest,
            "fundamental",
            "authz",
            false,
            FeatureListGrowth::Appended,
        )
        .expect_err("no fundamental to ask");
        assert!(
            matches!(&error, CliError::TomlParse { reason, .. } if reason.contains("no `fundamental` dependency")),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_011");
    }
}
