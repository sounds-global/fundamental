//! [`ask_domain_feature`]: an app's manifest asking its dependency on a domain for a feature.

use crate::helpers::{DomainCargoFeature, DomainFeature};

/// `manifest` asking the domain it names `key` for `feature`: in the `ssr` feature of a web
/// app, on the dependency line otherwise.
pub(crate) fn ask_domain_feature(
    manifest: &str,
    key: &str,
    web: bool,
    feature: DomainCargoFeature,
) -> DomainFeature {
    let name = feature.name();
    let quoted = if web {
        format!("\"{key}/{name}\"")
    } else {
        format!("\"{name}\"")
    };
    let Some((at, end)) = domain_feature_list(manifest, key, web) else {
        return DomainFeature::NoListToEdit;
    };
    if manifest[at..end].contains(&quoted) {
        return DomainFeature::AlreadyAsked;
    }
    DomainFeature::Added(format!("{}{quoted}, {}", &manifest[..at], &manifest[at..]))
}

/// Where the entries of the list that asks the domain `key` for features start and end: the
/// `ssr` feature of a web app, the `features` of the dependency line otherwise.
fn domain_feature_list(manifest: &str, key: &str, web: bool) -> Option<(usize, usize)> {
    let (start, list) = if web {
        (0, "ssr = [")
    } else {
        let dependency = format!("{key} = {{");
        let line = manifest
            .find(&format!("\n{dependency}"))
            .map(|at| at + 1)
            .or_else(|| manifest.starts_with(&dependency).then_some(0))?;
        (line, "features = [")
    };
    let line_end = start
        + manifest[start..]
            .find('\n')
            .unwrap_or(manifest.len() - start);
    let at = start + manifest[start..line_end].find(list)? + list.len();
    let end = at + manifest[at..line_end].find(']')?;
    Some((at, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "fundamental = { workspace = true, features = [\"app\"] }\n\
        domain_shop = { workspace = true, features = [\"server\"] }\n";

    #[test]
    fn the_dependency_line_is_asked_for_the_feature() {
        assert_eq!(
            ask_domain_feature(APP, "domain_shop", false, DomainCargoFeature::Events),
            DomainFeature::Added(
                "fundamental = { workspace = true, features = [\"app\"] }\n\
                 domain_shop = { workspace = true, features = [\"events\", \"server\"] }\n"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_web_app_is_asked_for_the_feature_in_its_server_build() {
        let web = "ssr = [\"fundamental/web\"]\n";
        assert_eq!(
            ask_domain_feature(web, "domain_shop", true, DomainCargoFeature::Events),
            DomainFeature::Added(
                "ssr = [\"domain_shop/events\", \"fundamental/web\"]\n".to_owned()
            )
        );
    }

    #[test]
    fn a_feature_already_asked_for_is_left_as_it_is() {
        assert_eq!(
            ask_domain_feature(APP, "domain_shop", false, DomainCargoFeature::Server),
            DomainFeature::AlreadyAsked
        );
    }

    #[test]
    fn a_manifest_that_does_not_name_the_domain_has_no_list_to_edit() {
        assert_eq!(
            ask_domain_feature(APP, "domain_billing", false, DomainCargoFeature::Events),
            DomainFeature::NoListToEdit
        );
    }

    #[test]
    fn a_dependency_line_without_features_has_no_list_to_edit() {
        let app = "domain_shop = { workspace = true }\n";
        assert_eq!(
            ask_domain_feature(app, "domain_shop", false, DomainCargoFeature::Events),
            DomainFeature::NoListToEdit
        );
    }

    #[test]
    fn a_dependency_named_on_the_first_line_is_found() {
        let app = "domain_shop = { workspace = true, features = [\"server\"] }\n";
        assert_eq!(
            ask_domain_feature(app, "domain_shop", false, DomainCargoFeature::Events),
            DomainFeature::Added(
                "domain_shop = { workspace = true, features = [\"events\", \"server\"] }\n"
                    .to_owned()
            )
        );
    }
}
