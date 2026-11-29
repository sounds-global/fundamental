//! Adding a surface to the `App` an app's `lib.rs` declares, with its handlers and feature.

use std::path::PathBuf;

use super::{DomainFeature, SurfaceAddition};
use crate::Surface;
use crate::commands::new::{ssr_gate, surface_items, surface_line};
use crate::commands::scaffold::ProjectPlan;
use crate::helpers::DomainCargoFeature;

/// The line in `app()` the builder lines follow.
const APP_START: &str = "    fundamental::app!()\n";

/// `lib` with the surface added to its `App`; `None` without an `app()` built by `fundamental::app!()`.
///
/// The comments beside the new mount lists name each domain crate the app depends on.
pub(crate) fn add_surface(lib: &str, addition: &SurfaceAddition<'_>) -> Option<String> {
    let SurfaceAddition {
        app,
        kind,
        web,
        domains,
    } = *addition;
    let line = surface_line(kind, web)?;
    let start = lib.find("pub fn app() -> fundamental::App<")?;
    let at = start + lib[start..].find(APP_START)? + APP_START.len();
    let mut added = format!("{}{line}{}", &lib[..at], &lib[at..]);
    if kind == Surface::Api && !added[start..].contains(".state(") {
        let end = start + added[start..].find("\n}\n")?;
        added.insert_str(end, "\n        .state(|_| Ok(()))");
    }
    let mut surfaces = vec![kind];
    if web {
        surfaces.push(Surface::Web);
    }
    let plan = ProjectPlan::new(app, PathBuf::from(app), &surfaces, domains.clone()).with_app(app);
    let gate = if web { ssr_gate() } else { "" };
    let items = surface_items(&plan, gate);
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

/// The app crate's manifest asking `fundamental` for `kind`'s feature (in `ssr` for a web app).
pub(crate) fn add_feature(manifest: &str, kind: Surface, web: bool) -> Option<String> {
    let feature = match kind {
        Surface::Worker => "nats",
        Surface::Socket => "ws",
        Surface::Api => "api",
        Surface::Sync => "sync_server",
        Surface::Web | Surface::Native => return None,
    };
    let (list, quoted) = if web {
        ("ssr = [", format!("\"fundamental/{feature}\""))
    } else {
        (
            "fundamental = { workspace = true, features = [",
            format!("\"{feature}\""),
        )
    };
    let at = manifest.find(list)? + list.len();
    let end = at + manifest[at..].find(']')?;
    if manifest[at..end].contains(&quoted) {
        return None;
    }
    Some(format!("{}{quoted}, {}", &manifest[..at], &manifest[at..]))
}

/// The feature an added `kind` of surface asks of each of the app's domains: `sync-server` for
/// the slices a sync surface serves, `events` for the messages a worker subscribes to; `None`
/// for a surface that asks none.
pub(crate) const fn domain_feature_of(kind: Surface) -> Option<DomainCargoFeature> {
    match kind {
        Surface::Sync => Some(DomainCargoFeature::SyncServer),
        Surface::Worker => Some(DomainCargoFeature::Events),
        Surface::Api | Surface::Socket | Surface::Web | Surface::Native => None,
    }
}

/// The app crate's manifest asking each of its domains for what the added surface serves
/// ([`domain_feature_of`]).
///
/// [`DomainFeature::NoListToEdit`] when the manifest does not name one of the domains in its
/// `[dependencies]` with a feature list (or, for a web app, has no `ssr` feature list): the
/// feature is then asked of none, so the hint to enable it by hand holds for every domain.
pub(crate) fn add_domain_feature(manifest: &str, addition: &SurfaceAddition<'_>) -> DomainFeature {
    let Some(feature) = domain_feature_of(addition.kind) else {
        return DomainFeature::NotNeeded;
    };
    let mut edited: Option<String> = None;
    for domain in addition.domains.iter() {
        let so_far = edited.as_deref().unwrap_or(manifest);
        match ask_domain_feature(so_far, domain.dependency_key(), addition.web, feature) {
            DomainFeature::Added(next) => edited = Some(next),
            DomainFeature::NoListToEdit => return DomainFeature::NoListToEdit,
            DomainFeature::AlreadyAsked | DomainFeature::NotNeeded => {}
        }
    }
    edited.map_or(DomainFeature::AlreadyAsked, DomainFeature::Added)
}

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
    use crate::helpers::AppDomains;

    fn shop() -> AppDomains {
        AppDomains::scaffolded_as(&["shop"])
    }

    fn shared_and_billing() -> AppDomains {
        AppDomains::scaffolded_as(&["shared", "billing"])
    }

    /// The manifest [`add_domain_feature`] edited, for an addition that needs the edit.
    fn asked_of_the_domain(manifest: &str, addition: &SurfaceAddition<'_>) -> String {
        match add_domain_feature(manifest, addition) {
            DomainFeature::Added(manifest) => manifest,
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
        let app = "fundamental = { workspace = true, features = [\"app\", \"nats\"] }\n";
        let added = add_feature(app, Surface::Socket, false).expect("a list to add to");
        assert!(
            added.contains("features = [\"ws\", \"app\", \"nats\"]"),
            "{added}"
        );
        assert!(add_feature(app, Surface::Worker, false).is_none());

        let web = "ssr = [\"fundamental/web\", \"fundamental/app\"]\n";
        let added = add_feature(web, Surface::Api, true).expect("a list to add to");
        assert!(
            added.contains("ssr = [\"fundamental/api\", \"fundamental/web\""),
            "{added}"
        );
    }

    const SINGLE_APP: &str = "fundamental = { workspace = true, features = [\"app\", \"sql\"] }\n\
        domain = { path = \"../../domain\", features = [\"server\"] }\n";
    const SINGLE_WEB: &str = "ssr = [\"fundamental/web\", \"domain/server\"]\n";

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
            add_domain_feature(&added, &adding(Surface::Sync, false, &single)),
            DomainFeature::AlreadyAsked
        );
    }

    #[test]
    fn a_surface_that_serves_no_domain_code_asks_the_domain_for_nothing() {
        let single = AppDomains::single();
        assert_eq!(
            add_domain_feature(SINGLE_APP, &adding(Surface::Socket, false, &single)),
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
        let web = "ssr = [\"fundamental/web\", \"domain_shop/server\"]\n";
        let added = asked_of_the_domain(web, &adding(Surface::Worker, true, &shop()));
        assert!(
            added.contains("ssr = [\"domain_shop/events\", \"fundamental/web\""),
            "{added}"
        );
    }

    #[test]
    fn a_manifest_that_does_not_name_the_domain_has_no_list_to_edit() {
        assert_eq!(
            add_domain_feature(SINGLE_APP, &adding(Surface::Sync, false, &shop())),
            DomainFeature::NoListToEdit
        );
    }

    #[test]
    fn a_domain_dependency_with_no_features_has_no_list_to_edit() {
        let app = "domain_shop = { workspace = true }\n";
        assert_eq!(
            add_domain_feature(app, &adding(Surface::Sync, false, &shop())),
            DomainFeature::NoListToEdit
        );
    }

    #[test]
    fn a_web_app_with_no_server_build_list_has_no_list_to_edit() {
        let web = "domain_shop = { workspace = true, features = [\"server\"] }\n";
        assert_eq!(
            add_domain_feature(web, &adding(Surface::Sync, true, &shop())),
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
        let app = "fundamental = { workspace = true, features = [\"app\"] }\n\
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
        let web = "ssr = [\"fundamental/web\", \"domain_shop/server\"]\n";
        let added = asked_of_the_domain(web, &adding(Surface::Sync, true, &shop()));
        assert!(
            added.contains("ssr = [\"domain_shop/sync-server\", \"fundamental/web\""),
            "{added}"
        );
    }

    const TWO_DOMAIN_APP: &str = "fundamental = { workspace = true, features = [\"app\"] }\n\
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
        let web =
            "ssr = [\"fundamental/web\", \"domain_shared/server\", \"domain_billing/server\"]\n";
        let added = asked_of_the_domain(web, &adding(Surface::Sync, true, &shared_and_billing()));
        assert!(
            added.contains("\"domain_shared/sync-server\"")
                && added.contains("\"domain_billing/sync-server\""),
            "{added}"
        );
    }

    #[test]
    fn a_sync_surface_asks_only_the_domain_that_was_not_asked_yet() {
        let app = "domain_shared = { workspace = true, features = [\"sync-server\", \"server\"] }\n\
                   domain_billing = { workspace = true, features = [\"server\"] }\n";
        let added = asked_of_the_domain(app, &adding(Surface::Sync, false, &shared_and_billing()));
        assert_eq!(added.matches("\"sync-server\"").count(), 2, "{added}");
    }

    #[test]
    fn one_of_several_domains_with_no_list_leaves_the_feature_asked_of_none() {
        let app = "domain_shared = { workspace = true, features = [\"server\"] }\n\
                   domain_billing = { workspace = true }\n";
        assert_eq!(
            add_domain_feature(app, &adding(Surface::Sync, false, &shared_and_billing())),
            DomainFeature::NoListToEdit
        );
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
