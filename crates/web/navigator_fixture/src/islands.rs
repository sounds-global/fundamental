//! The fixture's islands, by the name and component id the stand-in bundle exports each under.
//!
//! The islands themselves live in files of their own beside this one, not in `pages/`, as an
//! app's do.

use fundamental::web::prelude::*;

use crate::page_counter::PageCounter;
use crate::shell_counter::ShellCounter;

/// The name of each island and the component id the server writes for it, which the
/// island bootstrap asks the bundle for.
///
/// # Panics
/// When an island's server render carries no component id, which every `#[island]` writes.
pub(crate) fn components() -> Vec<(&'static str, String)> {
    vec![
        ("ShellCounter", component(view! { <ShellCounter /> })),
        ("PageCounter", component(view! { <PageCounter /> })),
    ]
}

/// The component id of `island`, read from its server render.
///
/// # Panics
/// When the render carries no component id, which every `#[island]` writes.
fn component(island: impl RenderHtml) -> String {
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

    #[test]
    fn every_island_is_listed_with_the_id_its_render_carries() {
        let components = components();
        let names: Vec<&str> = components.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["ShellCounter", "PageCounter"]);
        let (shell, page) = (&components[0].1, &components[1].1);
        assert!(!shell.is_empty() && !page.is_empty(), "{components:?}");
        assert_ne!(shell, page);
    }
}
