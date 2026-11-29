//! File-content templates for a web app's islands crate, `apps/<app>/islands/`, the wasm bundle.

use crate::helpers::AppDomains;

/// The islands crate's `Cargo.toml`; the browser build sits behind `hydrate`, apart from `ssr`.
pub(crate) fn islands_cargo_toml(app_crate: &str, domains: &AppDomains) -> String {
    let domain = domains.dependencies(3, &[]);
    format!(
        "[package]\n\
         name = \"{app_crate}_islands\"\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\n\
         [lints]\n\
         workspace = true\n\n\
         [dependencies]\n\
         # The crates whose `#[island]`s the browser hydrates.\n\
         {domain}\n\
         fundamental = {{ workspace = true, optional = true }}\n\
         leptos = {{ version = \"0.8\", default-features = false, features = [\"islands\"], optional = true }}\n\
         wasm-bindgen = {{ version = \"0.2\", optional = true }}\n\n\
         [features]\n\
         # The browser build: `fun build` and `fun dev` compile this crate to wasm with it.\n\
         hydrate = [\"fundamental/web-hydrate\", \"dep:leptos\", \"leptos/hydrate\", \"dep:wasm-bindgen\"]\n"
    )
}

/// The islands crate's `src/lib.rs`: the islands of each domain and the `hydrate` entry.
pub(crate) fn islands_lib_rs(app: &str, app_crate: &str, domains: &AppDomains) -> String {
    let links: String = domains
        .iter()
        .map(|domain| format!("use {} as _;\n", domain.crate_name()))
        .collect();
    format!(
        "//! `{app}` islands — the browser (wasm) entry.\n\
         //!\n\
         //! Served as `/_fundamental/{app_crate}.js`; an `#[island]` lives in a crate this one uses.\n\n\
         // Links the domain's islands into the bundle.\n\
         {links}\n\
         /// Sets up the hydration context; Leptos's island bootstrap calls it.\n\
         #[cfg(feature = \"hydrate\")]\n\
         #[wasm_bindgen::prelude::wasm_bindgen]\n\
         pub fn hydrate() {{\n\
         \x20   fundamental::web::hydrate();\n\
         }}\n",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::DomainCrate;

    fn shop() -> AppDomains {
        AppDomains::one(DomainCrate::scaffolded_as("shop"))
    }

    fn single() -> AppDomains {
        AppDomains::one(DomainCrate::single())
    }

    fn shared_and_billing() -> AppDomains {
        AppDomains::from_crates([
            DomainCrate::scaffolded_as("shared"),
            DomainCrate::scaffolded_as("billing"),
        ])
        .expect("two domains")
    }

    #[test]
    fn the_islands_crate_depends_on_each_of_several_domains() {
        let toml = islands_cargo_toml("my_site", &shared_and_billing());
        assert!(
            toml.contains(
                "domain_shared = { workspace = true }\ndomain_billing = { workspace = true }\n"
            ),
            "{toml}"
        );
    }

    #[test]
    fn the_islands_entry_links_each_of_several_domains() {
        let lib = islands_lib_rs("my-site", "my_site", &shared_and_billing());
        syn::parse_file(&lib).unwrap_or_else(|e| panic!("invalid lib.rs: {e}\n{lib}"));
        assert!(
            lib.contains("use domain_shared as _;\nuse domain_billing as _;\n\n"),
            "{lib}"
        );
    }

    #[test]
    fn the_islands_crate_is_named_after_the_app_and_builds_for_the_browser_on_request() {
        let toml = islands_cargo_toml("my_site", &shop());
        assert!(toml.contains("name = \"my_site_islands\""), "{toml}");
        assert!(
            toml.contains(
                "hydrate = [\"fundamental/web-hydrate\", \"dep:leptos\", \"leptos/hydrate\""
            ),
            "{toml}"
        );
        assert!(toml.contains("optional = true"), "{toml}");
    }

    #[test]
    fn the_islands_crate_depends_on_a_named_domain_through_the_workspace() {
        let toml = islands_cargo_toml("my_site", &shop());
        assert!(
            toml.contains("domain_shop = { workspace = true }"),
            "{toml}"
        );
    }

    #[test]
    fn the_islands_crate_depends_on_the_single_domain_by_path() {
        let toml = islands_cargo_toml("my_site", &single());
        assert!(
            toml.contains("domain = { path = \"../../../domain\" }"),
            "{toml}"
        );
    }

    #[test]
    fn the_islands_entry_exports_hydrate() {
        let lib = islands_lib_rs("my-site", "my_site", &shop());
        syn::parse_file(&lib).unwrap_or_else(|e| panic!("invalid lib.rs: {e}\n{lib}"));
        assert!(lib.contains("pub fn hydrate()"), "{lib}");
        assert!(lib.contains("/_fundamental/my_site.js"), "{lib}");
    }

    #[test]
    fn the_islands_entry_links_a_named_domain() {
        let lib = islands_lib_rs("my-site", "my_site", &shop());
        assert!(lib.contains("use domain_shop as _;"), "{lib}");
    }

    #[test]
    fn the_islands_entry_links_the_single_domain() {
        let lib = islands_lib_rs("my-site", "my_site", &single());
        assert!(lib.contains("use domain as _;"), "{lib}");
    }
}
