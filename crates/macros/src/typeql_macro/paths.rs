//! Where generated code finds the TypeDB adapter.

use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// The `fundamental_typeql` root, resolved against the invoking crate: itself, a direct
/// dependency, or the umbrella's `typeql` module.
pub(crate) fn typeql_path() -> TokenStream {
    match crate_name("fundamental_typeql") {
        // The adapter's own tests and doctests name it as any dependent does.
        Ok(FoundCrate::Itself) => quote!(::fundamental_typeql),
        Ok(FoundCrate::Name(name)) => {
            let ident = format_ident!("{name}");
            quote!(::#ident)
        }
        Err(_) => match crate_name("fundamental") {
            Ok(FoundCrate::Name(name)) => {
                let ident = format_ident!("{name}");
                quote!(::#ident::typeql)
            }
            Ok(FoundCrate::Itself) => quote!(crate::typeql),
            Err(_) => quote!(::fundamental::typeql),
        },
    }
}
