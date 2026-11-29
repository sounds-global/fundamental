//! [`AppSurfaces`]: what an app's surface handlers are rendered from.

use crate::Surface;
use crate::helpers::AppDomains;

/// An app's surfaces and the domains it depends on: all its surface handlers render from.
///
/// `fun new` and `fun add app` take it from their [`ProjectPlan`](super::ProjectPlan), and
/// `fun add surface` from the surface it adds, so no caller needs a whole plan to render them.
#[derive(Debug, Clone)]
pub(crate) struct AppSurfaces<'a> {
    /// The surfaces the app serves, the web surface among them for a web app.
    surfaces: Vec<Surface>,
    /// The domain crates the app depends on, which comments and mount lists name.
    domains: &'a AppDomains,
}

impl<'a> AppSurfaces<'a> {
    /// The app serving `surfaces`, which depends on each of `domains`.
    pub(crate) fn new(
        surfaces: impl IntoIterator<Item = Surface>,
        domains: &'a AppDomains,
    ) -> Self {
        Self {
            surfaces: surfaces.into_iter().collect(),
            domains,
        }
    }

    /// Whether the app serves `kind`.
    pub(crate) fn has(&self, kind: Surface) -> bool {
        self.surfaces.contains(&kind)
    }

    /// Whether the app serves a web surface, which renders its actions beside its pages.
    pub(crate) fn web(&self) -> bool {
        self.has(Surface::Web)
    }

    /// The domain crates the app depends on.
    pub(crate) const fn domains(&self) -> &'a AppDomains {
        self.domains
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_serves_only_the_surfaces_it_was_given() {
        let domains = AppDomains::single();
        let surfaces = AppSurfaces::new([Surface::Worker], &domains);
        assert!(surfaces.has(Surface::Worker));
        assert!(!surfaces.has(Surface::Socket));
        assert!(!surfaces.web());
    }

    #[test]
    fn an_app_with_the_web_surface_is_a_web_app() {
        let domains = AppDomains::single();
        assert!(AppSurfaces::new([Surface::Api, Surface::Web], &domains).web());
    }

    #[test]
    fn an_app_depends_on_the_domains_it_was_given() {
        let domains = AppDomains::scaffolded_as(&["shared", "billing"]);
        let surfaces = AppSurfaces::new([Surface::Sync], &domains);
        assert_eq!(surfaces.domains(), &domains);
    }
}
