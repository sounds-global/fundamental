//! `mount_projections! { SummarizeChannel }`: a surface's projections registered from one list; none has a device side.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;

use super::mount_expansion::expand_mounts;
use super::named_declaration::NamedDeclaration;
use super::named_mounts::NamedMounts;
use super::recorded_names::RecordedNames;
use crate::derives::sync_server_path;

pub(crate) fn expand(input: TokenStream) -> TokenStream {
    expand_mounts(input, NamedDeclaration::Projection, build)
}

fn build(parsed: &NamedMounts, recorded: &RecordedNames) -> TokenStream2 {
    let markers = &parsed.markers;

    let sync_server = sync_server_path();

    let registrations = markers.iter().map(|marker| {
        quote! {
            let registry =
                <#marker as #sync_server::ServerProjection>::register(registry);
        }
    });

    let names: Vec<TokenStream2> = markers
        .iter()
        .map(|marker| quote! { <#marker>::NAME })
        .collect();
    let check = recorded.check(NamedDeclaration::Projection, &names, &parsed.retired);

    quote! {
        #[cfg(not(target_arch = "wasm32"))]
        #check

        #[cfg(not(target_arch = "wasm32"))]
        /// Registers every projection listed in `mount_projections!` on `registry`,
        /// returning it for the reactive refresh loop.
        #[must_use]
        pub fn register_projections(
            registry: #sync_server::ProjectionRegistry,
        ) -> #sync_server::ProjectionRegistry {
            #(#registrations)*
            registry
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    /// What a list of two projections and one retired name expands to.
    fn expanded() -> String {
        let parsed: NamedMounts =
            parse_quote!(SummarizeChannel, UnreadCounts, retired = ["old_counts"]);
        build(&parsed, &RecordedNames::default()).to_string()
    }

    #[test]
    fn every_listed_projection_is_registered() {
        let expanded = expanded();
        assert_eq!(
            expanded.matches(":: register (registry)").count(),
            2,
            "{expanded}"
        );
    }

    #[test]
    fn the_list_is_checked_against_the_names_of_its_projections() {
        let expanded = expanded();
        assert!(
            expanded.contains("[< SummarizeChannel > :: NAME , < UnreadCounts > :: NAME]"),
            "{expanded}"
        );
    }

    #[test]
    fn a_retired_name_is_checked_as_retired_in_mount_projections() {
        let expanded = expanded();
        assert!(
            expanded.contains("if mounted (\"old_counts\")")
                && expanded.contains("`mount_projections!`"),
            "{expanded}"
        );
    }

    #[test]
    fn the_check_is_made_off_the_browser() {
        let expanded = expanded();
        assert!(
            expanded.starts_with("# [cfg (not (target_arch = \"wasm32\"))] const _ : () ="),
            "{expanded}"
        );
    }
}
