//! Adding a surface to the `App` an app's `lib.rs` declares, with its handlers and feature.

use tracing::instrument;

use super::SurfaceAddition;
use crate::commands::new::{ssr_gate, surface_items, surface_line};
use crate::commands::scaffold::AppSurfaces;
use crate::helpers::{
    CrateManifest, DomainFeature, FeatureListEdit, FeatureListGrowth, ask_app_feature,
};
use crate::{CliResult, Surface};

/// The line in `app()` the builder lines follow.
const APP_START: &str = "    fundamental::app!()\n";

/// `lib` with the surface added to its `App`; `None` without an `app()` built by `fundamental::app!()`.
///
/// The comments beside the new mount lists name each domain crate the app depends on.
pub(crate) fn add_surface(lib: &str, addition: &SurfaceAddition<'_>) -> Option<String> {
    let SurfaceAddition {
        kind, web, domains, ..
    } = *addition;
    let line = surface_line(kind, web)?;
    let start = lib.find("pub fn app() -> fundamental::App<")?;
    let at = start + lib[start..].find(APP_START)? + APP_START.len();
    let mut added = format!("{}{line}{}", &lib[..at], &lib[at..]);
    if kind == Surface::Api && !added[start..].contains(".state(") {
        let end = start + added[start..].find("\n}\n")?;
        added.insert_str(end, "\n        .state(|_| Ok(()))");
    }
    let web_surface = web.then_some(Surface::Web);
    let surfaces = AppSurfaces::new([kind].into_iter().chain(web_surface), domains);
    let gate = if web { ssr_gate() } else { "" };
    let items = surface_items(&surfaces, gate);
    let mut fresh = String::new();
    let mut lines = items.lines().peekable();
    while let Some(next) = lines.next() {
        let import = if next == gate.trim_end() && !gate.is_empty() {
            lines
                .peek()
                .filter(|line| line.starts_with("use "))
                .copied()
        } else {
            Some(next).filter(|line| line.starts_with("use "))
        };
        match import {
            Some(import) if added.contains(import) => {
                if next != import {
                    lines.next();
                }
            }
            _ => {
                fresh.push_str(next);
                fresh.push('\n');
            }
        }
    }
    added.push('\n');
    added.push_str(&fresh);
    Some(added)
}

/// The app crate's `manifest` asking `fundamental` for `kind`'s [feature](Surface::fundamental_feature),
/// first in its list (in `ssr` for a web app); `None` for a surface that needs none. A manifest
/// with no such list is left as it is.
///
/// # Errors
/// The [`CliError`](crate::CliError) of [`ask_app_feature()`], passed on; asking a list the
/// manifest already writes raises none.
#[instrument(level = "debug", skip(manifest), fields(kind = kind.as_str()))]
pub(crate) fn add_feature(
    manifest: &mut CrateManifest,
    kind: Surface,
    web: bool,
) -> CliResult<Option<FeatureListEdit>> {
    let Some(feature) = kind.fundamental_feature() else {
        return Ok(None);
    };
    ask_app_feature(
        manifest,
        "fundamental",
        feature,
        web,
        FeatureListGrowth::FirstInExisting,
    )
    .map(Some)
}

/// The app crate's `manifest` asking each of its domains for what the added surface serves
/// ([`Surface::domain_feature`]).
///
/// [`DomainFeature::NoListToEdit`] when the manifest does not name one of the domains in its
/// `[dependencies]` with a feature list (or, for a web app, has no `ssr` feature list): the
/// feature is then asked of none, and `manifest` is left as it was, so the hint to enable it by
/// hand holds for every domain.
///
/// # Errors
/// The [`CliError`](crate::CliError) of [`ask_app_feature()`], passed on; asking a list the
/// manifest already writes raises none.
#[instrument(
    level = "debug",
    skip_all,
    fields(
        app = addition.app,
        kind = addition.kind.as_str(),
        web = addition.web,
        domains = %addition.domains.packages()
    )
)]
pub(crate) fn add_domain_feature(
    manifest: &mut CrateManifest,
    addition: &SurfaceAddition<'_>,
) -> CliResult<DomainFeature> {
    let Some(feature) = addition.kind.domain_feature() else {
        return Ok(DomainFeature::NotNeeded);
    };
    // Staged on a copy, kept only once every domain was asked.
    let mut staged = manifest.clone();
    let mut added = false;
    for domain in addition.domains.iter() {
        let edit = ask_app_feature(
            &mut staged,
            domain.dependency_key(),
            feature.name(),
            addition.web,
            FeatureListGrowth::FirstInExisting,
        )?;
        match edit {
            FeatureListEdit::Added => added = true,
            FeatureListEdit::NoList => return Ok(DomainFeature::NoListToEdit),
            FeatureListEdit::AlreadyListed => {}
        }
    }
    if !added {
        return Ok(DomainFeature::AlreadyAsked);
    }
    *manifest = staged;
    Ok(DomainFeature::Added)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::helpers::{AppDomains, assert_span, logged};

    /// `text` as the manifest of the app `main`.
    fn parsed(text: &str) -> CrateManifest {
        CrateManifest::parse(Path::new("apps/main/Cargo.toml"), text).expect("valid TOML")
    }

    /// What [`add_domain_feature`] came to on the manifest `text`.
    fn domain_feature_of(text: &str, addition: &SurfaceAddition<'_>) -> DomainFeature {
        add_domain_feature(&mut parsed(text), addition).expect("asked")
    }

    fn shop() -> AppDomains {
        AppDomains::scaffolded_as(&["shop"])
    }

    fn shared_and_billing() -> AppDomains {
        AppDomains::scaffolded_as(&["shared", "billing"])
    }

    /// The manifest `text` [`add_domain_feature`] edited, for an addition that needs the edit.
    fn asked_of_the_domain(text: &str, addition: &SurfaceAddition<'_>) -> String {
        let mut manifest = parsed(text);
        match add_domain_feature(&mut manifest, addition).expect("asked") {
            DomainFeature::Added => manifest.text(),
            other => panic!("no feature was added: {other:?}"),
        }
    }

    /// `kind` being added to the app `main`, which depends on `domains`.
    fn adding(kind: Surface, web: bool, domains: &AppDomains) -> SurfaceAddition<'_> {
        SurfaceAddition {
            app: "main",
            kind,
            web,
            domains,
        }
    }

    const WORKER: &str = "use fundamental::nats::{NatsResult, ReceivedMessage};\n\
        use fundamental::subscribe;\n\
        use serde::{Deserialize, Serialize};\n\n\
        pub fn app() -> fundamental::App<()> {\n\
        \x20   fundamental::app!()\n\
        \x20       .worker(register_workers)\n\
        \x20       .messages(describe_messages)\n\
        }\n";

    #[test]
    fn a_surface_adds_its_one_line_after_the_app() {
        let added = add_surface(
            WORKER,
            &adding(Surface::Socket, false, &AppDomains::single()),
        )
        .expect("an app() to add to");
        assert!(
            added.contains(
                "    fundamental::app!()\n        .socket(|router| router.route(on_ping_route()))\n"
            ),
            "{added}"
        );
        assert!(added.contains("async fn on_ping("), "{added}");
        assert_eq!(
            added.matches("use fundamental::subscribe;").count(),
            1,
            "{added}"
        );
        assert_eq!(added.matches("use serde::").count(), 1, "{added}");
        syn::parse_file(&added).unwrap_or_else(|e| panic!("{e}\n{added}"));
    }

    #[test]
    fn an_api_added_to_a_worker_serves_over_a_state() {
        let added = add_surface(WORKER, &adding(Surface::Api, false, &AppDomains::single()))
            .expect("an app() to add to");
        assert!(added.contains("        .api(register_api)\n"), "{added}");
        assert!(added.contains(".state(|_| Ok(()))\n}"), "{added}");
        assert!(added.contains("fundamental::mount_actions! {}"), "{added}");
        syn::parse_file(&added).unwrap_or_else(|e| panic!("{e}\n{added}"));
    }

    #[test]
    fn a_web_apps_surface_is_gated_to_its_server_build() {
        let web = "#[cfg(feature = \"ssr\")]\npub fn app() -> fundamental::App<()> {\n    fundamental::app!()\n        .state(|_| Ok(()))\n}\n";
        let added = add_surface(web, &adding(Surface::Worker, true, &AppDomains::single()))
            .expect("an app() to add to");
        assert!(
            added.contains("#[cfg(feature = \"ssr\")]\nfundamental::mount_workers! { on_hello }"),
            "{added}"
        );
        syn::parse_file(&added).unwrap_or_else(|e| panic!("{e}\n{added}"));
    }

    #[test]
    fn a_library_with_no_app_is_left_to_its_developer() {
        assert!(
            add_surface(
                "fn main() {}\n",
                &adding(Surface::Worker, false, &AppDomains::single())
            )
            .is_none()
        );
        assert!(
            add_surface(
                WORKER,
                &adding(Surface::Native, false, &AppDomains::single())
            )
            .is_none()
        );
    }

    #[test]
    fn a_surface_asks_for_its_feature_once() {
        let app =
            "[dependencies]\nfundamental = { workspace = true, features = [\"app\", \"nats\"] }\n";
        let mut manifest = parsed(app);
        assert_eq!(
            add_feature(&mut manifest, Surface::Socket, false).expect("asked"),
            Some(FeatureListEdit::Added)
        );
        let added = manifest.text();
        assert!(
            added.contains("features = [\"ws\", \"app\", \"nats\"]"),
            "{added}"
        );
        assert_eq!(
            add_feature(&mut parsed(app), Surface::Worker, false).expect("asked"),
            Some(FeatureListEdit::AlreadyListed)
        );

        let mut web = parsed("[features]\nssr = [\"fundamental/web\", \"fundamental/app\"]\n");
        assert_eq!(
            add_feature(&mut web, Surface::Api, true).expect("asked"),
            Some(FeatureListEdit::Added)
        );
        let added = web.text();
        assert!(
            added.contains("ssr = [\"fundamental/api\", \"fundamental/web\""),
            "{added}"
        );
    }

    #[test]
    fn a_surface_that_needs_no_feature_asks_for_none() {
        let app = "[dependencies]\nfundamental = { workspace = true, features = [\"app\"] }\n";
        let mut manifest = parsed(app);
        assert_eq!(
            add_feature(&mut manifest, Surface::Native, false).expect("asked"),
            None
        );
        assert_eq!(manifest.text(), app);
    }

    #[test]
    fn a_fundamental_without_a_feature_list_is_left_as_it_is() {
        let app = "[dependencies]\nfundamental = { workspace = true }\n";
        let mut manifest = parsed(app);
        assert_eq!(
            add_feature(&mut manifest, Surface::Socket, false).expect("asked"),
            Some(FeatureListEdit::NoList)
        );
        assert_eq!(manifest.text(), app);
    }

    #[test]
    fn asking_for_a_surfaces_feature_is_a_span_naming_the_surface() {
        let mut manifest = parsed("[dependencies]\nfundamental = { workspace = true }\n");
        let (edit, logs) = logged(|| add_feature(&mut manifest, Surface::Socket, false));
        assert_eq!(edit.expect("asked"), Some(FeatureListEdit::NoList));
        assert_span(
            &logs,
            "add_feature",
            &[("web", "false"), ("kind", "\"socket\"")],
        );
    }

    #[test]
    fn a_fundamental_written_as_its_own_table_gains_the_feature() {
        let app = "[dependencies.fundamental]\nworkspace = true\nfeatures = [\"app\"]\n";
        let mut manifest = parsed(app);
        add_feature(&mut manifest, Surface::Socket, false).expect("asked");
        assert_eq!(
            manifest.text(),
            "[dependencies.fundamental]\nworkspace = true\nfeatures = [\"ws\", \"app\"]\n"
        );
    }

    const SINGLE_APP: &str = "[dependencies]\n\
        fundamental = { workspace = true, features = [\"app\", \"sql\"] }\n\
        domain = { path = \"../../domain\", features = [\"server\"] }\n";
    const SINGLE_WEB: &str = "[features]\nssr = [\"fundamental/web\", \"domain/server\"]\n";

    #[test]
    fn a_sync_surface_asks_the_single_domain_for_its_slices() {
        let added = asked_of_the_domain(
            SINGLE_APP,
            &adding(Surface::Sync, false, &AppDomains::single()),
        );
        assert!(
            added.contains(
                "domain = { path = \"../../domain\", features = [\"sync-server\", \"server\"] }"
            ),
            "{added}"
        );
    }

    #[test]
    fn a_sync_surface_asks_the_domain_once() {
        let single = AppDomains::single();
        let added = asked_of_the_domain(SINGLE_APP, &adding(Surface::Sync, false, &single));
        assert_eq!(
            domain_feature_of(&added, &adding(Surface::Sync, false, &single)),
            DomainFeature::AlreadyAsked
        );
    }

    #[test]
    fn a_surface_that_serves_no_domain_code_asks_the_domain_for_nothing() {
        let single = AppDomains::single();
        assert_eq!(
            domain_feature_of(SINGLE_APP, &adding(Surface::Socket, false, &single)),
            DomainFeature::NotNeeded
        );
    }

    #[test]
    fn a_worker_asks_each_domain_for_its_events() {
        let added = asked_of_the_domain(
            TWO_DOMAIN_APP,
            &adding(Surface::Worker, false, &shared_and_billing()),
        );
        assert!(
            added.contains(
                "domain_shared = { workspace = true, features = [\"events\", \"server\"] }\n\
                 domain_billing = { workspace = true, features = [\"events\", \"server\"] }\n"
            ),
            "{added}"
        );
    }

    #[test]
    fn a_web_apps_worker_asks_the_domain_for_its_events_in_its_server_build() {
        let web = "[features]\nssr = [\"fundamental/web\", \"domain_shop/server\"]\n";
        let added = asked_of_the_domain(web, &adding(Surface::Worker, true, &shop()));
        assert!(
            added.contains("ssr = [\"domain_shop/events\", \"fundamental/web\""),
            "{added}"
        );
    }

    #[test]
    fn a_manifest_that_does_not_name_the_domain_has_no_list_to_edit() {
        assert_eq!(
            domain_feature_of(SINGLE_APP, &adding(Surface::Sync, false, &shop())),
            DomainFeature::NoListToEdit
        );
    }

    #[test]
    fn asking_the_domains_for_a_feature_is_a_span_naming_the_app_and_its_domains() {
        let shop = shop();
        let mut manifest = parsed(SINGLE_APP);
        let (asked, logs) =
            logged(|| add_domain_feature(&mut manifest, &adding(Surface::Sync, false, &shop)));
        assert_eq!(asked.expect("asked"), DomainFeature::NoListToEdit);
        assert_span(
            &logs,
            "add_domain_feature",
            &[
                ("app", "\"main\""),
                ("kind", "\"sync\""),
                ("web", "false"),
                ("domains", "domain_shop"),
            ],
        );
    }

    #[test]
    fn a_domain_dependency_with_no_features_has_no_list_to_edit() {
        let app = "[dependencies]\ndomain_shop = { workspace = true }\n";
        assert_eq!(
            domain_feature_of(app, &adding(Surface::Sync, false, &shop())),
            DomainFeature::NoListToEdit
        );
    }

    #[test]
    fn a_web_app_with_no_server_build_list_has_no_list_to_edit() {
        let web = "[dependencies]\ndomain_shop = { workspace = true, features = [\"server\"] }\n";
        assert_eq!(
            domain_feature_of(web, &adding(Surface::Sync, true, &shop())),
            DomainFeature::NoListToEdit
        );
    }

    #[test]
    fn a_web_apps_sync_surface_asks_the_single_domain_in_its_server_build() {
        let added = asked_of_the_domain(
            SINGLE_WEB,
            &adding(Surface::Sync, true, &AppDomains::single()),
        );
        assert!(
            added.contains("ssr = [\"domain/sync-server\", \"fundamental/web\""),
            "{added}"
        );
    }

    #[test]
    fn a_sync_surface_asks_a_named_domain_for_its_slices() {
        let app = "[dependencies]\n\
                   fundamental = { workspace = true, features = [\"app\"] }\n\
                   domain_shop = { workspace = true, features = [\"server\"] }\n";
        let added = asked_of_the_domain(app, &adding(Surface::Sync, false, &shop()));
        assert!(
            added.contains(
                "domain_shop = { workspace = true, features = [\"sync-server\", \"server\"] }"
            ),
            "{added}"
        );
    }

    #[test]
    fn a_web_apps_sync_surface_asks_a_named_domain_in_its_server_build() {
        let web = "[features]\nssr = [\"fundamental/web\", \"domain_shop/server\"]\n";
        let added = asked_of_the_domain(web, &adding(Surface::Sync, true, &shop()));
        assert!(
            added.contains("ssr = [\"domain_shop/sync-server\", \"fundamental/web\""),
            "{added}"
        );
    }

    const TWO_DOMAIN_APP: &str = "[dependencies]\n\
        fundamental = { workspace = true, features = [\"app\"] }\n\
        domain_shared = { workspace = true, features = [\"server\"] }\n\
        domain_billing = { workspace = true, features = [\"server\"] }\n";

    #[test]
    fn a_sync_surface_asks_each_of_several_domains_for_its_slices() {
        let added = asked_of_the_domain(
            TWO_DOMAIN_APP,
            &adding(Surface::Sync, false, &shared_and_billing()),
        );
        assert!(
            added.contains(
                "domain_shared = { workspace = true, features = [\"sync-server\", \"server\"] }\n\
                 domain_billing = { workspace = true, features = [\"sync-server\", \"server\"] }\n"
            ),
            "{added}"
        );
    }

    #[test]
    fn a_web_apps_sync_surface_asks_each_of_several_domains_in_its_server_build() {
        let web = "[features]\nssr = [\"fundamental/web\", \"domain_shared/server\", \"domain_billing/server\"]\n";
        let added = asked_of_the_domain(web, &adding(Surface::Sync, true, &shared_and_billing()));
        assert!(
            added.contains("\"domain_shared/sync-server\"")
                && added.contains("\"domain_billing/sync-server\""),
            "{added}"
        );
    }

    #[test]
    fn a_sync_surface_asks_only_the_domain_that_was_not_asked_yet() {
        let app = "[dependencies]\n\
                   domain_shared = { workspace = true, features = [\"sync-server\", \"server\"] }\n\
                   domain_billing = { workspace = true, features = [\"server\"] }\n";
        let added = asked_of_the_domain(app, &adding(Surface::Sync, false, &shared_and_billing()));
        assert_eq!(added.matches("\"sync-server\"").count(), 2, "{added}");
    }

    #[test]
    fn one_of_several_domains_with_no_list_leaves_the_feature_asked_of_none() {
        let app = "[dependencies]\n\
                   domain_shared = { workspace = true, features = [\"server\"] }\n\
                   domain_billing = { workspace = true }\n";
        let mut manifest = parsed(app);
        assert_eq!(
            add_domain_feature(
                &mut manifest,
                &adding(Surface::Sync, false, &shared_and_billing())
            )
            .expect("asked"),
            DomainFeature::NoListToEdit
        );
        assert_eq!(manifest.text(), app);
    }

    #[test]
    fn an_added_sync_surface_names_each_of_several_domains_in_its_comments() {
        let added = add_surface(WORKER, &adding(Surface::Sync, false, &shared_and_billing()))
            .expect("an app() to add to");
        assert!(
            added.contains("`domain_shared::slices::<Slice>` or `domain_billing::slices::<Slice>`"),
            "{added}"
        );
    }

    #[test]
    fn an_added_sync_surface_names_the_apps_domain_in_its_comments() {
        let added = add_surface(WORKER, &adding(Surface::Sync, false, &shop()))
            .expect("an app() to add to");
        assert!(
            added.contains("// List each `domain_shop::slices::<Slice>` this surface serves."),
            "{added}"
        );
    }
}
