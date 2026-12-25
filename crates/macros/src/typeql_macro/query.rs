//! `typeql!`: a query checked where it is written.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Error, Result};

use super::body::Body;
use super::check::selection;
use super::paths::typeql_path;

/// Expands `typeql! { … }` and `typeql!("…", name = value)`.
pub(crate) fn expand_query(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    expand(input.into())
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand(input: TokenStream) -> Result<TokenStream> {
    let typeql = typeql_path();
    let body = Body::of(input, true)?;
    let selected =
        selection(&body.check).map_err(|refusal| Error::new(Span::call_site(), refusal))?;
    let parts = &body.parts;
    let binds = body
        .bound
        .iter()
        .map(|(name, value)| quote!(.bind(#name, #value)));
    let (declared, query) = match selected {
        Some(variables) => selecting(&typeql, &variables, parts),
        None => (
            TokenStream::new(),
            quote!(#typeql::TypedQuery::<#typeql::Unchecked>::from_checked_parts(&[#(#parts),*])),
        ),
    };
    Ok(quote! {{
        #declared
        #query #(#binds)*
    }})
}

/// The type that says a query's rows hold `variables`, declared, and the query of `parts`
/// that names it and keeps the order the variables are selected in.
fn selecting(
    typeql: &TokenStream,
    variables: &[String],
    parts: &[TokenStream],
) -> (TokenStream, TokenStream) {
    let mut distinct = variables.to_vec();
    distinct.sort();
    distinct.dedup();
    let declared = quote! {
        #[allow(non_camel_case_types, clippy::empty_enum)]
        enum __TypeqlSelected {}
        #(
            impl<__Reads: ?::core::marker::Sized>
                #typeql::Selects<{ #typeql::variable_hash(#distinct) }, __Reads>
                for __TypeqlSelected {}
        )*
    };
    let query = quote! {
        #typeql::TypedQuery::<__TypeqlSelected>::from_checked_parts(&[#(#parts),*])
            .selecting(&[#(#variables),*])
    };
    (declared, query)
}

#[cfg(test)]
mod tests {
    use std::str::FromStr as _;

    use super::*;

    fn expanded(source: &str) -> String {
        expand(TokenStream::from_str(source).expect("tokens"))
            .expect("expanded")
            .to_string()
    }

    fn refused(source: &str) -> String {
        expand(TokenStream::from_str(source).expect("tokens"))
            .expect_err("refused")
            .to_string()
    }

    #[test]
    fn a_query_that_selects_declares_each_variable_once() {
        let code = expanded("match $p isa person, has name $n; select $n, $p;");
        assert_eq!(code.matches("impl").count(), 2, "{code}");
        assert!(code.contains("selecting (& [\"n\" , \"p\"])"), "{code}");
        assert!(
            code.contains("\"match $p isa person, has name $n; select $n, $p;\""),
            "{code}"
        );
    }

    #[test]
    fn a_query_that_selects_nothing_is_unchecked() {
        let code = expanded("match $p isa person;");
        assert!(code.contains("Unchecked"), "{code}");
        assert!(!code.contains("impl"), "{code}");
    }

    #[test]
    fn a_syntax_error_is_the_parsers_message() {
        let message = refused("match $p isa; select $p;");
        assert!(message.starts_with("this is not TypeQL: "), "{message}");
    }

    #[test]
    fn a_schema_query_is_refused() {
        assert!(refused("define entity person;").contains("migrations"));
    }
}
