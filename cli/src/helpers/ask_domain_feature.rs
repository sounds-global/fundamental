//! [`ask_domain_feature`]: an app's manifest asking its dependency on a domain for a feature.

use crate::CliError;
use crate::helpers::{
    CrateManifest, DomainCargoFeature, DomainFeature, FeatureListEdit, FeatureListGrowth,
};

/// `manifest` asking the domain it names `key` for `feature`: in the `ssr` feature of a web
/// app, in the `features` of its dependency otherwise. The feature is inserted first in that
/// list; a manifest with no such list is left as it is.
///
/// # Errors
/// None in practice: asking a list the manifest already writes
/// ([`FeatureListGrowth::FirstInExisting`]) raises no [`CliError`].
pub(crate) fn ask_domain_feature(
    manifest: &mut CrateManifest,
    key: &str,
    web: bool,
    feature: DomainCargoFeature,
) -> Result<DomainFeature, CliError> {
    let name = feature.name();
    let growth = FeatureListGrowth::FirstInExisting;
    let edit = if web {
        manifest.ensure_crate_feature("ssr", &format!("{key}/{name}"), growth)?
    } else {
        manifest.ensure_dependency_feature(key, name, growth)?
    };
    Ok(match edit {
        FeatureListEdit::Added => DomainFeature::Added,
        FeatureListEdit::AlreadyListed => DomainFeature::AlreadyAsked,
        FeatureListEdit::NoList => DomainFeature::NoListToEdit,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const APP: &str = "[dependencies]\n\
        fundamental = { workspace = true, features = [\"app\"] }\n\
        domain_shop = { workspace = true, features = [\"server\"] }\n";

    /// `text` asking `key` for `feature`, with the manifest it then holds.
    fn asked(
        text: &str,
        key: &str,
        web: bool,
        feature: DomainCargoFeature,
    ) -> (DomainFeature, String) {
        let mut manifest =
            CrateManifest::parse(Path::new("apps/main/Cargo.toml"), text).expect("valid TOML");
        let outcome = ask_domain_feature(&mut manifest, key, web, feature).expect("asked");
        (outcome, manifest.text())
    }

    #[test]
    fn the_dependency_line_is_asked_for_the_feature() {
        assert_eq!(
            asked(APP, "domain_shop", false, DomainCargoFeature::Events),
            (
                DomainFeature::Added,
                "[dependencies]\n\
                 fundamental = { workspace = true, features = [\"app\"] }\n\
                 domain_shop = { workspace = true, features = [\"events\", \"server\"] }\n"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_web_app_is_asked_for_the_feature_in_its_server_build() {
        let web = "[features]\nssr = [\"fundamental/web\"]\n";
        assert_eq!(
            asked(web, "domain_shop", true, DomainCargoFeature::Events),
            (
                DomainFeature::Added,
                "[features]\nssr = [\"domain_shop/events\", \"fundamental/web\"]\n".to_owned()
            )
        );
    }

    #[test]
    fn a_web_app_s_server_build_is_found_below_the_rest_of_its_manifest() {
        let web = "[package]\nname = \"www\"\n\n[features]\ndefault = [\"ssr\"]\n\
                   ssr = [\"fundamental/web\"]\nhydrate = []\n";
        assert_eq!(
            asked(web, "domain_shop", true, DomainCargoFeature::Authz),
            (
                DomainFeature::Added,
                "[package]\nname = \"www\"\n\n[features]\ndefault = [\"ssr\"]\n\
                 ssr = [\"domain_shop/authz\", \"fundamental/web\"]\nhydrate = []\n"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_feature_already_asked_for_is_left_as_it_is() {
        assert_eq!(
            asked(APP, "domain_shop", false, DomainCargoFeature::Server),
            (DomainFeature::AlreadyAsked, APP.to_owned())
        );
    }

    #[test]
    fn a_manifest_that_does_not_name_the_domain_has_no_list_to_edit() {
        assert_eq!(
            asked(APP, "domain_billing", false, DomainCargoFeature::Events),
            (DomainFeature::NoListToEdit, APP.to_owned())
        );
    }

    #[test]
    fn a_dependency_line_without_features_has_no_list_to_edit() {
        let app = "[dependencies]\ndomain_shop = { workspace = true }\n";
        assert_eq!(
            asked(app, "domain_shop", false, DomainCargoFeature::Events),
            (DomainFeature::NoListToEdit, app.to_owned())
        );
    }

    #[test]
    fn a_web_app_with_no_server_build_has_no_list_to_edit() {
        let web = "[features]\nhydrate = []\n";
        assert_eq!(
            asked(web, "domain_shop", true, DomainCargoFeature::Events),
            (DomainFeature::NoListToEdit, web.to_owned())
        );
    }
}
