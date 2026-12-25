//! [`Shape`]: what a function's Rust return type says its TypeQL `return` is.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Error, GenericArgument, PathArguments, Result, ReturnType, Type};

/// How many answers a function gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answers {
    /// `Stream<T>`: every match, `-> { T }`.
    Many,
    /// `Option<T>`: one, which may be missing.
    Optional,
    /// `T`: one.
    One,
}

/// The return type of a `#[typeql::function]`, taken apart.
pub(crate) struct Shape {
    pub(crate) answers: Answers,
    /// The type of each value of one answer.
    pub(crate) types: Vec<Type>,
    /// Whether one answer is a tuple, and not the one value alone.
    pub(crate) tuple: bool,
}

impl Shape {
    /// The shape `returned` declares.
    pub(crate) fn of(returned: &ReturnType) -> Result<Self> {
        let ReturnType::Type(_, declared) = returned else {
            return Err(Error::new_spanned(
                returned,
                "a TypeDB function returns something: a `Stream<T>`, an `Option<T>` or a `T`",
            ));
        };
        let (answers, one) = if let Some(inner) = wrapped(declared, "Stream") {
            (Answers::Many, inner)
        } else if let Some(inner) = wrapped(declared, "Option") {
            (Answers::Optional, inner)
        } else {
            (Answers::One, &**declared)
        };
        let (types, tuple) = match one {
            Type::Tuple(tuple) if tuple.elems.is_empty() => {
                return Err(Error::new_spanned(
                    one,
                    "a TypeDB function returns something",
                ));
            }
            Type::Tuple(tuple) => (tuple.elems.iter().cloned().collect(), true),
            single => (vec![single.clone()], false),
        };
        Ok(Self {
            answers,
            types,
            tuple,
        })
    }

    /// One answer as the generated function hands it back.
    pub(crate) fn one(&self) -> TokenStream {
        let types = &self.types;
        if self.tuple {
            quote!((#(#types,)*))
        } else {
            quote!(#(#types)*)
        }
    }

    /// What the generated function returns, inside its `TypeqlResult`.
    pub(crate) fn output(&self) -> TokenStream {
        let one = self.one();
        match self.answers {
            Answers::Many => quote!(::std::vec::Vec<#one>),
            Answers::Optional => quote!(::core::option::Option<#one>),
            Answers::One => one,
        }
    }

    /// The expression that runs `call` on `on` and hands back [`output`](Self::output).
    pub(crate) fn run(&self) -> TokenStream {
        let types = &self.types;
        let read = quote!((#(#types,)*));
        match (self.answers, self.tuple) {
            (Answers::Many, true) => quote!(call.stream::<#read, _>(on).await),
            (Answers::Optional, true) => quote!(call.first::<#read, _>(on).await),
            (Answers::One, true) => quote!(call.single::<#read, _>(on).await),
            (Answers::Many, false) => quote! {
                call.stream::<#read, _>(on)
                    .await
                    .map(|answers| answers.into_iter().map(|(only,)| only).collect())
            },
            (Answers::Optional, false) => quote! {
                call.first::<#read, _>(on).await.map(|answer| answer.map(|(only,)| only))
            },
            (Answers::One, false) => quote! {
                call.single::<#read, _>(on).await.map(|(only,)| only)
            },
        }
    }
}

/// The `T` of `wrapper<T>`, when `declared` is that.
fn wrapped<'a>(declared: &'a Type, wrapper: &str) -> Option<&'a Type> {
    let Type::Path(path) = declared else {
        return None;
    };
    let last = path.path.segments.last()?;
    let PathArguments::AngleBracketed(arguments) = &last.arguments else {
        return None;
    };
    match (last.ident == wrapper, arguments.args.first()) {
        (true, Some(GenericArgument::Type(inner))) if arguments.args.len() == 1 => Some(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use syn::parse_quote;

    use super::*;

    fn shape(returned: ReturnType) -> (Answers, usize, bool, String) {
        let shape = Shape::of(&returned).expect("a shape");
        (
            shape.answers,
            shape.types.len(),
            shape.tuple,
            shape.output().to_string(),
        )
    }

    #[test]
    fn a_stream_an_option_and_a_bare_type_are_many_one_or_none_and_one() {
        assert_eq!(
            shape(parse_quote!(-> Stream<Person>)),
            (
                Answers::Many,
                1,
                false,
                ":: std :: vec :: Vec < Person >".to_owned()
            )
        );
        assert_eq!(
            shape(parse_quote!(-> Option<(String, i64)>)),
            (
                Answers::Optional,
                2,
                true,
                ":: core :: option :: Option < (String , i64 ,) >".to_owned()
            )
        );
        assert_eq!(
            shape(parse_quote!(-> bool)),
            (Answers::One, 1, false, "bool".to_owned())
        );
    }

    #[test]
    fn a_function_that_returns_nothing_is_refused() {
        assert!(Shape::of(&parse_quote!()).is_err());
        assert!(Shape::of(&parse_quote!(-> ())).is_err());
        assert!(Shape::of(&parse_quote!(-> Stream<()>)).is_err());
    }
}
