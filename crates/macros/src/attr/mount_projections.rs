//! `mount_projections! { SummarizeChannel }`: a surface's projections registered from one list; none has a device side.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::parse_macro_input;

use super::named_declaration::NamedDeclaration;
use super::named_mounts::NamedMounts;
use super::recorded_names::RecordedNames;
use crate::derives::sync_server_path;

pub(crate) fn expand(input: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(input as NamedMounts);
    match RecordedNames::of_this_crate(NamedDeclaration::Projection) {
        Ok(recorded) => build(&parsed, &recorded).into(),
        Err(error) => error.to_compile_error().into(),
    }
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
    let check = recorded.check(
        NamedDeclaration::Projection,
        "mount_projections",
        &names,
        &parsed.retired,
    );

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

    #[test]
    fn every_listed_projection_is_registered_and_its_name_checked_off_the_browser() {
        let parsed: NamedMounts =
            parse_quote!(SummarizeChannel, UnreadCounts, retired = ["old_counts"]);
        let expanded = build(&parsed, &RecordedNames::default()).to_string();
        assert_eq!(
            expanded.matches(":: register (registry)").count(),
            2,
            "{expanded}"
        );
        assert!(
            expanded.contains("[< SummarizeChannel > :: NAME , < UnreadCounts > :: NAME]"),
            "{expanded}"
        );
        assert!(
            expanded.contains("if mounted (\"old_counts\")"),
            "{expanded}"
        );
        assert!(expanded.contains("`mount_projections!`"), "{expanded}");
        assert!(
            expanded.starts_with("# [cfg (not (target_arch = \"wasm32\"))] const _ : () ="),
            "{expanded}"
        );
    }
}
