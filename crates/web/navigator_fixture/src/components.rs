//! [`components`]: the fixture's islands, by the name and component id the stand-in bundle
//! exports each under.
//!
//! The islands themselves live in the fixture's islands crate, `islands/`, not in `pages/`, as
//! an app's do.

use any_spawner::Executor;
use fundamental::web::prelude::*;
use tracing::debug;

use crate::{FailingIsland, PageCounter, RecordName, ShellCounter};

/// The name of each island and the component id the server writes for it, which the
/// island bootstrap asks the bundle for.
///
/// # Panics
/// When an island's server render carries no component id, which every `#[island]` writes.
pub(crate) fn components() -> Vec<(&'static str, String)> {
    vec![
        ("ShellCounter", component(view! { <ShellCounter /> })),
        ("PageCounter", component(view! { <PageCounter /> })),
        (
            "RecordName",
            component(view! { <RecordName record="ada".to_owned() /> }),
        ),
        ("FailingIsland", component(view! { <FailingIsland /> })),
    ]
}

/// The component id of `island`, read from its server render.
///
/// # Panics
/// When the render carries no component id, which every `#[island]` writes.
fn component(island: impl RenderHtml) -> String {
    // An island with a resource starts loading it as it renders, on the executor the server's
    // own render starts; an error only says it is already running.
    if let Err(error) = Executor::init_tokio() {
        debug!(%error, "the executor the islands' resources load on is already running");
    }
    let html = Owner::new().with(|| island.to_html());
    component_id(&html)
        .unwrap_or_else(|| panic!("an island renders a component id: {html}"))
        .to_owned()
}

/// The id in the first `data-component="…"` of `html`.
///
/// Leptos writes an island's component id only there, on the island's root element, and
/// exposes it no other way.
fn component_id(html: &str) -> Option<&str> {
    html.split_once("data-component=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::{component_id, components};

    #[test]
    fn the_component_id_is_read_from_the_islands_root() {
        let html = r#"<leptos-island data-component="ShellCounter_a1b2" data-props="{}"><button>"#;
        assert_eq!(component_id(html), Some("ShellCounter_a1b2"));
    }

    #[test]
    fn a_render_without_a_component_id_has_none() {
        assert_eq!(component_id("<button>Shell clicks: 0</button>"), None);
        assert_eq!(component_id(r#"<div data-component="unclosed"#), None);
    }

    #[tokio::test]
    async fn every_island_is_listed_with_the_id_its_render_carries() {
        let components = components();
        let names: Vec<&str> = components.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            ["ShellCounter", "PageCounter", "RecordName", "FailingIsland"]
        );
        let ids: Vec<&String> = components.iter().map(|(_, id)| id).collect();
        assert!(ids.iter().all(|id| !id.is_empty()), "{components:?}");
        for (index, id) in ids.iter().enumerate() {
            assert!(!ids[index + 1..].contains(id), "{components:?}");
        }
    }
}
