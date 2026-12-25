//! `#[derive(TypeqlRow)]`: a struct read from one answer row.

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::{Data, DeriveInput, Error, Field, Fields, Ident, LitStr, Result};

use super::paths::typeql_path;
use crate::derives::core_path;

/// Expands `#[derive(TypeqlRow)]`.
pub(crate) fn derive_row(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    syn::parse(input)
        .and_then(|input| expand(&input))
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand(input: &DeriveInput) -> Result<TokenStream> {
    let typeql = typeql_path();
    let core = core_path();
    let Data::Struct(data) = &input.data else {
        return Err(Error::new_spanned(
            &input.ident,
            "`TypeqlRow` is derived for a struct with named fields",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(Error::new_spanned(
            &input.ident,
            "`TypeqlRow` is derived for a struct with named fields, each named as the variable \
             it is read from; a tuple is read with `.tuples()`",
        ));
    };
    let columns = fields
        .named
        .iter()
        .map(|field| Ok((field, variable(field)?)))
        .collect::<Result<Vec<(&Field, String)>>>()?;
    let name = &input.ident;
    let (generics, types, bounds) = input.generics.split_for_impl();
    let models = columns.iter().map(|(field, variable)| {
        let held = &field.ty;
        quote!(#typeql::RowReader::model::<#held, _>(#variable, visit);)
    });
    let reads = columns.iter().map(|(field, variable)| {
        let ident = &field.ident;
        quote!(#ident: reader.column(#variable)?)
    });
    let row_of = row_of(input, &columns, &typeql);
    Ok(quote! {
        impl #generics #typeql::TypeqlRow for #name #types #bounds {
            fn each_model(
                visit: &mut dyn ::core::ops::FnMut(
                    &'static str,
                    &'static [#core::model::typeql::RolePlayer],
                ),
            ) {
                #(#models)*
            }

            fn read(reader: &#typeql::RowReader<'_>) -> #typeql::TypeqlResult<Self> {
                ::core::result::Result::Ok(Self { #(#reads),* })
            }
        }

        #row_of
    })
}

/// The `RowOf` impl of the row: it holds for a query that selects every variable in `columns`.
fn row_of(input: &DeriveInput, columns: &[(&Field, String)], typeql: &TokenStream) -> TokenStream {
    let name = &input.ident;
    let (_, types, bounds) = input.generics.split_for_impl();
    // Under the field's own span: an unselected variable is reported at the field. The type
    // named after the variable is what the compiler's refusal calls it by.
    let selects = columns.iter().map(|(field, variable)| {
        let named = marker(variable);
        quote_spanned!(syn::spanned::Spanned::span(&field.ident)=>
            #typeql::Selects<{ #typeql::variable_hash(#variable) }, __reads::#named>)
    });
    let mut read: Vec<&str> = columns.iter().map(|(_, name)| name.as_str()).collect();
    read.sort_unstable();
    read.dedup();
    let markers = read.into_iter().map(marker);
    let mut selecting = input.generics.clone();
    selecting.params.push(syn::parse_quote!(__Selected));
    let (selecting, _, _) = selecting.split_for_impl();
    let predicates = bounds.map(|bounds| &bounds.predicates);
    quote! {
        const _: () = {
            // In a module of their own, so a variable named as a type of the row shadows nothing.
            mod __reads {
                #(
                    #[allow(non_camel_case_types, clippy::empty_enum, unreachable_pub)]
                    pub enum #markers {}
                )*
            }

            impl #selecting #typeql::RowOf<__Selected> for #name #types
            where
                __Selected: #(#selects)+*,
                #predicates
            {
            }
        };
    }
}

/// The name of the type that stands for `variable` in a `Selects` bound: the variable's own
/// name, which is what the compiler then prints, or `variable_…` for a name no type can have
/// (a keyword, a leading digit, a `-`).
fn marker(variable: &str) -> Ident {
    syn::parse_str::<Ident>(variable).unwrap_or_else(|_| {
        let spelled: String = variable
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        format_ident!("variable_{spelled}")
    })
}

/// The variable `field` is read from: `#[row(variable = "…")]`, or the field's own name.
fn variable(field: &Field) -> Result<String> {
    let mut named: Option<LitStr> = None;
    for attribute in field.attrs.iter().filter(|a| a.path().is_ident("row")) {
        attribute.parse_nested_meta(|meta| {
            if meta.path.is_ident("variable") {
                named = Some(meta.value()?.parse()?);
                Ok(())
            } else {
                Err(meta.error("expected `variable = \"…\"`"))
            }
        })?;
    }
    let Some(named) = named else {
        let ident = field.ident.as_ref().map(ToString::to_string);
        let own = ident.unwrap_or_default();
        return Ok(own.strip_prefix("r#").unwrap_or(&own).to_owned());
    };
    let written = named.value();
    let name = written.strip_prefix('$').unwrap_or(&written);
    let starts = name.starts_with(|first: char| first.is_alphanumeric());
    let continues = name
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '-');
    if starts && continues {
        Ok(name.to_owned())
    } else {
        Err(Error::new(
            named.span(),
            "a variable's name starts with a letter or a digit, and goes on in letters, \
             digits, `_` and `-`",
        ))
    }
}

#[cfg(test)]
mod tests {
    use syn::parse_quote;

    use super::*;

    #[test]
    fn each_field_is_read_from_the_variable_of_its_name_or_the_one_it_names() {
        let input: DeriveInput = parse_quote! {
            struct Named {
                p: Person,
                #[row(variable = "$full-name")]
                name: String,
            }
        };
        let code = expand(&input).expect("expanded").to_string();
        assert!(code.contains("p : reader . column (\"p\") ?"), "{code}");
        assert!(
            code.contains("name : reader . column (\"full-name\") ?"),
            "{code}"
        );
        assert!(code.contains("variable_hash (\"full-name\")"), "{code}");
    }

    #[test]
    fn each_variable_read_is_named_by_a_type_the_compiler_can_print() {
        let input: DeriveInput = parse_quote! {
            struct Named {
                p: Person,
                again: Person,
                #[row(variable = "p")]
                same: Person,
                #[row(variable = "$full-name")]
                name: String,
                r#type: String,
            }
        };
        let code = expand(&input).expect("expanded").to_string();
        assert_eq!(code.matches("pub enum p { }").count(), 1, "{code}");
        assert!(
            code.contains("variable_hash (\"p\") } , __reads :: p >"),
            "{code}"
        );
        assert!(code.contains("pub enum variable_full_name { }"), "{code}");
        assert!(code.contains("pub enum variable_type { }"), "{code}");
        assert_eq!(marker("age").to_string(), "age");
        assert_eq!(marker("1st").to_string(), "variable_1st");
        assert_eq!(marker("Self").to_string(), "variable_Self");
    }

    #[test]
    fn a_tuple_struct_an_enum_and_a_name_no_variable_has_are_refused() {
        let tuple: DeriveInput = parse_quote!(
            struct Named(String);
        );
        assert!(expand(&tuple).is_err());
        let choice: DeriveInput = parse_quote!(
            enum Named {
                One,
            }
        );
        assert!(expand(&choice).is_err());
        let named: DeriveInput = parse_quote! {
            struct Named {
                #[row(variable = "_x")]
                x: String,
            }
        };
        assert!(expand(&named).is_err());
    }
}
