//! `mount_slices! { Mine, Channel }`: a surface's slices registered from one list.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;

use super::mount_expansion::expand_mounts;
use super::named_declaration::NamedDeclaration;
use super::named_mounts::NamedMounts;
use super::recorded_names::RecordedNames;
use crate::derives::{sync_path, sync_server_path};

pub(crate) fn expand(input: TokenStream) -> TokenStream {
    expand_mounts(input, NamedDeclaration::Slice, build)
}

fn build(parsed: &NamedMounts, recorded: &RecordedNames) -> TokenStream2 {
    let markers = &parsed.markers;

    let sync = sync_path();
    let sync_server = sync_server_path();

    let defines = markers.iter().map(|marker| {
        quote! {
            let registry = registry.define::<
                <#marker as #sync::Slice>::Model,
                <#marker as #sync::Slice>::Params,
                _, _,
            >(
                <#marker as #sync::Slice>::NAME,
                |ctx, params| <#marker as #sync_server::ServerSlice>::resolve(ctx, params),
            );
        }
    });

    let names: Vec<TokenStream2> = markers
        .iter()
        .map(|marker| quote! { <#marker as #sync::Slice>::NAME })
        .collect();
    let check = recorded.check(NamedDeclaration::Slice, &names, &parsed.retired);

    quote! {
        #[cfg(not(target_arch = "wasm32"))]
        #check

        #[cfg(not(target_arch = "wasm32"))]
        /// Registers every slice listed in `mount_slices!` on `registry`, returning it
        /// for a [`SliceServerSource`](::fundamental::sync_server::SliceServerSource).
        #[must_use]
        pub fn register_slices(
            registry: #sync_server::SliceRegistry,
        ) -> #sync_server::SliceRegistry {
            #(#defines)*
            registry
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    /// What a list of two slices and one retired name expands to.
    fn expanded() -> String {
        let parsed: NamedMounts = parse_quote!(
            domain::sync::Mine,
            domain::sync::MySummary,
            retired = ["theirs"]
        );
        build(&parsed, &RecordedNames::default()).to_string()
    }

    #[test]
    fn every_listed_slice_is_defined() {
        let expanded = expanded();
        assert_eq!(
            expanded.matches("registry . define").count(),
            2,
            "{expanded}"
        );
    }

    #[test]
    fn the_list_is_checked_against_the_names_of_its_slices() {
        let expanded = expanded();
        assert!(
            expanded.contains("< domain :: sync :: MySummary as")
                && expanded.contains(":: Slice > :: NAME]"),
            "{expanded}"
        );
    }

    #[test]
    fn a_retired_name_is_checked_as_retired_in_mount_slices() {
        let expanded = expanded();
        assert!(
            expanded.contains("if mounted (\"theirs\")") && expanded.contains("`mount_slices!`"),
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
