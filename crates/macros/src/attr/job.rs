//! `#[job]`: a durable job declared as a function, mounted by `mount_jobs!`.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{
    FnArg, GenericArgument, Ident, ItemFn, LitStr, PathArguments, ReturnType, Token, Type,
    parse_macro_input,
};

use crate::derives::jobs_path;

/// What a job function looks like, quoted by every signature error.
const EXPECTED: &str = "a `#[job]` function is `async fn name(ctx: JobContext<'_, State>, \
                        job: &FiringJob<Name>) -> Result<Fire, AnyError>`, where `Name` is the \
                        function's name in PascalCase";

/// The longest stored name, as the job table's `kind` check allows.
const MAX_NAME_LEN: usize = 64;

/// Entry point for `#[job]`, `#[job(name = "…")]` and `#[job(isolation = …)]`.
pub(crate) fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as JobArgs);
    let item = parse_macro_input!(item as ItemFn);

    build(&args, &item).into()
}

/// The parsed `#[job(...)]` arguments; `name` defaults to the function's.
#[derive(Default)]
struct JobArgs {
    name: Option<LitStr>,
    isolation: Option<Ident>,
}

impl Parse for JobArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut args = Self::default();
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            if key == "name" {
                set_once(&mut args.name, &key, input)?;
            } else if key == "isolation" {
                set_once(&mut args.isolation, &key, input)?;
            } else {
                return Err(syn::Error::new_spanned(
                    key,
                    "`#[job]` takes `name = \"…\"` and `isolation = …`, as in \
                     `#[job(name = \"hold.lapse\", isolation = Serializable)]`",
                ));
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(args)
    }
}

/// Parses the value of `key` into `slot`, refusing a key given twice.
fn set_once<T: Parse>(slot: &mut Option<T>, key: &Ident, input: ParseStream) -> syn::Result<()> {
    if slot.is_some() {
        return Err(syn::Error::new_spanned(
            key,
            format!("`{key}` is given twice"),
        ));
    }
    *slot = Some(input.parse()?);
    Ok(())
}

/// The function as written, its marker, and the marker's `JobFunction` impl.
///
/// A refused declaration keeps the function and the marker, so the one error reported is the
/// refusal and not what would follow from their absence.
fn build(args: &JobArgs, item: &ItemFn) -> TokenStream2 {
    let handler = &item.sig.ident;
    let declared = declaration(args, item);
    let name = match &declared {
        Ok((_, name)) => name.clone(),
        Err(_) => LitStr::new(&handler.to_string(), handler.span()),
    };
    let marker = marker_arm(item, &name);
    let function = match declared {
        Ok((state, name)) => function_arm(args, item, state, &name),
        Err(refusal) => refusal.to_compile_error(),
    };
    quote! {
        #item
        #marker
        #function
    }
}

/// The state type and stored name a well-formed job function declares.
fn declaration<'a>(args: &JobArgs, item: &'a ItemFn) -> syn::Result<(&'a Type, LitStr)> {
    let state = state_type(item)?;
    let name = job_name(args, item)?;
    Ok((state, name))
}

/// The marker type, a job kind of the one kind `name`.
fn marker_arm(item: &ItemFn, name: &LitStr) -> TokenStream2 {
    let jobs = jobs_path();
    let vis = &item.vis;
    let marker = marker_ident(item);
    let doc = format!(
        "The `{}` job — schedule it by this marker, and list it in `mount_jobs!` to fire it.",
        name.value()
    );

    quote! {
        #[doc = #doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[allow(dead_code)]
        #vis struct #marker;

        impl #jobs::__macro_support::Variant for #marker {
            const KEY: &'static str = "job";
            const OPTIONS: &'static [Self] = &[Self];

            fn value(&self) -> &'static str {
                #name
            }

            fn from_value(value: &str) -> ::core::option::Option<Self> {
                (value == #name).then_some(Self)
            }
        }

        impl #jobs::JobKind for #marker {}
    }
}

fn marker_ident(item: &ItemFn) -> Ident {
    format_ident!("{}", pascal_case(&item.sig.ident.to_string()))
}

/// The marker's `JobFunction` impl, which calls the function.
fn function_arm(args: &JobArgs, item: &ItemFn, state: &Type, name: &LitStr) -> TokenStream2 {
    let jobs = jobs_path();
    let handler = &item.sig.ident;
    let marker = marker_ident(item);
    let isolation = args.isolation.as_ref().map(|level| {
        quote! {
            const ISOLATION: #jobs::__macro_support::IsolationLevel =
                #jobs::__macro_support::IsolationLevel::#level;
        }
    });

    quote! {
        impl #jobs::JobFunction for #marker {
            type State = #state;
            const NAME: &'static str = #name;
            #isolation

            fn fire<'a>(
                ctx: #jobs::JobContext<'a, Self::State>,
                job: &'a #jobs::FiringJob<Self>,
            ) -> impl ::core::future::Future<
                Output = ::core::result::Result<#jobs::Fire, #jobs::__macro_support::AnyError>,
            > + ::core::marker::Send + 'a {
                #handler(ctx, job)
            }
        }
    }
}

/// The state type named by the function's `JobContext<'_, State>` parameter, once the signature
/// has the shape of a job function.
fn state_type(item: &ItemFn) -> syn::Result<&Type> {
    let sig = &item.sig;
    if sig.asyncness.is_none() {
        return Err(expected(
            sig.fn_token.span(),
            "this function is not `async`",
        ));
    }
    if !sig.generics.params.is_empty() {
        return Err(expected(
            sig.generics.span(),
            "this function is generic, and a job names its one state type",
        ));
    }
    if sig.inputs.len() != 2 {
        return Err(expected(
            sig.paren_token.span.join(),
            &format!("this function takes {} parameter(s)", sig.inputs.len()),
        ));
    }
    if matches!(sig.output, ReturnType::Default) {
        return Err(expected(sig.ident.span(), "this function returns nothing"));
    }
    let context = match sig.inputs.first() {
        Some(FnArg::Typed(context)) => context.ty.as_ref(),
        Some(FnArg::Receiver(receiver)) => {
            return Err(expected(receiver.span(), "this function takes `self`"));
        }
        None => return Err(expected(sig.ident.span(), "this function takes no context")),
    };
    context_state(context).ok_or_else(|| {
        expected(
            context.span(),
            "its first parameter does not name a state, as in `JobContext<'_, AppState>`",
        )
    })
}

/// The last type argument of `context`'s last path segment: the `State` of
/// `JobContext<'_, State>`.
fn context_state(context: &Type) -> Option<&Type> {
    let Type::Path(path) = context else {
        return None;
    };
    let PathArguments::AngleBracketed(arguments) = &path.path.segments.last()?.arguments else {
        return None;
    };
    arguments
        .args
        .iter()
        .rev()
        .find_map(|argument| match argument {
            GenericArgument::Type(state) => Some(state),
            _ => None,
        })
}

/// The job's stored name: the attribute's, or the function's, refused when it cannot be stored.
fn job_name(args: &JobArgs, item: &ItemFn) -> syn::Result<LitStr> {
    let handler = &item.sig.ident;
    let (name, inferred) = match &args.name {
        Some(name) => (name.clone(), false),
        None => (LitStr::new(&handler.to_string(), handler.span()), true),
    };
    if is_stored_name(&name.value()) {
        return Ok(name);
    }
    let fix = if inferred {
        "; name the job with `#[job(name = \"…\")]`"
    } else {
        ""
    };
    Err(syn::Error::new(
        name.span(),
        format!(
            "`{}` is not a job name: a stored name is [a-z][a-z0-9._-]{{0,63}}{fix}",
            name.value()
        ),
    ))
}

/// Whether `name` is `[a-z][a-z0-9._-]{0,63}`, as `fundamental_db::ident::is_stored_name` reads it.
fn is_stored_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_lowercase())
        && name.len() <= MAX_NAME_LEN
        && bytes.all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')
        })
}

fn expected(span: Span, found: &str) -> syn::Error {
    syn::Error::new(span, format!("{EXPECTED}; {found}"))
}

/// `snake_case` to the `PascalCase` marker name.
fn pascal_case(snake: &str) -> String {
    snake
        .split('_')
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            let mut chars = segment.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use syn::parse_quote;

    use super::*;

    fn lapse_hold() -> ItemFn {
        parse_quote! {
            pub async fn lapse_hold(
                ctx: JobContext<'_, AppState>,
                job: &FiringJob<LapseHold>,
            ) -> Result<Fire, AnyError> {
                Ok(Fire::Done)
            }
        }
    }

    fn refusal(args: &JobArgs, item: &ItemFn) -> String {
        let refused = declaration(args, item).expect_err("refused").to_string();
        let expanded = build(args, item).to_string();
        assert!(expanded.contains("compile_error"), "{expanded}");
        assert!(!expanded.contains("JobFunction for"), "{expanded}");
        refused
    }

    #[test]
    fn the_marker_is_the_function_name_in_pascal_case_and_takes_its_visibility() {
        let expanded = build(&JobArgs::default(), &lapse_hold()).to_string();
        assert!(!expanded.contains("compile_error"), "{expanded}");
        assert!(expanded.contains("pub struct LapseHold"), "{expanded}");
        assert!(expanded.contains("JobFunction for LapseHold"), "{expanded}");
        assert!(expanded.contains("type State = AppState"), "{expanded}");
        assert!(expanded.contains("pub async fn lapse_hold"), "{expanded}");
    }

    #[test]
    fn the_name_is_the_functions_unless_one_is_given() {
        let inferred = build(&JobArgs::default(), &lapse_hold()).to_string();
        assert!(inferred.contains("\"lapse_hold\""), "{inferred}");
        let given: JobArgs = parse_quote!(name = "hold.lapse");
        let named = build(&given, &lapse_hold()).to_string();
        assert!(named.contains("\"hold.lapse\""), "{named}");
        assert!(!named.contains("\"lapse_hold\""), "{named}");
    }

    #[test]
    fn the_isolation_is_emitted_only_when_given() {
        let defaulted = build(&JobArgs::default(), &lapse_hold()).to_string();
        assert!(!defaulted.contains("const ISOLATION"), "{defaulted}");
        let given: JobArgs = parse_quote!(isolation = Serializable);
        let serializable = build(&given, &lapse_hold()).to_string();
        assert!(
            serializable.contains("IsolationLevel :: Serializable"),
            "{serializable}"
        );
    }

    #[test]
    fn a_name_that_cannot_be_stored_is_refused() {
        for name in ["Hold Lapse", "9lives", "hold/lapse", ""] {
            let args = JobArgs {
                name: Some(LitStr::new(name, Span::call_site())),
                isolation: None,
            };
            let refused = refusal(&args, &lapse_hold());
            assert!(refused.contains("is not a job name"), "{refused}");
            assert!(!refused.contains("#[job(name"), "{refused}");
        }
        let long = "a".repeat(65);
        assert!(!is_stored_name(&long));
        assert!(is_stored_name(&long[..64]));
    }

    #[test]
    fn an_inferred_name_that_cannot_be_stored_names_the_fix() {
        let item: ItemFn = parse_quote! {
            async fn _lapse(ctx: JobContext<'_, App>, job: &FiringJob<Lapse>) -> Result<Fire, AnyError> {
                Ok(Fire::Done)
            }
        };
        let refused = refusal(&JobArgs::default(), &item);
        assert!(refused.contains("`_lapse` is not a job name"), "{refused}");
        assert!(refused.contains("#[job(name = \"…\")]"), "{refused}");
    }

    #[test]
    fn each_wrong_signature_says_what_is_expected_and_what_was_found() {
        let cases: [(ItemFn, &str); 5] = [
            (
                parse_quote! {
                    fn lapse(ctx: JobContext<'_, App>, job: &FiringJob<Lapse>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "is not `async`",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: JobContext<'_, App>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "takes 1 parameter(s)",
            ),
            (
                parse_quote! {
                    async fn lapse<S>(ctx: JobContext<'_, S>, job: &FiringJob<Lapse>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "is generic",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: JobContext<'_, App>, job: &FiringJob<Lapse>) {}
                },
                "returns nothing",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: &mut SqlTransaction, job: &FiringJob<Lapse>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "does not name a state",
            ),
        ];
        for (item, found) in cases {
            let refused = refusal(&JobArgs::default(), &item);
            assert!(refused.contains(EXPECTED), "{refused}");
            assert!(refused.contains(found), "{refused}");
        }
    }

    #[test]
    fn an_unknown_or_repeated_argument_is_refused() {
        let unknown = syn::parse2::<JobArgs>(quote!(every = "1h"))
            .err()
            .expect("refused");
        assert!(unknown.to_string().contains("takes `name"), "{unknown}");
        let twice = syn::parse2::<JobArgs>(quote!(name = "a", name = "b"))
            .err()
            .expect("refused");
        assert!(twice.to_string().contains("given twice"), "{twice}");
    }

    #[test]
    fn pascal_case_joins_word_boundaries() {
        assert_eq!(pascal_case("lapse"), "Lapse");
        assert_eq!(pascal_case("lapse_hold"), "LapseHold");
    }
}
